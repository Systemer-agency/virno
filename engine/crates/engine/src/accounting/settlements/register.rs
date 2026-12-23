//! The core's `settlements` register: its definition and the declaration of its mirror on the
//! ledger ([`mirror`]). The `CUSTOMER` side of `settlements` mirrors 361, 362, 681 and the customer
//! accounts of the policy section `settlement_accounts`, and the `SUPPLIER` side mirrors 631, 632,
//! 371 and the supplier accounts, per counterparty and contract. From this follow the rules
//! `engine.settlements_match_ledger` («register = ledger», Закон № 996-XIV ст. 9 ч. 3 абз. 2) and
//! `engine.settlements_currency_matches_ledger`, the register side of an entry that the accountant
//! types on a settlements account ([`crate::register_side`]) and the month-end rule.

use chrono::NaiveDate;
use kernel::{Amount, CurAmount, Currency, Id, Valued};

use super::Side;
use super::accounts::SettlementAccounts;
use crate::accounting::invariants::{LEDGER_NORM, LEDGER_REDACTION, SINCE};
use crate::accounting::policy::PolicyReadExt;
use crate::accounts::Chart;
use crate::ctx::ReadCtx;
use crate::error::Result;
use crate::fields::Fields;
use crate::kinds::{Contract, Counterparty};
use crate::platform::integrity::SideCur;
use crate::platform::integrity::mirror::From;
use crate::platform::integrity::{
    ANY_ACCOUNT, Basis, CheckCtx, Cost, Gate, Level, Measure, Mirror, MirrorRule, Outcome,
    ResourceRule, RuleDecl, RuleMeta, SideRules,
};
use crate::platform::ledger::registers::{RegMovement, RegisterDef, ResValue};
use crate::register_side::RegisterAccounts;
use crate::typed::{Kind, Ref, RegisterRecord, TypedRow};

/// Code of the register.
pub const REGISTER: &str = SettlementRecord::CODE;

/// Customer accounts in `settlements` (Дт − Кт = the register).
pub const CUSTOMER_ACCOUNTS: &[&str] = &[
    crate::acc::DOMESTIC_CUSTOMERS.code(),
    crate::acc::FOREIGN_CUSTOMERS.code(),
    crate::acc::ADVANCES_RECEIVED.code(),
];
/// Supplier accounts in `settlements` (Кт − Дт = the register).
pub const SUPPLIER_ACCOUNTS: &[&str] = &[
    crate::acc::SUPPLIERS.code(),
    crate::acc::FOREIGN_SUPPLIERS.code(),
    crate::acc::ADVANCES_ISSUED.code(),
];

/// A record of the `settlements` register: settlements with counterparties per counterparty,
/// contract and side (customer or supplier), holding the amount in hryvnias, the amount in the
/// currency of the contract and the VAT inside it. The definition of the register is generated from
/// it.
///
/// `cur_amount` is the amount in the currency of the contract (`currency_of` the dimension
/// `contract`, read from its card; the hryvnias themselves for a hryvnia contract); the register
/// keeps only its number.
#[derive(RegisterRecord, Debug, Clone, PartialEq)]
#[register(code = "settlements", label = "Розрахунки з контрагентами", balance)]
pub struct SettlementRecord {
    #[dim(label = "Контрагент")]
    pub counterparty: Option<Ref<Counterparty>>,
    #[dim(label = "Договір")]
    pub contract: Option<Ref<Contract>>,
    #[dim(label = "Сторона")]
    pub side: Side,
    /// The invoice for payment the settlements are kept by: a payment that the payer directed to an
    /// invoice is settled, and counts as the first event, by that invoice, with or without a
    /// written contract. Blank means they are kept by the balance of the contract
    /// ([`super::invoice_key`]).
    #[dim(label = "Рахунок на оплату")]
    pub invoice: Option<crate::typed::AnyDocRef>,
    #[resource(label = "Сума, грн")]
    pub amount: Amount,
    #[resource(label = "Сума у валюті", currency_of = Self::F.contract)]
    pub cur_amount: CurAmount,
    #[resource(label = "ПДВ")]
    pub vat_amount: Amount,
}

