//! «Природа руху коштів»: what a money movement is, as declared by the module that moves it, and
//! the core register `money_nature` that it is written to at posting (like `vat_events`).
//!
//! Every movement of the `cash` register carries its nature: the constructor of a money movement
//! ([`super::Holder::cash_movement`], [`super::CashMove::of`]) takes it as an argument, so a module
//! cannot write money without saying what it is, and the `cash` movement is written together with
//! its record here. The money of card sales that waits on 333 «Грошові кошти в дорозі» is not a
//! `cash` movement, yet the fiscal check is the source of the income: [`NatureFacts::in_transit`]
//! writes only its record.
//!
//! Consumers read the register, not the operation codes of another module: the income book of a
//! single tax payer (`mod-fop`, `domain::classify`, a total function over [`MoneyNature`] without
//! `_`), and the rule `engine.cash_has_nature` (every `cash` movement of a document has its record,
//! the second line of defense after the compiler).
//!
//! Law: ПКУ п. 292.1 (дохід — кошти, отримані у грошовій формі; не є доходом позики, власні кошти,
//! переміщення між своїми рахунками — пп. 1, 4 п. 292.11), п. 292.5 (курсова різниця не є доходом),
//! п. 292.6 (дата доходу; дата фіскального чека при оплаті карткою — ЗІР 107.01.03 № 44181),
//! п. 292.17 (ред. Закону № 4903-IX з 01.01.2027: дохід через цифрові платформи — оплата покупця,
//! [`MoneyNature::Sale`]).

use std::collections::BTreeMap;

use kernel::{Amount, Id};

use super::register::{CashRecord, HolderRef};
use crate::accounting::chart::{ChartAccount, acc};
use crate::accounting::docs::register_side::OtherSide;
use crate::accounting::format::money;
use crate::accounting::invariants::SINCE;
use crate::accounts::Chart;
use crate::error::{Error, Result};
use crate::kinds::{Counterparty, Employee, Kved, Tax};
use crate::platform::integrity::{
    Basis, CheckCtx, Cost, Finding, Gate, Invariant, InvariantKind, Level, Outcome, RecorderData,
    RuleMeta,
};
use crate::platform::ledger::registers::{RegMovement, RegisterDef, ResValue};
use crate::platform::typed::Account;
use crate::typed::{Kind, Ref, RegisterRecord};

/// Code of the register.
pub const REGISTER: &str = NatureRecord::CODE;

