//! Register `finance.debt` «Розрахунки за фінансовими договорами», a balance register: the
//! principal (`principal`, `principal_overdue`) and the accrued interest (`interest`) of every
//! contract, in hryvnias and in the contract currency. It follows the ledger accounts of the
//! contract (50x/60x/531/685/55/377/183/352/143, 605/606, 684/373), some of which have no contract
//! subconto (55, 183, 143, 373).
//!
//! [`mirror`] declares its mirror on the ledger, per financial contract with a principal:
//! * the borrower: the loans received and the finance lease, whose accounts carry the contract
//!   (Інструкція № 291 рах. 50, 53, 60, 61 — «за кожним кредитом»; субрах. 684 — нараховані
//!   відсотки): the principal on 50, 53, 601–604 and 61, the overdue principal on 605 / 606, the
//!   interest on 684, Кт − Дт;
//! * the lender: the loans and returnable aid issued and the deposits kept as financial
//!   investments: the principal on 183 / 377 (Інструкція № 291 субрах. 183 «Інша дебіторська
//!   заборгованість», 377 «Розрахунки з іншими дебіторами») and 143 / 352 (рах. 14, 35 — фінансові
//!   інвестиції), the interest on 373 (субрах. 373 «Розрахунки за нарахованими доходами»), Дт − Кт.
//!   The module adds the subconto «Договори» to 183, 373, 143 and 352 of the standard chart
//!   ([`LENDER_CONTRACT_ACCOUNTS`], `ChartPatch`), so every entry gives the contract key (377
//!   already has it). A deposit kept on a deposit bank account (313 / 314) is money (the `cash`
//!   mirror), not part of this mirror.
//!
//! The lender side has its own mirror ([`lender_mirror`], the rule
//! `finance.lender_debt_matches_ledger`). The register's parts are the same for both sides, so
//! every movement carries the side of its contract (the dimension `side`, [`DebtSide::Borrower`] /
//! [`DebtSide::Lender`], which selects the groups of the two mirrors). The key filters
//! ([`is_borrower`], [`is_lender`]) also leave out every other contract on the same accounts (377
//! and 373 are shared with other debtors and accrued incomes). From each mirror follow its rule
//! (`finance.debt_matches_ledger`), the month-end rule of the core and the side of «Введення
//! залишків» and «Ручна операція» (the opening balance of a loan moves the register once: «Введення
//! залишків за фінансовими договорами» gives only its dates), and the revaluation of a currency
//! loan moves its hryvnias. «Інша операція» of a money document does not settle a loan: the loan
//! operations split a payment into interest and principal by the schedule.

use chrono::NaiveDate;
use engine::invariants::mirror::From;
use engine::kinds::Contract;
use engine::prelude::*;
use engine::typed::{FieldEnum, Kind, Ref, RegisterRecord};
use engine::{
    Allow, Basis, CheckCtx, Cost, EntryPolicy, Finding, Gate, Invariant, InvariantKind, Level,
    Measure, Mirror, Outcome, RecorderData, ResValue, RuleDecl, RuleMeta, Side, SideRules,
};
use kernel::CurAmount;
use serde::Serialize;

use crate::domain::book_value::Carried;
use crate::model::contract::FinContract;

/// A part of a contract's debt (the dimension `part`).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum DebtPart {
    /// The principal not yet due.
    #[value(code = "PRINCIPAL", label = "Основна сума")]
    Principal,
    /// The overdue principal (605/606 of a bank loan).
    #[value(code = "PRINCIPAL_OVERDUE", label = "Прострочена основна сума")]
    Overdue,
    /// The accrued and not paid interest.
    #[value(code = "INTEREST", label = "Нараховані відсотки")]
    Interest,
}

/// The side of a contract (the dimension `side`). It selects between the two mirrors, because the
/// parts are the same for both sides.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DebtSide {
    /// A liability of the organization.
    #[value(code = "BORROWER", label = "Позичальник (зобов'язання)")]
    Borrower,
    /// An asset of the organization (a loan or aid issued, a deposit).
    #[value(code = "LENDER", label = "Позикодавець (актив)")]
    Lender,
}