impl SettlementRecord {
    /// Returns the record of a side under a contract with zero amounts. The currency amount counts
    /// as hryvnias until [`SettlementRecord::valued`] gives it its currency, because the register
    /// keeps only the number.
    pub fn of(
        side: Side,
        counterparty: Option<Ref<Counterparty>>,
        contract: Option<Ref<Contract>>,
    ) -> Self {
        SettlementRecord {
            counterparty,
            contract,
            side,
            invoice: None,
            amount: Amount::ZERO,
            cur_amount: CurAmount::zero(Currency::UAH),
            vat_amount: Amount::ZERO,
        }
    }

    /// The amounts of `valued`: the hryvnias and the number in the contract currency.
    pub fn valued(self, valued: Valued) -> Self {
        SettlementRecord {
            amount: valued.uah(),
            cur_amount: valued.cur(),
            ..self
        }
    }

    /// The amount in the contract currency.
    pub fn cur(&self) -> CurAmount {
        self.cur_amount
    }
}

/// The definition of the register (generated from [`SettlementRecord`]).
pub(crate) fn def() -> RegisterDef {
    SettlementRecord::register_def()
}

/// The rule of the amount: `engine.settlements_match_ledger`.
pub const AMOUNT_RULE: RuleDecl = RuleDecl {
    code: "engine.settlements_match_ledger",
    label: "Розрахунки з контрагентами відповідають проводкам",
    norm: LEDGER_NORM,
    meta,
};

/// The rule of the currency amount: `engine.settlements_currency_matches_ledger`.
pub const CURRENCY_RULE: RuleDecl = RuleDecl {
    code: "engine.settlements_currency_matches_ledger",
    label: "Розрахунки у валюті відповідають валютній сумі проводок",
    norm: "Закон № 996-XIV ст. 9 ч. 3 абз. 1–2; Інструкція № 291 субрах. 362, 632 (у гривнях і у валюті договору)",
    meta: currency_meta,
};

/// The rules of the `settlements` mirror for which a document that moves the register is a legal
/// operation, in this order (the amount, the currency amount): `m.document(X).legal_paths(RULES)`.
pub const RULES: &[&str] = &[AMOUNT_RULE.code, CURRENCY_RULE.code];

/// The compared amount of `settlements` (in hryvnias).
pub const AMOUNT: ResourceRule = ResourceRule::new(
    SettlementRecord::F.amount.name(),
    Measure::Amount,
    AMOUNT_RULE,
);

/// The compared currency amount of `settlements`, in the contract currency; a key of a foreign
/// contract on a hryvnia account is not compared ([`foreign_contract`]).
pub const CURRENCY: ResourceRule = ResourceRule::new(
    SettlementRecord::F.cur_amount.name(),
    Measure::Currency,
    CURRENCY_RULE,
)
.foreign_key(foreign_contract);

/// The mirror of `settlements` on the ledger: the `CUSTOMER` side on 361, 362, 681 (Дт − Кт) and
/// the `SUPPLIER` side on 631, 632, 371 (Кт − Дт), plus the accounts of the policy, per
/// counterparty and contract. It compares the amount ([`AMOUNT_RULE`]) and the currency amount
/// ([`CURRENCY_RULE`]). A side may be typed in every place (a manual debt or payment is legal).
pub fn mirror() -> Mirror {
    let f = SettlementRecord::F;
    let (counterparty, contract) = (
        From::Subconto(Counterparty::CODE),
        From::Subconto(Contract::CODE),
    );
    Mirror::on(REGISTER, CUSTOMER_ACCOUNTS)
        .when(f.side.name(), Side::Customer.code())
        .dim(f.counterparty.name(), counterparty)
        .dim(f.contract.name(), contract)
        .or_on(SUPPLIER_ACCOUNTS)
        .when(f.side.name(), Side::Supplier.code())
        .sign(-1)
        .dim(f.counterparty.name(), counterparty)
        .dim(f.contract.name(), contract)
        .compare(AMOUNT)
        .compare(CURRENCY)
        .extra_accounts(policy_settlement_accounts)
        .side_rules(&SettlementSide)
}

/// `engine.settlements_match_ledger`: the `settlements` register of a document equals its entries on
/// 361, 362, 681 (customers: Дт − Кт) and 631, 632, 371 (suppliers: Кт − Дт), per counterparty
/// and contract (derived from [`mirror`]).
pub fn settlements_match_ledger() -> MirrorRule {
    mirror().rule_of(&AMOUNT)
}

/// The side rules of `settlements`: the reason of a required contract.
struct SettlementSide;