/// What a money movement is: a closed list; the sign of the movement gives the direction (`+` money
/// comes in, `−` money goes out). A variant is a relation of the organization with the payer or
/// payee, not a reason in free text: the reason «не дохід» is the variant itself (own funds, a
/// transfer, an exchange, a loan …).
///
/// A new variant does not compile until the classifiers that read it handle it (an exhaustive
/// `match` without `_`: `mod-fop/src/domain/classify.rs`).
#[derive(crate::typed::FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum MoneyNature {
    /// Money from a sale of goods, works or services: a buyer's payment or advance (`+`) and its
    /// refund to the buyer (`−`, which reduces income in the refund period). Money from a digital
    /// platform operator for goods sold through it is a buyer's payment too: income that counts
    /// towards the single tax limit and base (ПКУ п. 292.17, ред. Закону № 4903-IX з 01.01.2027).
    #[value(code = "SALE", label = "Оплата за товари, роботи, послуги")]
    Sale,
    /// A card sale with a fiscal check (a Z-report, a card payment): the money waits on 333 and is
    /// not a `cash` movement; under the position of the ДПС, the date of the check is the date of
    /// the income (the option `fop.cardPaymentIncomeDate` = `CHECK_DATE`).
    #[value(
        code = "CARD_SALE",
        label = "Продаж з оплатою карткою (фіскальний чек)"
    )]
    CardSale,
    /// The acquirer credits the card sales kept on 333 (Дт 311 Кт 333), less its commission. Under
    /// `CHECK_DATE` the income was already the whole sale on the date of its check; under
    /// `ACCOUNT_CREDIT_DATE` it is the whole sale (the gross amount of the record, commission
    /// included) on the date of crediting.
    #[value(code = "ACQUIRER_CREDIT", label = "Відшкодування за еквайрингом")]
    AcquirerCredit,
    /// A payment agent or a delivery service credits the buyers' money (післяплата, a sale without
    /// the seller's fiscal check): the income is the whole sale (the gross amount) on the date of
    /// crediting under either option (ЗІР № 42841, № 42879).
    #[value(
        code = "AGENT_CREDIT",
        label = "Зарахування від платіжного агента (післяплата)"
    )]
    AgentCredit,
    /// Another income declared as such (a rent received, a fine received, a compensation …).
    #[value(code = "OTHER_INCOME", label = "Інший дохід")]
    OtherIncome,
    /// Interest and royalties received are passive income: not income of an individual entrepreneur
    /// on the single tax, but income of a legal entity (ПКУ п. 292.1).
    #[value(code = "PASSIVE_INCOME", label = "Пасивний дохід (відсотки, роялті)")]
    PassiveIncome,
    /// Dividends received (Кт 731): passive income of an individual entrepreneur (ПКУ пп. 1
    /// п. 292.1), and not income of a legal entity on the single tax either, when they come from
    /// another taxpayer and are taxed under the Code (ПКУ пп. 10 п. 292.11).
    #[value(code = "DIVIDENDS_RECEIVED", label = "Одержані дивіденди")]
    DividendsReceived,
    /// The owner's own funds: a contribution (`+`) or a withdrawal (`−`).
    #[value(code = "OWN_FUNDS", label = "Власні кошти")]
    OwnFunds,
    /// Money moving between the organization's own bank accounts, cash desks and electronic money
    /// (30, 31, 333–335 on both sides; a VAT account top-up), never income (ПКУ пп. 1 п. 292.1).
    #[value(
        code = "INTERNAL_TRANSFER",
        label = "Переміщення між власними рахунками"
    )]
    InternalTransfer,
    /// A purchase or a sale of currency (ПКУ п. 292.11).
    #[value(code = "EXCHANGE", label = "Обмін валюти")]
    Exchange,
    /// A loan or a credit received (`+`) or repaid (`−`).
    #[value(code = "LOAN", label = "Отримана позика (кредит)")]
    Loan,
    /// A loan given or a deposit placed (`−`) and its return (`+`): not income.
    #[value(code = "LENDING", label = "Видана позика, депозит")]
    Lending,
    /// The settlements with a supplier: a payment (`−`), a refund by the supplier (`+`, no
    /// income).
    #[value(code = "PURCHASE", label = "Розрахунки з постачальником")]
    Purchase,
    /// The sums issued to an accountable person (`−`) and returned (`+`).
    #[value(code = "ACCOUNTABLE", label = "Підзвітні суми")]
    Accountable,
    /// Wages paid (`−`) or returned (`+`).
    #[value(code = "SALARY", label = "Заробітна плата")]
    Salary,
    /// A tax or a fee paid (`−`) or returned by the budget (`+`).
    #[value(code = "TAX", label = "Податки і збори")]
    Tax,
    /// Settlements with the state social funds (378): the money of the Pension Fund for sick pay and
    /// maternity benefits (`+`) and its return (`−`); earmarked, never income of a single tax payer
    /// (ПКУ пп. 4 п. 292.11).
    #[value(
        code = "STATE_FUNDS",
        label = "Кошти державних фондів на допомогу працівникам"
    )]
    StateFunds,
    /// The commission of a bank.
    #[value(code = "BANK_FEE", label = "Комісія банку")]
    BankFee,
    /// Dividends paid to a participant.
    #[value(code = "DIVIDENDS", label = "Дивіденди учасникам")]
    Dividends,
    /// Another expense paid (`−`) or its refund (`+`).
    #[value(code = "OTHER_EXPENSE", label = "Інші витрати")]
    OtherExpense,
    /// An exchange difference on foreign currency money (the revaluation, the difference on
    /// currency written off); not income (ПКУ п. 292.5).
    #[value(code = "FX_DIFFERENCE", label = "Курсова різниця")]
    FxDifference,
    /// The balance of money entered at the start of the books (Дт 30/31 Кт 00): not a movement of
    /// the period.
    #[value(code = "OPENING", label = "Вступний залишок")]
    Opening,
    /// Nothing says what the money is (a manual entry against an account without a role), so the
    /// accountant decides; month closing does not pass an income of this nature
    /// (`fop.income_check`).
    #[value(code = "NEEDS_DECISION", label = "Потребує класифікації")]
    NeedsDecision,
}