/// A `finance.debt` record: one part of a contract's debt, with the hryvnias it is carried at and
/// the amount owed in the contract currency (for a hryvnia loan carried net of a fee, that is the
/// nominal; [`Carried`]).
#[derive(RegisterRecord, Debug, Clone, PartialEq)]
#[register(
    code = "finance.debt",
    label = "Розрахунки за фінансовими договорами",
    balance
)]
pub struct DebtRecord {
    #[dim(label = "Договір")]
    pub contract: Ref<Contract>,
    #[dim(label = "Складова")]
    pub part: DebtPart,
    #[dim(label = "Сторона")]
    pub side: DebtSide,
    #[resource(label = "Сума, грн")]
    pub amount: Amount,
    #[resource(label = "Сума у валюті договору", currency_of = Self::F.contract)]
    pub cur_amount: CurAmount,
    /// The day an opening balance of the principal counts from (the last payment before the
    /// date of «Введення залишків за фінансовими договорами»); an attribute of the movement.
    #[attr(rename = "from")]
    pub from: Option<NaiveDate>,
}

/// Code of the register of the debt under financial contracts.
pub const DEBT: &str = DebtRecord::CODE;

pub fn def() -> RegisterDef {
    DebtRecord::register_def()
}

/// A `finance.debt` movement that changes the contract's `part` by `value` (the amount owed in its
/// currency and the hryvnias it is carried at).
pub fn debt_movement(c: &FinContract, part: DebtPart, sign: i8, value: Carried) -> RegMovement {
    DebtRecord {
        contract: c.r(),
        part,
        side: c.kind.side(),
        amount: value.book(),
        cur_amount: value.owed(),
        from: None,
    }
    .movement(sign)
}

/// The rule of the amount: `finance.debt_matches_ledger`.
pub const AMOUNT_RULE: RuleDecl = RuleDecl {
    code: "finance.debt_matches_ledger",
    label: "Розрахунки за кредитами й фінансовою орендою відповідають рахункам 50, 53, 60, 61, 684",
    norm: "Закон № 996-XIV ст. 9 ч. 3 абз. 2 (дані аналітичних рахунків тотожні синтетичним); Інструкція № 291 рах. 50, 53, 60, 61 (за кожним кредитом), субрах. 684 (нараховані відсотки)",
    meta,
};

/// The lender's amount rule: `finance.lender_debt_matches_ledger`.
pub const LENDER_AMOUNT_RULE: RuleDecl = RuleDecl {
    code: "finance.lender_debt_matches_ledger",
    label: "Розрахунки за виданими позиками й депозитами відповідають рахункам 183, 377, 143, 352, 373",
    norm: "Закон № 996-XIV ст. 9 ч. 3 абз. 2 (дані аналітичних рахунків тотожні синтетичним); Інструкція № 291 субрах. 183, 377 (видані позики), рах. 14, 35 (фінансові інвестиції), субрах. 373 (нараховані відсотки)",
    meta: lender_meta,
};

/// The loan accounts a contract's principal may be kept on (the account of the contract). 685 holds
/// returnable aid received (only contracts with a principal count: the [`is_borrower`] filter
/// leaves out the leases and the other creditors of the account). 685 is a currency account: the
/// revaluation of aid received in a currency moves the hryvnias of its principal here, so that its
/// repayment settles the book value the ledger has (НП(С)БО 21 п. 7–8).
const PRINCIPAL_ACCOUNTS: &[&str] = &[
    engine::acc::LONG_TERM_LOANS.code(),
    engine::acc::LONG_TERM_LEASE_LIABILITIES.code(),
    engine::acc::SHORT_TERM_BANK_LOANS_UAH.code(),
    engine::acc::SHORT_TERM_BANK_LOANS_FOREIGN.code(),
    engine::acc::DEFERRED_SHORT_TERM_BANK_LOANS_UAH.code(),
    engine::acc::DEFERRED_SHORT_TERM_BANK_LOANS_FOREIGN.code(),
    engine::acc::CURRENT_PORTION_OF_LONG_TERM_DEBT.code(),
    engine::acc::OTHER_CREDITORS.code(),
];

/// The accounts the principal of a contract of the lender may be kept on (the loans and the aid
/// issued, the deposits as financial investments).
const LENDER_PRINCIPAL_ACCOUNTS: &[&str] = &[
    engine::acc::OTHER_LONG_TERM_RECEIVABLES.code(),
    engine::acc::OTHER_DEBTORS.code(),
    engine::acc::UNRELATED_INVESTMENTS.code(),
    engine::acc::OTHER_CURRENT_INVESTMENTS.code(),
];