impl SideRules for SettlementSide {
    fn problems(
        &self,
        ctx: &ReadCtx<'_>,
        input: &crate::platform::integrity::SideInput<'_>,
        out: &mut Vec<crate::platform::integrity::SideProblem>,
    ) -> Result<()> {
        currency_problems(ctx, input, out)
    }

    fn why(&self, kind: &str) -> &'static str {
        // The «Договір» analytics on the settlement accounts is the choice of the organization
        // (Закон № 996-XIV ст. 8 ч. 5). Інструкція № 291 itself asks for analytics by every invoice
        // or document of payment, not by contract, so the text does not ascribe it to the
        // Instruction.
        if kind == Contract::CODE {
            " (розрахунки з контрагентами програма веде за договорами; «Основного договору» в контрагента немає — оберіть договір)"
        } else {
            ""
        }
    }

    /// A side typed on a currency account (362, 632) without a currency amount under a hryvnia
    /// contract (a nonresident under a contract in hryvnia) keeps `curAmount` = amount, as every
    /// hryvnia contract does: the declaration takes the currency amount of a currency account,
    /// which such a side does not have.
    fn movement(
        &self,
        ctx: &ReadCtx<'_>,
        side: crate::platform::integrity::mirror::Side<'_>,
        account: &crate::accounts::Account,
        mut m: RegMovement,
    ) -> Result<RegMovement> {
        let contract = side_contract(account, side)?;
        // This is the currency of the contract. A code on its card that is not one of ISO 4217 is
        // an error, because the register keeps the amount in that currency.
        let currency = match contract {
            Some(c) => crate::accounting::fx::contract_currency_strict(ctx, Ref::new(c))?,
            None => Currency::UAH,
        };
        let foreign = !currency.is_uah();
        // A side under a foreign-currency contract on an account without currency (an advance on
        // 681 / 371) keeps the typed currency amount, never the hryvnias that the declaration puts
        // for such an account: the register reads `curAmount` in the currency of the contract
        // (Закон № 996-XIV ст. 9 ч. 3).
        if foreign && !account.currency {
            let cur = match side.cur {
                // A side without a currency amount, a hryvnia difference: moves no currency.
                SideCur::Unknown | SideCur::Difference => CurAmount::zero(currency),
                SideCur::Given(c) if c.currency() == currency => c.abs(),
                SideCur::Given(c) => {
                    return Err(crate::error::Error::validation(format!(
                        "Сума у валюті {} не відповідає валюті договору {currency}",
                        c.currency()
                    )));
                }
            };
            set_cur_amount(&mut m, cur);
            return Ok(m);
        }
        // A side with a currency amount keeps it (the accountant typed the currency).
        if !account.currency || side.cur != SideCur::Unknown {
            return Ok(m);
        }
        let hryvnia = contract.is_some() && !foreign;
        if hryvnia {
            set_cur_amount(&mut m, CurAmount::uah(side.net.abs()));
        }
        Ok(m)
    }
}

/// Sets the amount of a `settlements` movement in the currency of the contract (the register keeps
/// only the number).
fn set_cur_amount(m: &mut RegMovement, cur: CurAmount) {
    let key = SettlementRecord::F.cur_amount.name();
    for (name, value) in m.values.iter_mut() {
        if name == key {
            *value = ResValue::Amount(cur.amount());
        }
    }
}

/// The contract in the subconto of a side (`None` if it is blank or the account is not kept by
/// contract).
fn side_contract(
    account: &crate::accounts::Account,
    side: crate::platform::integrity::mirror::Side<'_>,
) -> Result<Option<Id>> {
    let text = account
        .subconto_index(Contract::CODE)
        .and_then(|i| side.subs[i].as_deref());
    crate::stored_id(text, "аналітика «Договір» проводки")
}

/// The exchange difference accounts: a currency side without a currency amount against them changes
/// only the hryvnia valuation (НП(С)БО 21 п. 8; the same list as for the money accounts,
/// `cash::register`).
const FX_DIFFERENCE_ACCOUNTS: &[&str] = &[
    crate::acc::OPERATING_EXCHANGE_GAINS.code(),
    crate::acc::OPERATING_EXCHANGE_LOSSES.code(),
    crate::acc::NON_OPERATING_EXCHANGE_GAINS.code(),
    crate::acc::NON_OPERATING_EXCHANGE_LOSSES.code(),
];