/// Whether `account` is under `of`.
fn under<K>(account: &Account, of: ChartAccount<K>) -> bool {
    of.covers(account)
}

impl MoneyNature {
    /// The nature of money coming in (`sign > 0`) or going out against the account `other` in an
    /// entry typed by the accountant (a manual operation, «Інше надходження» / «Інше списання», a
    /// revaluation), based on the account's role in the chart (Інструкція № 291). An account
    /// without a money role gives [`MoneyNature::NeedsDecision`].
    pub fn of_counter_account(other: &Account, sign: i8) -> MoneyNature {
        let inflow = sign > 0;
        let a = other;
        if a.code().is_empty() {
            return MoneyNature::NeedsDecision;
        }
        if under(a, acc::OPENING_BALANCES) {
            return MoneyNature::Opening;
        }
        // Against money of final ownership (30, 31, 335) or money in transit (333, 334) it is a
        // transfer between own holders, never income (ПКУ пп. 1 п. 292.1).
        if under(a, acc::CASH) || under(a, acc::BANK_ACCOUNTS) || under(a, acc::OTHER_FUNDS) {
            return MoneyNature::InternalTransfer;
        }
        if under(a, acc::OPERATING_EXCHANGE_GAINS)
            || under(a, acc::NON_OPERATING_EXCHANGE_GAINS)
            || under(a, acc::OPERATING_EXCHANGE_LOSSES)
            || under(a, acc::NON_OPERATING_EXCHANGE_LOSSES)
        {
            return MoneyNature::FxDifference;
        }
        if under(a, acc::CUSTOMERS)
            || under(a, acc::ADVANCES_RECEIVED)
            || under(a, acc::SALES_REVENUE)
        {
            return MoneyNature::Sale;
        }
        if under(a, acc::ACCOUNTABLE_PERSONS) {
            return MoneyNature::Accountable;
        }
        if under(a, acc::SUPPLIERS_GROUP) || under(a, acc::ADVANCES_ISSUED) {
            return MoneyNature::Purchase;
        }
        if under(a, acc::REGISTERED_CAPITAL)
            || under(a, acc::REVALUATION_CAPITAL)
            || under(a, acc::ADDITIONAL_CAPITAL)
            || under(a, acc::RESERVE_CAPITAL)
            || under(a, acc::RETAINED_EARNINGS)
            || under(a, acc::WITHDRAWN_CAPITAL)
            || under(a, acc::UNPAID_CAPITAL)
        {
            return MoneyNature::OwnFunds;
        }
        if under(a, acc::LONG_TERM_LOANS) || under(a, acc::SHORT_TERM_LOANS) {
            return MoneyNature::Loan;
        }
        if under(a, acc::TAX_SETTLEMENTS) || under(a, acc::INSURANCE_SETTLEMENTS) {
            return MoneyNature::Tax;
        }
        if under(a, acc::STATE_FUNDS_RECEIVABLE) {
            return MoneyNature::StateFunds;
        }
        if under(a, acc::EMPLOYEE_PAYMENTS) {
            return MoneyNature::Salary;
        }
        if under(a, acc::DIVIDENDS_PAYABLE) {
            return MoneyNature::Dividends;
        }
        // Before the rest of 73: a legal entity on the single tax tells dividends from interest.
        if under(a, acc::DIVIDENDS_RECEIVED) {
            return MoneyNature::DividendsReceived;
        }
        if under(a, acc::OTHER_FINANCIAL_INCOME) {
            return MoneyNature::PassiveIncome;
        }
        if under(a, acc::OTHER_OPERATING_INCOME) || under(a, acc::OTHER_INCOME) {
            return if inflow {
                MoneyNature::OtherIncome
            } else {
                MoneyNature::NeedsDecision
            };
        }
        if !inflow
            && (under(a, acc::ADMINISTRATIVE_EXPENSES)
                || under(a, acc::SELLING_EXPENSES)
                || under(a, acc::OTHER_OPERATING_EXPENSES)
                || under(a, acc::FINANCIAL_EXPENSES)
                || under(a, acc::OTHER_EXPENSES))
        {
            return MoneyNature::OtherExpense;
        }
        MoneyNature::NeedsDecision
    }