/// The accounts of the lender to which the module adds the subconto «Договори» (377 has it).
pub const LENDER_CONTRACT_ACCOUNTS: &[&str] = &[
    engine::acc::OTHER_LONG_TERM_RECEIVABLES.code(),
    engine::acc::ACCRUED_INCOME.code(),
    engine::acc::UNRELATED_INVESTMENTS.code(),
    engine::acc::OTHER_CURRENT_INVESTMENTS.code(),
];

/// Whether the contract in the subconto is a financial contract with a principal on the given side:
/// a liability (`lender == false`: a loan received, a finance lease on the loan accounts) or an
/// asset (a loan, aid issued, or a deposit as an investment on the lender's accounts). A blank
/// value or any other contract is not mirrored.
fn principal_on(ctx: &ReadCtx<'_>, value: Option<&str>, lender: bool) -> Result<bool> {
    let Some(id) = engine::stored_id(value, "аналітика «Договір» проводки")?
    else {
        return Ok(false);
    };
    let Some(c) = crate::model::contract::load(ctx, &id)? else {
        return Ok(false);
    };
    if !c.kind.has_principal() || c.kind.is_liability() == lender {
        return Ok(false);
    }
    let account = c.account();
    let accounts = if lender {
        LENDER_PRINCIPAL_ACCOUNTS
    } else {
        PRINCIPAL_ACCOUNTS
    };
    Ok(accounts.iter().any(|a| account.starts_with(a)))
}

fn is_borrower(ctx: &ReadCtx<'_>, value: Option<&str>) -> Result<bool> {
    principal_on(ctx, value, false)
}

fn is_lender(ctx: &ReadCtx<'_>, value: Option<&str>) -> Result<bool> {
    principal_on(ctx, value, true)
}

/// The lender-side mirror of `finance.debt`: the principal on 183 / 377 / 143 / 352 and the
/// interest on 373, Дт − Кт, per asset contract (see the module documentation).
pub fn lender_mirror() -> Mirror {
    let f = DebtRecord::F;
    let (part, side) = (f.part.name(), f.side.name());
    let contract = From::Subconto(Contract::CODE);
    Mirror::on(DEBT, LENDER_PRINCIPAL_ACCOUNTS)
        .when(part, DebtPart::Principal.code())
        .when(side, DebtSide::Lender.code())
        .dim(f.contract.name(), contract)
        .or_on(&[engine::acc::ACCRUED_INCOME.code()])
        .when(part, DebtPart::Interest.code())
        .when(side, DebtSide::Lender.code())
        .dim(f.contract.name(), contract)
        .res(f.amount.name(), Measure::Amount, LENDER_AMOUNT_RULE)
        .res_value(f.cur_amount.name(), Measure::Currency)
        .filter(f.contract.name(), is_lender)
        .entry_policy(EntryPolicy {
            opening: Allow::Any,
            manual: Allow::Any,
            money_doc: Allow::None,
            suggest: &[],
            hint: "— видачу й повернення позики оформлюйте документами банку з операціями «Видача позики» і «Повернення позики»: надходження ділиться на відсотки й тіло за графіком договору",
        })
        .side_rules(&LoanSide)
}

/// The mirror of `finance.debt` on the ledger (see the module documentation).
pub fn mirror() -> Mirror {
    let f = DebtRecord::F;
    let (part, side) = (f.part.name(), f.side.name());
    let contract = From::Subconto(Contract::CODE);
    let borrower = DebtSide::Borrower.code();
    Mirror::on(DEBT, PRINCIPAL_ACCOUNTS)
        .when(part, DebtPart::Principal.code())
        .when(side, borrower)
        .sign(-1)
        .dim(f.contract.name(), contract)
        .or_on(&[
            engine::acc::OVERDUE_LOANS_UAH.code(),
            engine::acc::OVERDUE_LOANS_FOREIGN.code(),
        ])
        .when(part, DebtPart::Overdue.code())
        .when(side, borrower)
        .sign(-1)
        .dim(f.contract.name(), contract)
        .or_on(&[engine::acc::ACCRUED_INTEREST.code()])
        .when(part, DebtPart::Interest.code())
        .when(side, borrower)
        .sign(-1)
        .dim(f.contract.name(), contract)
        .res(f.amount.name(), Measure::Amount, AMOUNT_RULE)
        .res_value(f.cur_amount.name(), Measure::Currency)
        .filter(f.contract.name(), is_borrower)
        .entry_policy(EntryPolicy {
            opening: Allow::Any,
            manual: Allow::Any,
            money_doc: Allow::None,
            suggest: &[],
            hint: "— отримання й погашення кредиту оформлюйте документами банку з операціями «Отримання кредиту (позики)» і «Погашення кредиту (позики)»: платіж ділиться на відсотки й тіло за графіком договору",
        })
        .side_rules(&LoanSide)
}