/// The currency rules for a side that the accountant types on a settlements account under a
/// contract (Закон № 996-XIV ст. 9 ч. 3: operations in a foreign currency are also recorded in the
/// currency of the settlements; НП(С)БО 21 п. 7 «а», 8: the revaluation works from it):
/// * the currency of the row, when chosen, is that of the contract: under a contract in hryvnia
///   there is no amount in a foreign currency;
/// * under a foreign-currency contract the side has its amount in the currency: its absence is an
///   error in «Введення залишків» (the other side there is 00, never an exchange difference) and a
///   warning in «Ручна операція» unless the other side is an exchange difference (714, 945, 744,
///   974).
///
/// «Інша операція» of the money documents takes the currency of its holder and is checked by its
/// module.
fn currency_problems(
    ctx: &ReadCtx<'_>,
    input: &crate::platform::integrity::SideInput<'_>,
    out: &mut Vec<crate::platform::integrity::SideProblem>,
) -> Result<()> {
    use crate::platform::integrity::{Place, SideProblem};
    if input.place == Place::MoneyDoc {
        return Ok(());
    }
    let Some(contract) = side_contract(input.account, input.side)? else {
        return Ok(());
    };
    let Some(item) = ctx.catalog_item_opt(&contract)? else {
        return Ok(());
    };
    let code = crate::accounting::fx::currency_of(ctx, &item)?;
    // The currency of the row is that of the contract, for a hryvnia contract too. Under a contract
    // in hryvnia there is no amount in a foreign currency: the analytics of 362 / 632 is «у валюті,
    // обумовленій договором» (Інструкція № 291), and a hryvnia debt of a nonresident is not
    // revalued (П(С)БО 21 п. 4), so no exchange difference of it is kept in a currency either. A
    // hryvnia chosen as the currency of the row is the currency of the contract.
    if let Some(cur) = input.currency
        && let Some(c) = ctx.catalog_item_opt(&cur)?
        && c.code.trim() != code
    {
        out.push(SideProblem::error(
            "currency",
            format!(
                "валюта {} {} не збігається з валютою договору «{}» ({code})",
                if input.place == Place::Opening {
                    "рядка"
                } else {
                    "проводки"
                },
                c.code,
                item.name
            ),
        ));
    }
    if !crate::accounting::fx::is_foreign(&code) {
        return Ok(());
    }
    if input.side.cur.has_amount() || input.side.net.is_zero() {
        return Ok(());
    }
    let fx = input.other.is_some_and(|o| {
        input.chart.get(o).is_some()
            && FX_DIFFERENCE_ACCOUNTS
                .iter()
                .any(|a| input.chart.is_under(o, a))
    });
    if input.place == Place::Opening {
        out.push(SideProblem::error(
            "curAmount",
            format!(
                "договір «{}» — у валюті {code}: вкажіть суму у валюті",
                item.name
            ),
        ));
    } else if !fx {
        out.push(SideProblem::notice(
            "curAmount",
            format!(
                "договір «{}» — у валюті {code}, а суму у валюті не вказано: без неї рядок змінює лише гривневу оцінку розрахунків, як курсова різниця (кор. рахунок 714, 945, 744 або 974); перевірте суму у валюті (Закон № 996-XIV ст. 9 ч. 3)",
                item.name
            ),
            |m| {
                crate::notice::Notice::new(
                    crate::accounting::invariants::notices::records::EngineRecordNotice::CurrencyAmountMissing,
                    m,
                )
            },
        ));
    }
    Ok(())
}

/// Settlement accounts the accounting policy puts instead of 361/362/681 and 631/632/371
/// (section `settlement_accounts`: `customers`, `customersForeign`, `advancesReceived`;
/// `suppliers`, `suppliersForeign`, `advancesIssued`).
fn policy_settlement_accounts(
    ctx: &ReadCtx<'_>,
    _chart: &Chart,
    org: &Id,
    date: NaiveDate,
) -> Result<Vec<Vec<String>>> {
    let (customers, suppliers) = SettlementAccounts::policy_overrides(&ctx.policy(org, date)?)?;
    Ok(vec![customers, suppliers])
}