    /// The facts of a movement of this nature (no counterparty, activity, tax or VAT yet).
    pub fn facts(self) -> NatureFacts {
        NatureFacts::from(self)
    }
}

/// A record of the `money_nature` register: the nature of one money movement with the facts that
/// its consumers read, namely the counterparty, the activity of the income (КВЕД), the tax of a
/// budget payment, the amount in hryvnias, the gross amount of the sale that an acquirer or an
/// agent credits and the VAT the amount contains according to its document. The sign is that of the
/// `cash` movement (`+` in, `−` out). The register definition is generated from it.
#[derive(RegisterRecord, Debug, Clone, PartialEq)]
#[register(code = "money_nature", label = "Природа руху коштів", turnover)]
pub struct NatureRecord {
    #[dim(label = "Природа")]
    pub nature: MoneyNature,
    /// The bank account or the cash desk; none for money in transit (333).
    #[dim(label = "Рахунок / каса")]
    pub holder: Option<HolderRef>,
    #[dim(label = "Контрагент")]
    pub counterparty: Option<Ref<Counterparty>>,
    /// The employee the money is paid to or returned by (wages, accountable sums): the payee
    /// of a payment that is no counterparty.
    #[dim(label = "Працівник")]
    pub employee: Option<Ref<Employee>>,
    #[dim(label = "Вид діяльності (КВЕД)")]
    pub kved: Option<Ref<Kved>>,
    #[dim(label = "Податок")]
    pub tax: Option<Ref<Tax>>,
    #[resource(label = "Сума, грн")]
    pub amount: Amount,
    #[resource(label = "Сума продажу, грн")]
    pub gross_sale: Amount,
    #[resource(label = "ПДВ, грн")]
    pub vat: Amount,
}

/// The nature record of the `cash` movement for one side of a typed entry (a manual operation, a
/// row of «Введення залишків», «Інше надходження» / «Інше списання», a revaluation;
/// `register_side::register_movement`): the nature comes from the role of the other side
/// ([`MoneyNature::of_counter_account`]) and the counterparty from that side's subconto; the holder
/// and the hryvnias come from the money movement.
pub(crate) fn of_side(
    chart: &Chart,
    cash: &RegMovement,
    other: OtherSide<'_>,
) -> Result<RegMovement> {
    let f = CashRecord::F;
    let holder = match cash.dims.iter().find(|(d, _)| d == f.account.name()) {
        Some((_, v)) => Some(HolderRef::new(Id::parse(v).map_err(|_| {
            Error::internal(format!(
                "вимір «Рахунок / каса» руху коштів — не ідентифікатор: {v}"
            ))
        })?)),
        None => None,
    };
    let amount = match cash.values.iter().find(|(n, _)| n == f.amount.name()) {
        Some((_, ResValue::Amount(a))) => *a,
        Some(_) | None => Amount::ZERO,
    };
    let counterparty = chart
        .get(other.account)
        .and_then(|a| a.subconto_index(Counterparty::CODE))
        .and_then(|i| other.subs[i].as_deref())
        .filter(|v| !v.is_empty())
        .map(|v| {
            Id::parse(v).map(Ref::new).map_err(|_| {
                Error::internal(format!("аналітика «Контрагент» — не ідентифікатор: {v}"))
            })
        })
        .transpose()?;
    let nature = MoneyNature::of_counter_account(&Account::stored(other.account), cash.sign);
    let mut m = nature
        .facts()
        .counterparty(counterparty)
        .record(holder, amount)
        .movement(cash.sign);
    m.moment = cash.moment;
    Ok(m)
}