/// The side rules of `finance.debt`: the currency amount of a hryvnia contract is its amount
/// (684 is a currency account also for the interest of a hryvnia loan).
struct LoanSide;

impl SideRules for LoanSide {
    fn movement(
        &self,
        ctx: &ReadCtx<'_>,
        side: Side<'_>,
        account: &Account,
        mut m: RegMovement,
    ) -> Result<RegMovement> {
        let contract = account
            .subconto_index(Contract::CODE)
            .and_then(|i| side.subs[i].as_deref());
        let contract = engine::stored_id(contract, "аналітика «Договір» проводки")?;
        let foreign = match contract {
            Some(id) => crate::model::contract::load(ctx, &id)?.is_some_and(|c| c.is_foreign()),
            None => false,
        };
        if !foreign {
            let amount = side.net.abs();
            for (name, value) in &mut m.values {
                if name == DebtRecord::F.cur_amount.name() {
                    *value = ResValue::Amount(amount);
                }
            }
        }
        Ok(m)
    }
}

/// The metadata of `finance.debt_matches_ledger`.
fn meta(m: RuleMeta) -> RuleMeta {
    m.norm(Basis::verified(
        "Закон № 996-XIV",
        "ст. 9 ч. 3 абз. 2",
        2026,
        4,
        1,
    ))
    .also(Basis::verified(
        "Інструкція № 291",
        "рах. 50, 53, 60, 61, субрах. 684",
        2025,
        12,
        23,
    ))
    .level(Level::L2)
    .gate(Gate::Commit)
    // No accounting scenario and none of the 5 demo templates breaks this rule (checked as Warn: 0
    // findings).
    .outcome(Outcome::Bug)
    .since("0.5.0")
    .cost(Cost::PerRecorder)
    // Lists its own documents and those of the core, and the payments (bank documents) by their
    // capabilities (`super::register`).
    .legal_paths(&[
        "finance.opening",
        "finance.lease_recognition",
        "finance.lease_return",
        "opening_balance",
        "manual_operation",
        "month_closing",
    ])
}

/// The metadata of `finance.lender_debt_matches_ledger`.
fn lender_meta(m: RuleMeta) -> RuleMeta {
    m.norm(Basis::verified(
        "Закон № 996-XIV",
        "ст. 9 ч. 3 абз. 2",
        2026,
        4,
        1,
    ))
    .also(Basis::verified(
        "Інструкція № 291",
        "субрах. 183, 377, 373, рах. 14, 35",
        2025,
        12,
        23,
    ))
    .level(Level::L2)
    .gate(Gate::Commit)
    // No accounting scenario and none of the 5 demo templates breaks this rule (checked as Warn: 0
    // findings).
    .outcome(Outcome::Bug)
    .since("0.8.0")
    .cost(Cost::PerRecorder)
    .legal_paths(&[
        "finance.opening",
        "opening_balance",
        "manual_operation",
        "month_closing",
    ])
}

/// The key of a finding of `finance.loan_principal_nonnegative`: the contract and the part.
#[derive(Serialize, Clone, Copy)]
struct FindingKey {
    contract: Id,
    part: &'static str,
}

/// The details of the finding: the key and the balance in the contract currency.
#[derive(Serialize)]
struct FindingDetails {
    #[serde(flatten)]
    key: FindingKey,
    balance: Amount,
}

/// Code of `finance.loan_principal_nonnegative` (template Т3 `RegisterBounds`).
pub const PRINCIPAL_NONNEGATIVE: &str = "finance.loan_principal_nonnegative";