/// The contract a settlement side gets when the accountant leaves it blank: the «Основний договір»
/// of the counterparty on the side. It is found by the mark of the card, never as «the only
/// contract of the counterparty» (a small deal without a separate contract must not land on the
/// contract of a project; [`super::main_contract`]).
pub fn default_contract(
    ctx: &dyn engine::posting::BoundedReads,
    org: &Id,
    counterparty: crate::typed::Ref<crate::kinds::Counterparty>,
    party: &str,
) -> Result<Option<Id>> {
    // saturate: a party that does not parse is a supplier (the side of a credit account)
    let side = Side::parse(party).unwrap_or(Side::Supplier);
    Ok(super::main_contract::find(ctx, org, counterparty, side)?.map(|c| c.id))
}

/// Fills a blank contract of a settlement side whose counterparty is chosen ([`default_contract`]).
/// Returns whether the subconto changed. For an account without the settlement register, see
/// [`fill_only_contract`].
pub fn fill_contract(
    ctx: &dyn engine::posting::BoundedReads,
    org: &Id,
    accounts: &RegisterAccounts,
    account: &str,
    subs: &mut [Option<String>; 3],
) -> Result<bool> {
    let Some((ms, acc)) = accounts
        .mirror_of(account)
        .filter(|(m, _)| m.register() == REGISTER)
    else {
        return Ok(false);
    };
    // saturate: a mirror without the side is of the suppliers
    let party = ms.when("side").unwrap_or("SUPPLIER");
    let (Some(cp_pos), Some(c_pos)) = (
        acc.subconto_index(Counterparty::CODE),
        acc.subconto_index(Contract::CODE),
    ) else {
        return Ok(false);
    };
    if subs[c_pos].as_deref().is_some_and(|s| !s.is_empty()) {
        return Ok(false);
    }
    let what = "аналітика «Контрагент» проводки";
    let Some(cp) = crate::stored_id(subs[cp_pos].as_deref(), what)? else {
        return Ok(false);
    };
    match default_contract(ctx, org, crate::typed::Ref::new(cp), party)? {
        Some(c) => {
            subs[c_pos] = Some(c.to_string());
            Ok(true)
        }
        None => Ok(false),
    }
}

/// Fills a blank contract on an account kept by counterparty and contract without the settlement
/// register (377 with the customs, 685, …) with the only contract of the counterparty with the
/// organization, whatever its kind; for a settlement account, see [`fill_contract`]. Used for the
/// corresponding account of «Інша операція» of the money documents: without it, «Інше списання» on
/// 377 leaves the contract blank, and the balance of 377 spreads between the contract of the
/// customs declarations and none. Returns whether the subconto changed.
///
/// A settlement account is never filled here: its blank contract is the «Основний договір» or none,
/// never «the only contract of the counterparty».
pub fn fill_only_contract(
    ctx: &dyn crate::posting::BoundedReads,
    org: &Id,
    accounts: &RegisterAccounts,
    account: &str,
    subs: &mut [Option<String>; 3],
) -> Result<bool> {
    if accounts
        .mirror_of(account)
        .is_some_and(|(m, _)| m.register() == REGISTER)
    {
        return Ok(false);
    }
    let Some(acc) = accounts.chart.get(account) else {
        return Ok(false);
    };
    let (Some(cp_pos), Some(c_pos)) = (
        acc.subconto_index(Counterparty::CODE),
        acc.subconto_index(Contract::CODE),
    ) else {
        return Ok(false);
    };
    if subs[c_pos].as_deref().is_some_and(|s| !s.is_empty()) {
        return Ok(false);
    }
    let what = "аналітика «Контрагент» проводки";
    let Some(cp) = crate::stored_id(subs[cp_pos].as_deref(), what)? else {
        return Ok(false);
    };
    let cp_id = cp;
    // Read the counterparty's contracts through the owner index: filling a form reads by key and
    // gets every one of them, not the whole catalog and not a silently truncated page.
    let fits: Vec<_> = ctx
        .catalog_items_of_owner(Contract::CODE, &cp_id)?
        .into_iter()
        .map(|c| {
            let of_cp = c
                .data
                .read(crate::core_catalogs::ContractData::F.counterparty)?;
            Ok(
                (c.org.as_ref() == Some(org) && of_cp.is_some_and(|r| r.id() == cp_id))
                    .then_some(c),
            )
        })
        .filter_map(Result::transpose)
        .collect::<Result<_>>()?;
    match fits.as_slice() {
        [only] => {
            subs[c_pos] = Some(only.id.to_string());
            Ok(true)
        }
        _ => Ok(false),
    }
}