/// The definition of the `money_nature` register (generated from [`NatureRecord`]).
pub(crate) fn def() -> RegisterDef {
    NatureRecord::register_def()
}

/// The nature of a money movement with the facts of its document: what the constructor of a money
/// movement takes ([`super::Holder::cash_movement`]).
#[derive(Debug, Clone, PartialEq)]
pub struct NatureFacts {
    nature: MoneyNature,
    counterparty: Option<Ref<Counterparty>>,
    employee: Option<Ref<Employee>>,
    kved: Option<Ref<Kved>>,
    tax: Option<Ref<Tax>>,
    gross: Option<Amount>,
    vat: Amount,
}

impl From<MoneyNature> for NatureFacts {
    fn from(nature: MoneyNature) -> Self {
        NatureFacts {
            nature,
            counterparty: None,
            employee: None,
            kved: None,
            tax: None,
            gross: None,
            vat: Amount::ZERO,
        }
    }
}

impl NatureFacts {
    pub fn nature(&self) -> MoneyNature {
        self.nature
    }

    /// The same facts with a different nature, for a part of a payment that the finance module
    /// names differently from the operation (the principal of a lessee's finance lease).
    pub fn with_nature(mut self, nature: MoneyNature) -> Self {
        self.nature = nature;
        self
    }

    /// The employee the money is paid to or returned by (wages, accountable sums).
    pub fn employee(mut self, employee: Option<Ref<Employee>>) -> Self {
        self.employee = employee;
        self
    }

    /// The payer or payee, if given ([`NatureFacts::counterparty`]).
    pub fn counterparty_ref(&self) -> Option<Ref<Counterparty>> {
        self.counterparty
    }

    /// The payer or the payee.
    pub fn counterparty(mut self, counterparty: Option<Ref<Counterparty>>) -> Self {
        self.counterparty = counterparty;
        self
    }

    /// The activity (КВЕД) of the income named by the document; if none, the main activity of the
    /// status on that date.
    pub fn kved(mut self, kved: Option<Ref<Kved>>) -> Self {
        self.kved = kved;
        self
    }

    /// The tax of a payment to the budget.
    pub fn tax(mut self, tax: Option<Ref<Tax>>) -> Self {
        self.tax = tax;
        self
    }

    /// The full amount of the sale that an acquirer or an agent credits minus its commission; if
    /// none, the amount of the movement.
    pub fn gross(mut self, gross: Option<Amount>) -> Self {
        self.gross = gross;
        self
    }

    /// The VAT the amount contains by the rate of its document.
    pub fn vat(mut self, vat: Amount) -> Self {
        self.vat = vat;
        self
    }

    /// The record of a movement of `amount` hryvnias for the holder `holder`.
    pub(super) fn record(&self, holder: Option<HolderRef>, amount: Amount) -> NatureRecord {
        NatureRecord {
            nature: self.nature,
            holder,
            counterparty: self.counterparty,
            employee: self.employee,
            kved: self.kved,
            tax: self.tax,
            amount,
            // saturate: if no gross amount is named, the sale is the money itself
            gross_sale: self.gross.unwrap_or(amount),
            vat: self.vat,
        }
    }

    /// The record of money that is not a `cash` movement: card sales waiting on 333 (`+`, a
    /// Z-report, a card payment) or their refund (`−`), of `amount` hryvnias.
    pub fn in_transit(&self, sign: i8, amount: Amount) -> RegMovement {
        self.record(None, amount)
            .movement(if sign < 0 { -1 } else { 1 })
    }
}