/// `finance.loan_principal_nonnegative`: the principal of a financial contract (not yet due and
/// overdue) is not negative after any document, that is, a payment is not larger than the debt (ЦКУ
/// ст. 1049: the borrower returns the sum of the loan; anything paid over it does not repay the
/// loan but is another debt of the lender) **(unverified:** статтю для кредиту й депозиту**)**. The
/// amount in the contract currency is compared (`curAmount`; a hryvnia contract keeps the amount
/// there), because the hryvnias of a currency loan change with the revaluation. The loan operations
/// reject a larger payment before posting (the port `DebtSettlement`, «перевищує заборгованість за
/// договором»); this rule is the register's second guard.
pub struct PrincipalNonnegative;

impl Invariant for PrincipalNonnegative {
    fn code(&self) -> &str {
        PRINCIPAL_NONNEGATIVE
    }

    fn label(&self) -> &str {
        "Тіло боргу за фінансовим договором не від'ємне: сплата не перевищує заборгованості"
    }

    fn norm(&self) -> &str {
        "ЦКУ ст. 1049 (позичальник повертає суму позики) (норму ще звіряємо); Інструкція № 291 рах. 50, 60 (за кожним кредитом)"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::Document
    }

    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(Basis::new("ЦКУ", "ст. 1049"))
            .also(Basis::verified(
                "Інструкція № 291",
                "рах. 50, 60",
                2025,
                12,
                23,
            ))
            .area("finance")
            .level(Level::L2)
            .gate(Gate::Commit)
            // A business error of the accountant (1001 on the amount); run as a Warn over every
            // accounting scenario and the 5 demo templates, it has 0 findings.
            .outcome(Outcome::Business)
            .since("0.5.0")
            .cost(Cost::PerKey)
            .registers(&[DEBT])
            .legal_paths(&[
                "finance.opening",
                "finance.lease_recognition",
                "finance.lease_return",
                "opening_balance",
                "manual_operation",
                "month_closing",
            ])
    }

    fn check_document(
        &self,
        ctx: &CheckCtx<'_>,
        doc: &RecorderData,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        let f = DebtRecord::F;
        let mut keys: Vec<(Id, DebtPart)> = Vec::new();
        for m in doc.movements.iter().filter(|m| m.register == DEBT) {
            let contract = m.row.ref_id(f.contract)?;
            let part = m.row.dim(f.part.name()).and_then(DebtPart::parse);
            let (Some(contract), Some(part)) = (contract, part) else {
                continue;
            };
            if part == DebtPart::Interest || keys.contains(&(contract, part)) {
                continue;
            }
            keys.push((contract, part));
        }
        for (contract, part) in keys {
            let rows = ctx.read.balance(
                DEBT,
                &doc.org,
                MomentBound::end_of_day(doc.date),
                &DimFilter::new()
                    .dim(f.contract, &Ref::<Contract>::new(contract))
                    .dim(f.part, &part),
                &[],
            )?;
            let cur = match rows.first() {
                Some(r) => r.amount(f.cur_amount.name())?,
                None => Amount::ZERO,
            };
            if !cur.is_negative() {
                continue;
            }
            let title = crate::model::contract::load(&ctx.read, &contract)?
                .map(|c| c.title())
                // saturate: a contract that is not found shows blank
                .unwrap_or_default();
            let what = match part {
                DebtPart::Overdue => "прострочене тіло",
                DebtPart::Principal | DebtPart::Interest => "тіло",
            };
            let key = FindingKey {
                contract,
                part: part.code(),
            };
            out.push(
                Finding::new(format!(
                    "Сплачено більше, ніж заборгованість за договором {title}: {what} на {} — {}",
                    kernel::format_date_ua(doc.date),
                    kernel::format_amount_ua(cur),
                ))
                .document(doc.id)
                .key(serde_json::to_value(key)?)
                .magnitude(cur.decimal().abs())
                .field("amount")
                .cause("Платіж за договором більший за тіло боргу: переплата — не погашення кредиту, а інший борг")
                .fix("Зменште суму платежу до заборгованості за договором; переплату оформіть окремою операцією")
                .details(serde_json::to_value(FindingDetails { key, balance: cur })?),
            );
        }
        Ok(())
    }
}