/// The metadata of `engine.settlements_match_ledger`; the documents of its operations are in the
/// chapter «Розрахунки з контрагентами».
pub(crate) fn meta(m: RuleMeta) -> RuleMeta {
    let (y, mo, d) = LEDGER_REDACTION;
    m.norm(Basis::verified("Закон № 996-XIV", "ст. 9 ч. 3 абз. 2", y, mo, d))
        .also(Basis::verified("Наказ Мінфіну № 356", "п. 7", 2023, 11, 6))
        .also(Basis::verified(
            "Інструкція № 291",
            "рах. 36, 37, 63, 68",
            2025,
            12,
            23,
        ))
        .area("mirror")
        .level(Level::L2)
        .gate(Gate::Commit)
        .outcome(Outcome::Bug)
        .since(SINCE)
        .cost(Cost::PerRecorder)
        .registers(&["settlements"])
        // The settlement accounts of the accounting policy may be any account.
        .accounts(&[ANY_ACCOUNT])
        // These are the documents of the core. The modules declare theirs with
        // `AppBuilder::legal_path`; the core does not spell out the codes of the modules.
        .legal_paths(&["opening_balance", "manual_operation"])
        .violation_test(
            "engine/crates/engine/tests/it/integrity_framework.rs::a_settlement_entry_without_its_register_movement_is_rolled_back",
        )
}

/// `engine.settlements_currency_matches_ledger`: the currency amount of the `settlements` register
/// of a document equals the currency amount of its entries on the currency settlement accounts
/// (362, 632 and the accounts the policy adds, `policy_settlement_accounts`), per counterparty and
/// contract. On a hryvnia account of a hryvnia contract the register keeps `curAmount` = amount
/// (Закон № 996-XIV ст. 9 ч. 3 абз. 1; Інструкція № 291 субрах. 362 — «в гривнях та валюті,
/// обумовленій договором»). An advance under a contract in a foreign currency (371, 681, hryvnia
/// accounts) is a non-monetary item kept at the rate of the advance (НП(С)БО 21 п. 6, 7 б)): the
/// register keeps it in the currency of the contract, the ledger does not, so such a key is not
/// compared ([`foreign_contract`]).
pub fn settlements_currency_matches_ledger() -> MirrorRule {
    mirror().rule_of(&CURRENCY)
}

/// Whether the contract of a key of `settlements` is in a foreign currency (its `currency` is
/// not the hryvnia); a key without a contract is a hryvnia one.
fn foreign_contract(ctx: &CheckCtx<'_>, key: &[(&str, Option<String>)]) -> Result<bool> {
    let contract = key
        .iter()
        .find(|(d, _)| *d == "contract")
        .and_then(|(_, v)| v.as_deref());
    let Some(contract) = crate::stored_id(contract, "вимір «Договір» регістра")?
    else {
        return Ok(false);
    };
    let Some(item) = ctx.read.catalog_item_opt(&contract)? else {
        return Ok(false);
    };
    let Some(currency) = item.data.get_id("currency")? else {
        return Ok(false);
    };
    Ok(ctx
        .read
        .catalog_item_opt(&currency)?
        .is_some_and(|c| c.code != crate::info::UAH))
}

/// The metadata of `engine.settlements_currency_matches_ledger`.
pub(crate) fn currency_meta(m: RuleMeta) -> RuleMeta {
    let (y, mo, d) = LEDGER_REDACTION;
    m.norm(Basis::verified("Закон № 996-XIV", "ст. 9 ч. 3 абз. 1", y, mo, d))
        .also(Basis::verified("Закон № 996-XIV", "ст. 9 ч. 3 абз. 2", y, mo, d))
        .also(Basis::verified(
            "Інструкція № 291",
            "субрах. 362, 632",
            2025,
            12,
            23,
        ))
        .also(Basis::verified(
            "НП(С)БО 21 «Вплив змін валютних курсів»",
            "п. 6, 7 б)",
            2024,
            11,
            5,
        ))
        .area("mirror")
        .level(Level::L2)
        .gate(Gate::Commit)
        .outcome(Outcome::Bug)
        .since(SINCE)
        .cost(Cost::PerRecorder)
        .registers(&["settlements"])
        .accounts(&[ANY_ACCOUNT])
        .legal_paths(&["opening_balance", "manual_operation"])
        .violation_test(
            "engine/crates/engine/tests/it/integrity_core_rules.rs::a_currency_amount_of_the_settlements_other_than_on_362_is_rolled_back",
        )
}