/// The key of a [`CashHasNature`] finding: the holder.
#[derive(serde::Serialize)]
struct HolderKey {
    holder: String,
}

/// The amounts in a [`CashHasNature`] finding.
#[derive(serde::Serialize)]
struct NatureDifference {
    holder: String,
    cash: Amount,
    natures: Amount,
    difference: Amount,
}

/// A finding's structure as JSON.
fn to_value(v: &impl serde::Serialize) -> Result<serde_json::Value> {
    serde_json::to_value(v).map_err(|e| Error::internal(e.to_string()))
}

/// The Tax Code (the basis of the rule) and the redaction it was read in.
const PKU: &str = "Податковий кодекс України";
const PKU_REDACTION: kernel::trace::Redaction = (2026, 11, 1);

/// Code of the rule «every movement of `cash` has its nature».
pub const CASH_HAS_NATURE: &str = "engine.cash_has_nature";

/// `engine.cash_has_nature` (document; the second line of defense after the compiler): the money
/// that a document moves on each holder (the signed `cash` movements) equals the money of its
/// nature records on that holder. A movement of money without its nature is a program defect: the
/// income book of a single tax payer reads the natures and would not see it.
pub struct CashHasNature;

impl Invariant for CashHasNature {
    fn code(&self) -> &str {
        CASH_HAS_NATURE
    }

    fn label(&self) -> &str {
        "Кожен рух грошових коштів має свою природу"
    }

    fn norm(&self) -> &str {
        "ПКУ п. 292.1, 292.6 (дохід платника єдиного податку — кошти, отримані у грошовій формі; не є доходом позики, власні кошти, переміщення між своїми рахунками); Закон № 996-XIV ст. 9 ч. 1"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::Document
    }

    fn meta(&self) -> RuleMeta {
        let (y, m, d) = PKU_REDACTION;
        RuleMeta::of(self)
            .norm(Basis::verified(PKU, "п. 292.1", y, m, d))
            .also(Basis::verified(PKU, "п. 292.6", y, m, d))
            .area("cash")
            .level(Level::L2)
            .gate(Gate::Commit)
            // The constructor of a money movement takes its nature, so a difference is a program
            // defect.
            .outcome(Outcome::Bug)
            .since(SINCE)
            .cost(Cost::PerRecorder)
            .registers(&[super::REGISTER, REGISTER])
            // The documents of the modules that move money declare themselves
            // (`legal_paths(engine::cash::register::RULES)`); the core moves money by a typed side
            // and by the closing (a revaluation).
            .legal_paths(&["opening_balance", "manual_operation", "month_closing"])
            .violation_test(
                "engine/crates/engine/tests/it/integrity_core_rules.rs::money_without_its_nature_is_rolled_back",
            )
    }

    fn check_document(
        &self,
        ctx: &CheckCtx<'_>,
        doc: &RecorderData,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        let holder_dim = CashRecord::F.account.name();
        let amount = CashRecord::F.amount.name();
        // Holder → (money of `cash`, money of the natures).
        let mut sums: BTreeMap<String, (Amount, Amount)> = BTreeMap::new();
        for m in &doc.movements {
            let signed = |v: Amount| if m.sign < 0 { -v } else { v };
            if m.register == super::REGISTER {
                // saturate: a balance entered without its holder is the key of no holder
                let key = m.row.dim(holder_dim).unwrap_or_default().to_string();
                sums.entry(key).or_default().0 += signed(m.row.amount(amount)?);
            } else if m.register == REGISTER {
                // A record without a holder is money in transit (no movement of `cash`).
                let Some(h) = m.row.dim(NatureRecord::F.holder.name()) else {
                    continue;
                };
                sums.entry(h.to_string()).or_default().1 +=
                    signed(m.row.amount(NatureRecord::F.amount.name())?);
            }
        }
        for (holder, (cash, natures)) in sums {
            if cash == natures {
                continue;
            }
            let difference = cash - natures;
            let who = if holder.is_empty() {
                "без аналітики".to_string()
            } else {
                format!("«{}»", ctx.name(&holder))
            };
            out.push(
                Finding::new(format!(
                    "Рух грошових коштів (рахунок / каса {who}) — {}, а природа руху записана на {} (різниця {})",
                    money(cash),
                    money(natures),
                    money(difference),
                ))
                .document(doc.id)
                .key(to_value(&HolderKey {
                    holder: holder.clone(),
                })?)
                .magnitude(difference.abs().decimal())
                .details(to_value(&NatureDifference {
                    holder,
                    cash,
                    natures,
                    difference,
                })?)
                .cause("Документ змінив грошові кошти, не записавши, що це за рух (оплата, переказ між своїми рахунками, позика …): книга доходів платника єдиного податку його не побачить")
                .fix("Перепроведіть документ; якщо розбіжність лишається, повідомте про помилку програми (Ctrl+Shift+B)"),
            );
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nature(code: &str, sign: i8) -> MoneyNature {
        MoneyNature::of_counter_account(&Account::stored(code), sign)
    }

    #[test]
    fn the_nature_of_a_counter_account_follows_its_role() {
        // ПКУ пп. 1 п. 292.1: money between own holders
        assert_eq!(nature("311", 1), MoneyNature::InternalTransfer);
        assert_eq!(nature("301", -1), MoneyNature::InternalTransfer);
        assert_eq!(nature("333", 1), MoneyNature::InternalTransfer);
        assert_eq!(nature("335", 1), MoneyNature::InternalTransfer);
        // п. 292.5: an exchange difference
        assert_eq!(nature("714", 1), MoneyNature::FxDifference);
        assert_eq!(nature("945", -1), MoneyNature::FxDifference);
        assert_eq!(nature("361", 1), MoneyNature::Sale);
        assert_eq!(nature("681", 1), MoneyNature::Sale);
        assert_eq!(nature("372", 1), MoneyNature::Accountable);
        assert_eq!(nature("631", -1), MoneyNature::Purchase);
        assert_eq!(nature("40", 1), MoneyNature::OwnFunds);
        assert_eq!(nature("46", 1), MoneyNature::OwnFunds);
        assert_eq!(nature("601", 1), MoneyNature::Loan);
        assert_eq!(nature("641", -1), MoneyNature::Tax);
        assert_eq!(nature("661", -1), MoneyNature::Salary);
        assert_eq!(nature("671", -1), MoneyNature::Dividends);
        assert_eq!(nature("732", 1), MoneyNature::PassiveIncome);
        assert_eq!(nature("719", 1), MoneyNature::OtherIncome);
        assert_eq!(nature("92", -1), MoneyNature::OtherExpense);
        assert_eq!(nature("00", 1), MoneyNature::Opening);
        // No role: the accountant decides.
        assert_eq!(nature("", 1), MoneyNature::NeedsDecision);
        assert_eq!(nature("23", 1), MoneyNature::NeedsDecision);
        assert_eq!(nature("685", 1), MoneyNature::NeedsDecision);
    }

    #[test]
    fn every_nature_has_a_code_and_a_label() {
        for n in MoneyNature::ALL {
            assert_eq!(MoneyNature::parse(n.code()), Some(*n));
            assert!(!n.label().is_empty());
        }
    }

    #[test]
    fn an_in_transit_record_keeps_the_gross_amount() {
        let m = MoneyNature::AcquirerCredit
            .facts()
            .gross(Some(Amount::from_int(1590)))
            .in_transit(1, Amount::from_int(1569));
        let value = |name: &str| m.values.iter().find(|(n, _)| n == name).map(|(_, v)| *v);
        assert_eq!(
            value(NatureRecord::F.gross_sale.name()),
            Some(ResValue::Amount(Amount::from_int(1590)))
        );
        assert_eq!(
            value(NatureRecord::F.amount.name()),
            Some(ResValue::Amount(Amount::from_int(1569)))
        );
    }
}
