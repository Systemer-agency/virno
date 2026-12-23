//! The ledger rules of the service «Розрахунки з контрагентами»:
//!
//! * `engine.settlements_vat_matches_events` (document, template Т12): the VAT a document puts into
//!   the settlements of a contract (`settlements.vatAmount`, the VAT inside the debt or the
//!   payment) is the VAT of its first-event movements of `vat_events` for that contract. A supply
//!   grows the debt by its VAT, and a payment, a return or a refund of the first event moves it
//!   back by the same VAT (ПКУ п. 187.1, 198.2: the first event is the earlier of the supply and
//!   the payment; the two registers of the core state one fact). A movement that settles debts (a
//!   payment, a netting) holds the VAT inside the debts it settles and states the VAT of its first
//!   event in its attributes ([`super::service::FIRST_EVENT_VAT`]);
//! * `engine.contract_payments_have_vat_events` (document, a warning): the money a document pays or
//!   receives on the settlements of a contract of supply ([`super::contract_side`]: 36x, 63x, 371,
//!   681 and the policy accounts of every contract; 377, 685 … of a sale or a purchase) is the
//!   money of its `vat_events` `PAYMENT` events, when the payment is a first event
//!   ([`crate::accounting::vat::payment::payment_direction`]): the postings of a payment (the debt
//!   and the advance by the settlements and 377) and the cover of the first event (`vat_events`,
//!   the tax invoices on advances, «Сформувати ПН», the control of 643) state one fact (ПКУ
//!   п. 187.1 «а», 198.2). A manual operation Дт 311 Кт 361 writes no event and is reported;
//! * `engine.settlements_vat_within_amount` (state): at the end of every month the VAT of the
//!   settlements of a contract is never more than its balance, and a settled contract holds no VAT
//!   (ПКУ п. 193.1: the VAT is a part of the amount with VAT);
//! * `engine.advance_accounts_sign` (state, template Т2): at the end of every month an advance
//!   account is never on the side of a debt for a contract. 681 «Розрахунки за авансами одержаними»
//!   (and the account the policy names for the advances received) has no debit balance, and 371
//!   «Розрахунки за виданими авансами» (advances issued) no credit balance (Інструкція № 291,
//!   субрах. 371, 681; a debit 681 is a defect: a sale offset an advance the ledger kept on 361);
//! * `engine.settlements_debt_advance_split` (state): the ledger splits the settlements of a
//!   contract into the debt (361/362, 631/632) and the advance (681, 371) as the register says:
//!   debt = max(register, 0), advance = max(−register, 0), or an overpayment kept on the debt
//!   account (credit 361, debit 631). A debt and an advance left together under one contract are
//!   shown apart in the balance sheet (НП(С)БО 1 розд. IV п. 3 абз. 2: згортання статей активів і
//!   зобов'язань неприпустиме) until the advance is offset. The closing step «Контроль грошових
//!   коштів і розрахунків» reports it through the registry (one check, one rule);
//! * `engine.settlements_party_account` (state): at the end of the area the debt of a contract is
//!   on the sub-account of its party: a nonresident on 362 / 632, a domestic party on 361 / 631,
//!   whatever the currency of the contract (Інструкція № 291 рах. 36, 63: розрахунки «з
//!   вітчизняними» / «з іноземними» покупцями й постачальниками). Documents posted by earlier
//!   releases put a nonresident under a hryvnia contract on 361 / 631, and a domestic party under a
//!   currency contract on 362 / 632; a later document goes to the party's sub-account, so the
//!   contract keeps its balance on two sub-accounts. The rule warns and names the transfer (a
//!   manual operation Дт 631 Кт 632 / Дт 362 Кт 361) or the repost of the documents of an open
//!   period: the program never changes posted documents itself.
//! * `engine.opening_settlements_currency_amount` (document): an opening of settlements (a document
//!   of the openings, its other side is 00) under a contract in a currency with an amount in
//!   hryvnias has its amount in the currency: an opening is never an exchange difference, and the
//!   revaluation works from the amount in the currency (Закон № 996-XIV ст. 9 ч. 3: operations in a
//!   foreign currency are recorded also in the currency of the settlements; НП(С)БО 21 п. 7 «а»,
//!   8). The validation of the document rejects a row without it, and the rule finds the openings
//!   posted earlier by «Введення залишків», which put the hryvnias as the currency amount of such a
//!   row, and by the wizard, which put the amount of the debt into the advance.

use crate::acc;
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::rc::Rc;

use chrono::{Datelike, NaiveDate};
use kernel::{Amount, Id, MomentBound};
use serde_json::json;

use super::{Position, REGISTER, Side, SideAccounts};
use crate::accounting::format::money;
use crate::accounting::fx::contract_currency_of;
use crate::accounting::invariants::SINCE;
use crate::accounting::registers::vat_events::{VatDirection, VatEventKind};
use crate::accounting::vat::VAT_EVENTS;
use crate::error::Result;
use crate::gl::AccountQuery;
use crate::platform::closing::Link;
use crate::platform::integrity::{
    Area, Basis, CheckCtx, Cost, Finding, Gate, Invariant, InvariantKind, Level, Outcome,
    RecorderData, RuleMeta,
};
use crate::registers::DimFilter;

/// Code of the settlements VAT rule.
pub const SETTLEMENTS_VAT_MATCHES_EVENTS: &str = "engine.settlements_vat_matches_events";
/// Code of the rule that checks the money paid under a contract against its `PAYMENT` events.
pub const CONTRACT_PAYMENTS_HAVE_VAT_EVENTS: &str = "engine.contract_payments_have_vat_events";
/// Code of the rule that keeps the VAT of a settlements balance within the balance.
pub const SETTLEMENTS_VAT_WITHIN_AMOUNT: &str = "engine.settlements_vat_within_amount";
pub const SETTLEMENTS_NO_VAT_OUTSIDE_VAT: &str = "engine.settlements_no_vat_outside_vat";
/// Code of the advance account sign rule.
pub const ADVANCE_ACCOUNTS_SIGN: &str = "engine.advance_accounts_sign";
/// Code of the debt / advance split rule.
pub const SETTLEMENTS_DEBT_ADVANCE_SPLIT: &str = "engine.settlements_debt_advance_split";
/// Code of the party sub-account rule.
pub const SETTLEMENTS_PARTY_ACCOUNT: &str = "engine.settlements_party_account";
/// Code of the rule on the currency amount of a settlements opening.
pub const OPENING_SETTLEMENTS_CURRENCY_AMOUNT: &str = "engine.opening_settlements_currency_amount";

const I291: &str = "Інструкція № 291 (План рахунків)";
/// The settlements with counterparties: 36, 37, 63, 68 (Інструкція № 291).
const COUNTERPARTY_SETTLEMENTS: &[&str] = &[
    acc::CUSTOMERS.code(),
    acc::OTHER_DEBTORS_GROUP.code(),
    acc::SUPPLIERS_GROUP.code(),
    acc::OTHER_SETTLEMENTS.code(),
];
/// The redaction of Інструкція № 291 the rules were checked against (23.12.2025, z1728-25).
const I291_REDACTION: kernel::trace::Redaction = (2025, 12, 23);
const PKU: &str = "Податковий кодекс України";
const LAW_996: &str = "Закон № 996-XIV";
/// The redaction of Закон № 996-XIV read (zakon.rada.gov.ua/laws/show/996-14,
/// «Редакція від 01.04.2026»).
const LAW_996_REDACTION: kernel::trace::Redaction = (2026, 4, 1);
const NP21: &str = "НП(С)БО 21 «Вплив змін валютних курсів»";
/// The redaction of НП(С)БО 21 (z0515-00, «Редакція від 05.11.2024»).
const NP21_REDACTION: kernel::trace::Redaction = (2024, 11, 5);
const PKU_REDACTION: kernel::trace::Redaction = (2026, 11, 1);

/// The last day of the month of `date`.
pub(crate) fn month_end(date: NaiveDate) -> NaiveDate {
    kernel::dates::last_day_of_month(date)
}

/// Returns the month ends of an organization's books that fall within the area: from the month of
/// its first entry or movement to the end of the area (or the month of its last row).
pub(crate) fn data_month_ends(ctx: &CheckCtx<'_>, org: &Id, area: &Area) -> Result<Vec<NaiveDate>> {
    let (f1, l1) = ctx.read.entries_span(org)?;
    let (f2, l2): (Option<NaiveDate>, Option<NaiveDate>) = ctx
        .read
        .conn()
        .prepare_cached(
            "SELECT MIN(date), MAX(date) FROM led_core_reg_movements WHERE org_id = ?1",
        )?
        .query_row([org], |r| Ok((r.get(0)?, r.get(1)?)))?;
    let (Some(first), Some(last)) = (
        [f1, f2].into_iter().flatten().min(),
        [l1, l2].into_iter().flatten().max(),
    ) else {
        return Ok(Vec::new());
    };
    // saturate: an area without an end ends with the books
    let stop = month_end(area.to.map_or(last, |t| t.max(last)));
    let mut out = Vec::new();
    let mut end = month_end(first);
    while end <= stop {
        let in_area = area.from.is_none_or(|f| end >= f) && area.to.is_none_or(|t| end <= t);
        if in_area {
            out.push(end);
        }
        end = month_end(end + chrono::Duration::days(1));
    }
    Ok(out)
}

/// Calls [`SideAccounts::resolve`] once per check and (organization, date, side, party), because
/// the advance rules resolve the accounts of every side at the end of every month, and again for
/// every contract of the month.
fn side_accounts(
    ctx: &CheckCtx<'_>,
    org: &Id,
    date: NaiveDate,
    side: Side,
    foreign: bool,
) -> Result<Rc<SideAccounts>> {
    type Memo = RefCell<HashMap<(Id, NaiveDate, Side, bool), Rc<SideAccounts>>>;
    let memo = ctx.shared_typed::<Memo>("engine.side_accounts", Default::default);
    let key = (*org, date, side, foreign);
    if let Some(a) = memo.borrow().get(&key) {
        return Ok(Rc::clone(a));
    }
    let a = Rc::new(SideAccounts::resolve(&ctx.read, org, date, side, foreign)?);
    memo.borrow_mut().insert(key, Rc::clone(&a));
    Ok(a)
}

/// The subconto «Контрагент» and «Договір» of a side of an entry, by kind.
fn party_of(ctx: &CheckCtx<'_>, account: &str, sub: &[Option<String>; 3]) -> [Option<String>; 2] {
    let kinds = ctx
        .chart
        .get(account)
        .map(|a| a.subconto.clone())
        // saturate: an account that is not in the chart has no analytics
        .unwrap_or_default();
    let of = |kind: &str| {
        kinds
            .iter()
            .position(|k| k == kind)
            .and_then(|i| sub.get(i).cloned().flatten())
            .filter(|s| !s.is_empty())
    };
    [of("counterparty"), of("contract")]
}

// --- engine.settlements_vat_matches_events -------------------------------------------------------

/// The `vat_events` events that record a contract's first event (ПКУ п. 187.1, 198.2): the supply,
/// its return and the payment. The minimum base, a conditional supply, a supply that is not an
/// object of VAT and the compensating liabilities are not settlements.
const SETTLEMENT_EVENTS: &[VatEventKind] = &[
    VatEventKind::Shipment,
    VatEventKind::Return,
    VatEventKind::Payment,
];

/// The dimensions and resources of `settlements` and `vat_events`.
const S: super::register::SettlementRecordFields = super::SettlementRecord::F;
const V: crate::accounting::registers::vat_events::VatEventRecordFields =
    crate::accounting::registers::vat_events::VatEventRecord::F;

pub struct SettlementsVatMatchesEvents;

/// The VAT of one key of a document in the settlements and in its first-event movements.
#[derive(Default)]
struct KeySums {
    settlements: Amount,
    events: Amount,
    /// The document moves the settlements of the key.
    moved: bool,
}

impl Invariant for SettlementsVatMatchesEvents {
    fn code(&self) -> &str {
        SETTLEMENTS_VAT_MATCHES_EVENTS
    }

    fn label(&self) -> &str {
        "ПДВ у розрахунках з контрагентами відповідає подіям ПДВ документа"
    }

    fn norm(&self) -> &str {
        "ПКУ п. 187.1, 198.2 (перша подія — відвантаження або оплата); узгодженість двох регістрів ядра"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::Document
    }

    fn meta(&self) -> RuleMeta {
        let (y, m, d) = PKU_REDACTION;
        RuleMeta::of(self)
            .norm(Basis::verified(PKU, "п. 187.1", y, m, d))
            .also(Basis::verified(PKU, "п. 198.2", y, m, d))
            .area("vat")
            .level(Level::L2)
            .gate(Gate::Commit)
            // The two core registers record one fact, so a difference is a defect of the program.
            // An asset sold on 377 has its first event without settlements, so such a key is not
            // compared; with such keys left out, there are 0 findings in every accounting scenario
            // and the 5 demo templates.
            .outcome(Outcome::Bug)
            .since(SINCE)
            .cost(Cost::PerRecorder)
            .registers(&[REGISTER, VAT_EVENTS])
            // The documents of the modules declare themselves (`app.legal_path`); the core writes
            // the settlements and the first-event state of the opening balances.
            .legal_paths(&["opening_balance"])
            .violation_scenario("trade/a-sale-with-settlements-vat-off-its-events-is-rolled-back")
    }

    fn check_document(
        &self,
        ctx: &CheckCtx<'_>,
        doc: &RecorderData,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        if crate::accounting::vat::vat_of_another_first_event(ctx.read.app(), &doc.doc_type) {
            // The VAT of its settlements is the first event of another document (the transfer to a
            // commission agent): its own events hold only the input VAT of its rows.
            return Ok(());
        }
        // (counterparty, contract, side) → the VAT of the settlements and of the events, the key
        // has a settlements movement
        let mut sums: BTreeMap<(String, String, &'static str), KeySums> = BTreeMap::new();
        let mut events_seen = false;
        for m in doc.movements.iter().filter(|m| m.source == "primary") {
            // This is the key of both registers: `settlements` and `vat_events` name it the same
            // way.
            let (Some(cp), Some(contract)) = (
                m.row.dim(S.counterparty.name()),
                m.row.dim(S.contract.name()),
            ) else {
                continue;
            };
            let signed = |v: Amount| if m.sign < 0 { -v } else { v };
            if m.register == REGISTER {
                let Some(side) = m.row.dim(S.side.name()).and_then(Side::parse) else {
                    continue;
                };
                let e = sums
                    .entry((cp.to_string(), contract.to_string(), side.code()))
                    .or_default();
                // A movement that settles debts (a payment, a netting) holds the VAT of the debts
                // it settles; the VAT of the first event it records is in its attributes.
                e.settlements += signed(super::service::first_event_vat(m)?);
                e.moved = true;
            } else if m.register == VAT_EVENTS {
                let Some(event) = m
                    .row
                    .dim(V.event.name())
                    .and_then(VatEventKind::parse)
                    .filter(|e| SETTLEMENT_EVENTS.contains(e))
                else {
                    continue;
                };
                let side = match m.row.dim(V.direction.name()).and_then(VatDirection::parse) {
                    Some(VatDirection::Out) => Side::Customer,
                    Some(VatDirection::In) => Side::Supplier,
                    None => continue,
                };
                events_seen = true;
                // A supply grows the debt by its VAT; a payment, a return and a refund of an
                // advance (a payment with sign −1) move the settlements the other way.
                let v = signed(m.row.amount(V.vat_amount.name())?);
                sums.entry((cp.to_string(), contract.to_string(), side.code()))
                    .or_default()
                    .events += if event == VatEventKind::Shipment {
                    v
                } else {
                    -v
                };
            }
        }
        if !events_seen {
            // A document without first-event movements (a non-payer, a document of another kind)
            // puts no first-event VAT into the settlements, so there is nothing to compare.
            return Ok(());
        }
        for ((cp, contract, side), sum) in sums {
            let KeySums {
                settlements,
                events,
                moved,
            } = sum;
            // A debt the document keeps outside the register (an asset sold on 377 «інші дебітори»)
            // has its first event but no settlements to compare.
            if !moved || settlements == events {
                continue;
            }
            let difference = settlements - events;
            out.push(
                Finding::new(format!(
                    "ПДВ у розрахунках з контрагентом (Контрагент: {}; Договір: {}) — {}, а в подіях ПДВ документа — {} (різниця {})",
                    ctx.name(&cp),
                    ctx.name(&contract),
                    money(settlements),
                    money(events),
                    money(difference),
                ))
                .document(doc.id)
                .key(json!({"counterparty": cp, "contract": contract, "side": side}))
                .magnitude(difference.abs().decimal())
                .details(json!({
                    "key": {"counterparty": cp, "contract": contract, "side": side},
                    "settlementsVat": settlements,
                    "eventsVat": events,
                    "difference": difference,
                }))
                .cause("ПДВ, який документ записав у розрахунки за договором, відрізняється від ПДВ першої події, з якої складається податкова накладна чи податковий кредит")
                .fix("Перепроведіть документ; якщо розбіжність лишається, повідомте про помилку програми (Ctrl+Shift+B)"),
            );
        }
        Ok(())
    }
}

// --- engine.contract_payments_have_vat_events ----------------------------------------------------

/// The money a document pays or receives on the settlements of a contract and its `PAYMENT`
/// events, per (counterparty, contract, direction).
#[derive(Default)]
struct PaymentSums {
    /// Payments less refunds by the entries money ↔ the settlements of the contract.
    money: Amount,
    /// `PAYMENT` events of `vat_events` (amount with VAT, signed).
    events: Amount,
    /// The side of the settlements the money is on (`None` if there are only events).
    side: Option<Side>,
}

pub struct ContractPaymentsHaveVatEvents;

/// Loads the accounts of an organization's registers on a date, once per check.
fn register_accounts(
    ctx: &CheckCtx<'_>,
    org: &Id,
    date: NaiveDate,
) -> Result<Rc<crate::register_side::RegisterAccounts>> {
    type Memo = RefCell<HashMap<(Id, NaiveDate), Rc<crate::register_side::RegisterAccounts>>>;
    let memo = ctx.shared_typed::<Memo>("engine.register_accounts", Default::default);
    if let Some(a) = memo.borrow().get(&(*org, date)) {
        return Ok(Rc::clone(a));
    }
    let a = Rc::new(crate::register_side::RegisterAccounts::load(
        &ctx.read, org, date,
    )?);
    memo.borrow_mut().insert((*org, date), Rc::clone(&a));
    Ok(a)
}

impl Invariant for ContractPaymentsHaveVatEvents {
    fn code(&self) -> &str {
        CONTRACT_PAYMENTS_HAVE_VAT_EVENTS
    }

    fn label(&self) -> &str {
        "Оплату за договором записано першою подією ПДВ"
    }

    fn norm(&self) -> &str {
        "ПКУ п. 187.1 «а» (дата зарахування коштів від покупця), п. 198.2 (дата списання коштів в оплату товарів); одна перша подія договору для проводок і податкових накладних"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::Document
    }

    fn meta(&self) -> RuleMeta {
        let (y, m, d) = PKU_REDACTION;
        RuleMeta::of(self)
            .norm(Basis::verified(PKU, "п. 187.1 «а»", y, m, d))
            .also(Basis::verified(PKU, "п. 198.2", y, m, d))
            .area("vat")
            .level(Level::L2)
            // A new rule: a warning until the triage; the triage of 18.11.2026 (tr-c-01) left no
            // finding in the accounting scenarios and the demo templates.
            .gate(Gate::Integrity)
            .outcome(Outcome::Warn)
            .since("0.13.1")
            .cost(Cost::PerRecorder)
            .registers(&[VAT_EVENTS])
            .accounts(&[
                acc::CASH.code(),
                acc::BANK_ACCOUNTS.code(),
                acc::CUSTOMERS.code(),
                acc::OTHER_DEBTORS_GROUP.code(),
                acc::SUPPLIERS_GROUP.code(),
                acc::OTHER_SETTLEMENTS.code(),
            ])
    }

    fn check_document(
        &self,
        ctx: &CheckCtx<'_>,
        doc: &RecorderData,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        let chart = &ctx.chart;
        let is_money = |code: &str| {
            chart.is_under(code, crate::acc::CASH.code())
                || chart.is_under(code, crate::acc::BANK_ACCOUNTS.code())
        };
        // The entries money ↔ an account with a counterparty and a contract: the candidates.
        let carries_contract = |code: &str| {
            chart.get(code).is_some_and(|a| {
                a.subconto_index("counterparty").is_some() && a.subconto_index("contract").is_some()
            })
        };
        let candidates: Vec<_> = doc
            .entries
            .iter()
            .filter(|e| e.source == "primary")
            .filter_map(|e| {
                let g = &e.entry;
                if is_money(&g.dr) && carries_contract(&g.cr) {
                    Some((g.cr.as_str(), &g.cr_sub, true, g.amount))
                } else if is_money(&g.cr) && carries_contract(&g.dr) {
                    Some((g.dr.as_str(), &g.dr_sub, false, g.amount))
                } else {
                    None
                }
            })
            .collect();
        if candidates.is_empty() {
            return Ok(());
        }
        // If the accountant marks a payment as without VAT (the document's rate «Звільнено», «Не є
        // об'єктом» or «Без ПДВ», the mode of the operation), the money documents write no first
        // event for it, so there is nothing to compare.
        let document = ctx.read.document_opt(&doc.id)?;
        let mut rate = String::new();
        if let Some(d) = &document {
            rate = crate::fields::Fields::text_of(&d.header, "vatRate", "Ставка ПДВ")?;
            if !rate.is_empty() && !crate::accounting::vat::has_percent(&rate) {
                return Ok(());
            }
        }
        // The money in a foreign currency (a currency holder): its side of the entry has an amount
        // in the currency.
        let foreign_holder = doc.entries.iter().any(|e| {
            let g = &e.entry;
            [(&g.dr, g.dr_cur), (&g.cr, g.cr_cur)]
                .into_iter()
                .any(|(acc, cur)| {
                    is_money(acc) && cur.is_some_and(|c| c.currency() != kernel::Currency::UAH)
                })
        });
        let accounts = register_accounts(ctx, &doc.org, doc.date)?;
        let mut sums: BTreeMap<(Id, Id, &'static str), PaymentSums> = BTreeMap::new();
        let mut paid_any = false;
        for (account, subs, money_in, amount) in candidates {
            let Some(cs) = super::contract_side(&ctx.read, &accounts, account, subs)? else {
                continue;
            };
            paid_any = true;
            let Some(direction) = crate::accounting::vat::payment::payment_direction(
                &ctx.read,
                &doc.org,
                doc.date,
                cs.side,
                crate::typed::Ref::new(cs.counterparty),
                crate::typed::Ref::new(cs.contract),
            )?
            else {
                continue;
            };
            let signed = if super::payments::is_payment(cs.side, money_in) {
                amount
            } else {
                -amount
            };
            let sum = sums
                .entry((cs.counterparty, cs.contract, direction))
                .or_default();
            sum.money += signed;
            sum.side = Some(cs.side);
        }
        if !paid_any {
            return Ok(());
        }
        for m in doc.movements.iter().filter(|m| {
            m.source == "primary"
                && m.register == VAT_EVENTS
                && m.row.dim(V.event.name()) == Some(VatEventKind::Payment.code())
        }) {
            let (Some(cp), Some(contract), Some(direction)) = (
                m.row.ref_id(V.counterparty)?,
                m.row.ref_id(V.contract)?,
                match m.row.dim(V.direction.name()).and_then(VatDirection::parse) {
                    Some(VatDirection::Out) => Some(crate::accounting::vat::OUT),
                    Some(VatDirection::In) => Some(crate::accounting::vat::IN),
                    _ => None,
                },
            ) else {
                continue;
            };
            let v = m.row.amount(
                crate::accounting::registers::vat_events::VatEventRecord::F
                    .amount_with_vat
                    .name(),
            )?;
            sums.entry((cp, contract, direction)).or_default().events +=
                if m.sign < 0 { -v } else { v };
        }
        for (
            (cp, contract, direction),
            PaymentSums {
                money: paid,
                events,
                side,
            },
        ) in sums
        {
            // Paying a debt for supplies made before the organization registered as a VAT payer is
            // no first event. This is decided as for the money document, by
            // `vat::payment::resolve`.
            let paid = match (&document, side) {
                (Some(d), Some(side)) => {
                    paid - crate::accounting::vat::payment::outside_first_event(
                        &ctx.read,
                        d,
                        (side, cp, contract),
                        &rate,
                        foreign_holder,
                        paid,
                    )?
                }
                _ => paid,
            };
            if paid == events {
                continue;
            }
            let difference = paid - events;
            let (cp, contract) = (cp.to_string(), contract.to_string());
            let what = if direction == crate::accounting::vat::OUT {
                "податкових зобов'язань (п. 187.1 «а» ПКУ)"
            } else {
                "податкового кредиту (п. 198.2 ПКУ)"
            };
            out.push(
                Finding::new(format!(
                    "Оплата за договором (Контрагент: {}; Договір: {}) — {}, а подій ПДВ «Оплата» документа — {} (різниця {}): перша подія {what} рахується без цієї оплати",
                    ctx.name(&cp),
                    ctx.name(&contract),
                    money(paid),
                    money(events),
                    money(difference),
                ))
                .document(doc.id)
                .key(json!({"counterparty": cp, "contract": contract, "direction": direction}))
                .magnitude(difference.abs().decimal())
                .details(json!({
                    "key": {"counterparty": cp, "contract": contract, "direction": direction},
                    "paid": paid,
                    "eventsPaid": events,
                    "difference": difference,
                }))
                .cause("Кошти за договором надійшли чи списані документом, що не записав першу подію ПДВ: податкова накладна на аванс, «Сформувати ПН» і контроль 643 не бачать цієї оплати, а проводки оплати її бачать")
                .fix("Оплату покупця чи постачальнику вводьте документом «Оплата від покупця» / «Оплата постачальнику» або «Інше надходження» / «Інше списання» на рахунок розрахунків за договором, а не ручною операцією; перепроведіть документ"),
            );
        }
        Ok(())
    }
}

// --- engine.settlements_vat_within_amount --------------------------------------------------------

// --- engine.settlements_no_vat_outside_vat -------------------------------------------------------

/// The invariant «нуль ПДВ для договорів „Без ПДВ“ і неплатника»: a document puts no VAT into the
/// settlements of a contract «без ПДВ» (`vatMode` `NONE`; an export contract keeps the VAT of
/// services supplied in Ukraine, scenario `trade/services-nonresident-rate`), and a supply made
/// while the organization is not a VAT payer adds no VAT to the debt of its customer (ст. 180,
/// п. 201.1 ПКУ). Paying a debt from the time the organization was a payer keeps the VAT of that
/// debt, so for a non-payer only the supplies (the movements that grow the debt of a customer) are
/// checked. The opening balances are data from before the books.
pub struct SettlementsNoVatOutsideVat;

/// The key of a finding of [`SettlementsNoVatOutsideVat`]: the party, the contract, the side.
#[derive(serde::Serialize, Clone)]
struct NoVatKey {
    counterparty: String,
    contract: String,
    side: &'static str,
}

/// Details of a [`SettlementsNoVatOutsideVat`] finding.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct NoVatDetails {
    key: NoVatKey,
    vat: Amount,
    outside_first_event: bool,
}

impl Invariant for SettlementsNoVatOutsideVat {
    fn code(&self) -> &str {
        SETTLEMENTS_NO_VAT_OUTSIDE_VAT
    }

    fn label(&self) -> &str {
        "У розрахунках за договором без ПДВ і в постачанні неплатника ПДВ немає"
    }

    fn norm(&self) -> &str {
        "ПКУ ст. 180, п. 201.1 (ПДВ нараховує лише платник), ст. 197 (звільнені операції)"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::Document
    }

    fn meta(&self) -> RuleMeta {
        let (y, m, d) = PKU_REDACTION;
        RuleMeta::of(self)
            .norm(Basis::verified(PKU, "п. 201.1", y, m, d))
            .also(Basis::verified(PKU, "п. 187.1", y, m, d))
            .area("vat")
            .level(Level::L2)
            // A new rule: a warning until the triage.
            .gate(Gate::Integrity)
            .outcome(Outcome::Warn)
            .since("0.21.0")
            .cost(Cost::PerRecorder)
            .registers(&[REGISTER])
    }

    fn check_document(
        &self,
        ctx: &CheckCtx<'_>,
        doc: &RecorderData,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        use crate::tax_profile::TaxProfileReadExt;
        use crate::typed::Kind;
        if doc.doc_type == crate::accounting::docs::OpeningBalance::CODE {
            return Ok(());
        }
        let mut payer: Option<bool> = None;
        // Reading a record's amount in the contract currency takes the currency from its card.
        let currencies = ctx.read.currencies();
        for m in doc
            .movements
            .iter()
            .filter(|m| m.source == "primary" && m.register == REGISTER)
        {
            let r = {
                use crate::typed::RegisterRecord;
                super::SettlementRecord::from_movement_in(m, &currencies)?
            };
            let vat = r.vat_amount;
            if vat.is_zero() {
                continue;
            }
            // A settlements movement of a party without a contract belongs to no contract.
            let (Some(cp), Some(contract), side) = (
                r.counterparty.map(|c| c.id()),
                r.contract.map(|c| c.id()),
                r.side,
            ) else {
                continue;
            };
            // A contract «без ПДВ» (an export contract or a nonresident is not enough: services
            // supplied with the place of supply in Ukraine bear VAT, п. 186.4 ПКУ).
            let outside =
                crate::accounting::vat::payment::contract_without_vat(&ctx.read, &contract, true)?;
            // A supply of a non-payer grows the debt of the customer by a supply (the document
            // books the revenue against the customer). A refund of an advance from the time it was
            // a payer, or a debt taken over, grows the debt too, with the VAT it carries, but is
            // not a supply.
            let non_payer_supply = side == Side::Customer && m.sign > 0 && supplies(doc) && {
                let p = match payer {
                    Some(p) => p,
                    None => {
                        let p = ctx.read.is_vat_payer(&doc.org, doc.date)?;
                        payer = Some(p);
                        p
                    }
                };
                !p
            };
            if !outside && !non_payer_supply {
                continue;
            }
            let key = NoVatKey {
                counterparty: cp.to_string(),
                contract: contract.to_string(),
                side: side.code(),
            };
            let why = if outside {
                "договір укладено без ПДВ: постачання й оплати за ним ПДВ не містять (ст. 197 ПКУ)"
            } else {
                "організація на дату документа не є платником ПДВ: її постачання ПДВ не містить (ст. 180, п. 201.1 ПКУ)"
            };
            let signed = if m.sign < 0 { -vat } else { vat };
            out.push(
                Finding::new(format!(
                    "Документ записав у розрахунки з контрагентом (Контрагент: {}; Договір: {}) ПДВ {}, а ПДВ тут бути не може — {why}",
                    ctx.name(&key.counterparty),
                    ctx.name(&key.contract),
                    money(signed),
                ))
                .document(doc.id)
                .key(serde_json::to_value(&key)?)
                .magnitude(vat.abs().decimal())
                .details(serde_json::to_value(NoVatDetails {
                    key,
                    vat: signed,
                    outside_first_event: outside,
                })?)
                .cause("ПДВ оплати чи постачання визначено не за режимом договору або не за статусом платника ПДВ на дату документа")
                .fix("Перевірте режим ПДВ договору («Ціни») і статус платника ПДВ організації на дату документа; перепроведіть документ"),
            );
        }
        Ok(())
    }
}

/// Whether a document books a supply to a customer: an entry Дт 36 «Розрахунки з покупцями та
/// замовниками» Кт 70 / 71 (the revenue).
fn supplies(doc: &RecorderData) -> bool {
    doc.entries.iter().any(|e| {
        let g = &e.entry;
        crate::accounting::chart::acc::CUSTOMERS.covers(&g.dr)
            && (crate::accounting::chart::acc::SALES_REVENUE.covers(&g.cr)
                || crate::accounting::chart::acc::OTHER_OPERATING_INCOME.covers(&g.cr))
    })
}

pub struct SettlementsVatWithinAmount;

impl Invariant for SettlementsVatWithinAmount {
    fn code(&self) -> &str {
        SETTLEMENTS_VAT_WITHIN_AMOUNT
    }

    fn label(&self) -> &str {
        "ПДВ у розрахунках за договором не більший за борг чи аванс і не лишається без боргу"
    }

    fn norm(&self) -> &str {
        "ПКУ п. 193.1 (ПДВ — частина суми з ПДВ); Закон № 996-XIV ст. 9 (регістри без розбіжностей)"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::State
    }

    fn meta(&self) -> RuleMeta {
        let (y, m, d) = PKU_REDACTION;
        RuleMeta::of(self)
            .norm(Basis::verified(PKU, "п. 193.1", y, m, d))
            .area("settlements")
            .level(Level::L3)
            .gate(Gate::Close)
            .outcome(Outcome::Warn)
            .since("0.11.0")
            .cost(Cost::PerOrgPeriod)
            .registers(&[REGISTER])
    }

    /// Checks at the end of every month, by (counterparty, contract, side), that a zero balance
    /// holds no VAT and that the VAT is never more than the balance. This catches a payment that
    /// takes out the VAT at the rate of the payment instead of the VAT inside the debts it settled.
    fn check_state(
        &self,
        ctx: &CheckCtx<'_>,
        org: &Id,
        area: &Area,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        for end in data_month_ends(ctx, org, area)? {
            for r in ctx.read.balance(
                REGISTER,
                org,
                MomentBound::end_of_day(end),
                &DimFilter::new(),
                &[S.counterparty.name(), S.contract.name(), S.side.name()],
            )? {
                let (amount, vat) = (r.amount(S.amount.name())?, r.amount(S.vat_amount.name())?);
                // Amount = 0 ⇒ VAT = 0 and |VAT| ≤ |amount|: one condition, |VAT| > |amount|
                if vat.abs() <= amount.abs() {
                    continue;
                }
                let (cp, contract, side) = (
                    // saturate: a row of the register without the dimension is a key without it
                    r.dim(S.counterparty.name()).unwrap_or_default().to_string(),
                    // saturate: a row of the register without the dimension is a key without it
                    r.dim(S.contract.name()).unwrap_or_default().to_string(),
                    // saturate: a row of the register without the dimension is a key without it
                    r.dim(S.side.name()).unwrap_or_default().to_string(),
                );
                let name = |v: &str| {
                    if v.is_empty() {
                        "—".into()
                    } else {
                        ctx.name(v)
                    }
                };
                let what = if amount.is_zero() {
                    "боргу немає".to_string()
                } else {
                    format!("сальдо {}", money(amount))
                };
                out.push(
                    Finding::new(format!(
                        "На {} у розрахунках з контрагентом (Контрагент: {}; Договір: {}) {what}, а ПДВ у ньому — {}",
                        kernel::format_date_ua(end),
                        name(&cp),
                        name(&contract),
                        money(vat),
                    ))
                    .org(*org)
                    .at(end)
                    .key(json!({"counterparty": cp, "contract": contract, "side": side, "month": end}))
                    // The VAT beyond the balance (all of it without a balance).
                    .magnitude((vat.abs() - amount.abs()).decimal())
                    .details(json!({
                        "key": {"counterparty": cp, "contract": contract, "side": side},
                        "amount": amount,
                        "vatAmount": vat,
                        "date": end,
                    }))
                    .cause("ПДВ у сумі боргу чи авансу більший за сам борг або лишився після його погашення: документ, що погасив борг, зняв не той ПДВ, що є в боргу")
                    .fix("Перепроведіть документи оплат і заліків за договором; якщо розбіжність лишається, повідомте про помилку програми (Ctrl+Shift+B)"),
                );
            }
        }
        Ok(())
    }
}

// --- engine.advance_accounts_sign ----------------------------------------------------------------

/// The advance accounts of each side at a date: the defaults and the accounts of the policy.
fn advance_accounts(ctx: &CheckCtx<'_>, org: &Id, date: NaiveDate) -> Result<Vec<(Side, String)>> {
    let mut out: BTreeSet<(Side, String)> = BTreeSet::new();
    for &side in Side::ALL {
        for foreign in [false, true] {
            let a = side_accounts(ctx, org, date, side, foreign)?;
            for acc in a.advance_accounts.iter().cloned() {
                out.insert((side, acc));
            }
        }
    }
    Ok(out.into_iter().collect())
}

pub struct AdvanceAccountsSign;

impl Invariant for AdvanceAccountsSign {
    fn code(&self) -> &str {
        ADVANCE_ACCOUNTS_SIGN
    }

    fn label(&self) -> &str {
        "Рахунки авансів за договором не мають сальдо боргу (681 — не дебетове, 371 — не кредитове)"
    }

    fn norm(&self) -> &str {
        "Інструкція № 291 субрах. 681 (аванси одержані — кредит), субрах. 371 (аванси видані — дебет); НП(С)БО 1 розд. IV п. 3 абз. 2"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::State
    }

    fn meta(&self) -> RuleMeta {
        let (y, m, d) = I291_REDACTION;
        RuleMeta::of(self)
            .norm(Basis::verified(I291, "субрах. 371, 681", y, m, d))
            .also(Basis::verified(
                "НП(С)БО 1 «Загальні вимоги до фінансової звітності»",
                "розд. IV п. 3 абз. 2",
                2025,
                12,
                23,
            ))
            .area("settlements")
            .level(Level::L3)
            .gate(Gate::Close)
            .outcome(Outcome::Warn)
            .since(SINCE)
            .cost(Cost::PerOrgPeriod)
            .accounts(&[acc::ADVANCES_ISSUED.code(), acc::ADVANCES_RECEIVED.code()])
    }

    fn check_state(
        &self,
        ctx: &CheckCtx<'_>,
        org: &Id,
        area: &Area,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        for end in data_month_ends(ctx, org, area)? {
            let at = MomentBound::end_of_day(end);
            for (side, account) in advance_accounts(ctx, org, end)? {
                for row in
                    ctx.account_balance(org, &AccountQuery::new(&account).by_subconto(2), at)?
                {
                    // customers: an advance received is a credit balance; suppliers: an advance
                    // issued is a debit balance
                    let net = row.net();
                    let wrong = match side {
                        Side::Customer => net.is_positive(),
                        Side::Supplier => net.is_negative(),
                    };
                    if !wrong {
                        continue;
                    }
                    let [cp, contract] = [row.sub[0].clone(), row.sub[1].clone()];
                    let name =
                        // saturate: a blank value of the key is shown as «—»
                        |v: &Option<String>| v.as_deref().map_or("—".into(), |s| ctx.name(s));
                    let (what, fix) = match side {
                        Side::Customer => (
                            "дебетове сальдо рахунку авансів одержаних",
                            "Перевірте залік авансу (Дт 681 Кт 361) за договором: аванс зараховано понад одержаний. Переплату покупця на кредиті 361 реалізація погашає сама; помилковий залік виправте ручною операцією Дт 361 Кт 681",
                        ),
                        Side::Supplier => (
                            "кредитове сальдо рахунку авансів виданих",
                            "Перевірте залік авансу (Дт 631 Кт 371) за договором: аванс зараховано понад виданий; помилковий залік виправте ручною операцією Дт 371 Кт 631",
                        ),
                    };
                    out.push(
                        Finding::new(format!(
                            "На {} {what} {account} за договором (Контрагент: {}; Договір: {}) — {}",
                            kernel::format_date_ua(end),
                            name(&cp),
                            name(&contract),
                            money(net.abs()),
                        ))
                        .org(*org)
                        .at(end)
                        .key(json!({"account": account, "counterparty": cp, "contract": contract, "month": end}))
                        .magnitude(net.abs().decimal())
                        .details(json!({
                            "account": account,
                            "side": side.code(),
                            "counterparty": cp,
                            "contract": contract,
                            "balance": net,
                            "date": end,
                        }))
                        .cause("Рахунок авансів за договором показує борг, а не аванс: аванс зараховано понад суму, що є на рахунку авансів (Інструкція № 291: 681 — кредитовий, 371 — дебетовий)")
                        .fix(fix)
                        .link(Link::Report {
                            code: "account_card".into(),
                            params: json!({"org": org, "from": NaiveDate::from_ymd_opt(end.year(), end.month(), 1), "to": end,
                                           "account": account, "sub1": cp, "sub2": contract}),
                        }),
                    );
                }
            }
        }
        Ok(())
    }
}

// --- engine.settlements_debt_advance_split -------------------------------------------------------

/// The balance of the register `settlements` by (counterparty, contract, side) as stored:
/// (amount, currency amount); a key without movements or with a zero balance is absent.
type RegisterBalances = BTreeMap<(String, String, String), (Amount, Amount)>;

/// The contracts with settlements: (counterparty, contract, side).
type SettlementKeys = BTreeSet<(String, String, Side)>;

/// Returns the contracts with settlements in the register or on the settlement accounts at `at`,
/// and the register balances at `at` by key. The balance of one key is the sum of its group, the
/// same as `balance_total` returns with the key's filter, but it is read once for all keys.
fn settlement_keys(
    ctx: &CheckCtx<'_>,
    org: &Id,
    date: NaiveDate,
    at: MomentBound,
) -> Result<(SettlementKeys, RegisterBalances)> {
    let mut keys = BTreeSet::new();
    let mut register = RegisterBalances::new();
    for r in ctx.read.balance(
        REGISTER,
        org,
        at,
        &DimFilter::new(),
        &[S.counterparty.name(), S.contract.name(), S.side.name()],
    )? {
        let (cp, c, side) = (
            r.dim(S.counterparty.name()),
            r.dim(S.contract.name()),
            r.dim(S.side.name()),
        );
        if let (Some(cp), Some(c), Some(side)) = (cp, c, side) {
            register.insert(
                (cp.to_string(), c.to_string(), side.to_string()),
                (r.amount(S.amount.name())?, r.amount(S.cur_amount.name())?),
            );
        }
        if let (Some(cp), Some(c), Some(side)) = (cp, c, side.and_then(Side::parse)) {
            keys.insert((cp.to_string(), c.to_string(), side));
        }
    }
    for &side in Side::ALL {
        let accounts = side_accounts(ctx, org, date, side, false)?;
        for acc in accounts
            .debt_accounts
            .iter()
            .chain(&accounts.advance_accounts)
        {
            // By currency: a key has a balance when any of its currencies has one (the amounts of
            // different currencies are not summed into one zero).
            let q = AccountQuery::new(acc).by_subconto(2).by_currency();
            for row in ctx.account_balance(org, &q, at)? {
                if row.net().is_zero() && row.cur().is_none_or(kernel::CurAmount::is_zero) {
                    continue;
                }
                let [cp, c] = party_of(ctx, acc, &row.sub);
                if let (Some(cp), Some(c)) = (cp, c) {
                    keys.insert((cp, c, side));
                }
            }
        }
    }
    Ok((keys, register))
}

pub struct SettlementsDebtAdvanceSplit;

impl Invariant for SettlementsDebtAdvanceSplit {
    fn code(&self) -> &str {
        SETTLEMENTS_DEBT_ADVANCE_SPLIT
    }

    fn label(&self) -> &str {
        "Борг і аванс за договором розподілено в обліку так, як показує регістр розрахунків"
    }

    fn norm(&self) -> &str {
        "Інструкція № 291 рах. 36, 63, субрах. 371, 681; НП(С)БО 1 розд. IV п. 3 абз. 2 (згортання статей активів і зобов'язань неприпустиме)"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::State
    }

    fn meta(&self) -> RuleMeta {
        let (y, m, d) = I291_REDACTION;
        RuleMeta::of(self)
            .norm(Basis::verified(
                I291,
                "рах. 36, 63, субрах. 371, 681",
                y,
                m,
                d,
            ))
            .also(Basis::verified(
                "НП(С)БО 1 «Загальні вимоги до фінансової звітності»",
                "розд. IV п. 3 абз. 2",
                2025,
                12,
                23,
            ))
            .area("settlements")
            .level(Level::L3)
            .gate(Gate::Close)
            .outcome(Outcome::Warn)
            .since(SINCE)
            .cost(Cost::PerOrgPeriod)
            .registers(&[REGISTER])
            .accounts(COUNTERPARTY_SETTLEMENTS)
    }

    fn check_state(
        &self,
        ctx: &CheckCtx<'_>,
        org: &Id,
        area: &Area,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        // Each contract's currency is read once and reused for every month.
        let mut currency_of: HashMap<Id, kernel::Currency> = HashMap::new();
        for end in data_month_ends(ctx, org, area)? {
            let at = MomentBound::end_of_day(end);
            let (keys, register) = settlement_keys(ctx, org, end, at)?;
            for (cp, contract, side) in keys {
                let (Ok(cp_id), Ok(contract_id)) = (Id::parse(&cp), Id::parse(&contract)) else {
                    continue;
                };
                let currency = match currency_of.get(&contract_id) {
                    Some(c) => *c,
                    None => {
                        let c = contract_currency_of(&ctx.read, &contract_id)?;
                        currency_of.insert(contract_id, c);
                        c
                    }
                };
                let foreign = currency.is_foreign();
                // The account named in the finding is that of the party (362 / 632 for a
                // nonresident); both sub-accounts are measured.
                let party = super::accounts::foreign_accounts(&ctx.read, &cp_id)?;
                let accounts = side_accounts(ctx, org, end, side, party)?;
                // The register balance of the key: the filter of `super::filter` (the strings of
                // the ids and the code of the side) over the group read once.
                let (b_uah, b_cur) = register
                    .get(&(
                        cp_id.to_string(),
                        contract_id.to_string(),
                        side.code().to_string(),
                    ))
                    .copied()
                    // saturate: a key without turnovers is zero (no movement)
                    .unwrap_or((Amount::ZERO, Amount::ZERO));
                let p = Position::at_by(
                    &accounts,
                    side,
                    crate::typed::Ref::new(cp_id),
                    crate::typed::Ref::new(contract_id),
                    currency,
                    |q| ctx.account_balance(org, q, at),
                )?;
                // A ledger that differs from the register is the month-end rule of the mirror
                // (`engine.register_matches_ledger_month_end`).
                if p.debt_uah - p.advance_uah != b_uah {
                    continue;
                }
                // The position is in the contract currency, as the register.
                let debt_cur = p.debt_cur.amount();
                let split_ok = if foreign {
                    debt_cur == b_cur.max_of(Amount::ZERO)
                        // An overpayment kept on credit 362 (debit 632).
                        || (debt_cur.is_negative() && debt_cur >= b_cur)
                } else {
                    (p.debt_uah == b_uah.max_of(Amount::ZERO)
                        && p.advance_uah == (-b_uah).max_of(Amount::ZERO))
                        // An overpayment entered with the opening balances on credit 361 (debit
                        // 631) stays there: it is the gross balance as the previous program kept
                        // it. The documents settle it by the turnover of 361 (631), and it is not
                        // moved to 681 (371).
                        || (p.debt_uah.is_negative() && !p.advance_uah.is_negative())
                };
                if split_ok {
                    continue;
                }
                let who = format!("{}, договір «{}»", ctx.name(&cp), ctx.name(&contract));
                let (message, cause, fix) = if p.debt_uah.is_positive()
                    && p.advance_uah.is_positive()
                {
                    // The balance sheet does not net a debt and an advance of one contract (НП(С)БО
                    // 1 розд. IV п. 3: згортання статей активів і зобов'язань неприпустиме), so
                    // this is a warning: the accountant offsets the advance.
                    let (debt_text, advance_text) = match side {
                        Side::Customer => ("борг покупця", "аванс одержаний"),
                        Side::Supplier => ("наш борг постачальнику", "аванс виданий"),
                    };
                    (
                        format!(
                            "{who}: за договором одночасно є {debt_text} {} ({}) і {advance_text} {} ({}) — зарахуйте аванс",
                            money(p.debt_uah),
                            accounts.debt,
                            money(p.advance_uah),
                            accounts.advance
                        ),
                        "Борг і аванс за одним договором не згорнуто: залишки введено на обидва рахунки або ручна операція (вона завжди лишається такою, як її введено) записала борг за наявного авансу. У балансі вони показуються окремо (НП(С)БО 1 розд. IV п. 3 — згортання неприпустиме), доки аванс не зараховано",
                        match side {
                            Side::Customer => {
                                "Зарахуйте аванс ручною операцією Дт 681 Кт 361 за цим договором (або документом реалізації чи оплати)"
                            }
                            Side::Supplier => {
                                "Зарахуйте аванс ручною операцією Дт 631 Кт 371 за цим договором (або документом надходження чи оплати)"
                            }
                        },
                    )
                } else {
                    let expected = if b_uah.is_negative() {
                        format!("аванс {}", money(-b_uah))
                    } else {
                        format!("борг {}", money(b_uah))
                    };
                    (
                        format!(
                            "{who}: на рахунку {} — {}, на рахунку {} — {}, а за регістром розрахунків {expected}",
                            accounts.debt,
                            money(p.debt_uah),
                            accounts.advance,
                            money(p.advance_uah)
                        ),
                        "Борг і аванс за договором не згорнуто: залишки введено одночасно на обидва рахунки або проводки розрахунків зроблено вручну",
                        "Перевірте «Введення залишків» і ручні операції за договором; залік авансу оформіть ручною операцією Дт 681 Кт 361 (Дт 631 Кт 371) або виправте залишки",
                    )
                };
                out.push(
                    Finding::new(message)
                        .org(*org)
                        .at(end)
                        .key(json!({"counterparty": cp, "contract": contract, "side": side.code(), "month": end}))
                        .magnitude(p.debt_uah.min_of(p.advance_uah).abs().decimal())
                        .details(json!({
                            "key": {"counterparty": cp, "contract": contract, "side": side.code()},
                            "register": b_uah,
                            "registerCur": b_cur,
                            "debt": p.debt_uah,
                            "debtCur": p.debt_cur,
                            "advance": p.advance_uah,
                            "date": end,
                        }))
                        .cause(cause)
                        .fix(fix)
                        .link(Link::Report {
                            code: "account_card".into(),
                            params: json!({"org": org, "from": NaiveDate::from_ymd_opt(end.year(), end.month(), 1), "to": end,
                                           "account": accounts.debt, "sub1": cp, "sub2": contract}),
                        }),
                );
            }
        }
        Ok(())
    }
}

// --- engine.settlements_party_account ------------------------------------------------------------

/// `engine.settlements_party_account`: the debt of a contract on the sub-account of its
/// party at the end of the area.
pub struct SettlementsPartyAccount;

impl Invariant for SettlementsPartyAccount {
    fn code(&self) -> &str {
        SETTLEMENTS_PARTY_ACCOUNT
    }

    fn label(&self) -> &str {
        "Борг за договором — на субрахунку свого контрагента: нерезидент на 362 / 632, вітчизняний на 361 / 631 (і за договором у валюті)"
    }

    fn norm(&self) -> &str {
        "Інструкція № 291 рах. 36 (субрах. 361, 362), рах. 63 (субрах. 631, 632)"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::State
    }

    fn meta(&self) -> RuleMeta {
        let (y, m, d) = I291_REDACTION;
        RuleMeta::of(self)
            .norm(Basis::verified(
                I291,
                "рах. 36 (субрах. 361, 362), рах. 63 (субрах. 631, 632)",
                y,
                m,
                d,
            ))
            .area("settlements")
            .level(Level::L3)
            .gate(Gate::Close)
            .outcome(Outcome::Warn)
            .since(SINCE)
            .cost(Cost::PerOrgPeriod)
            .accounts(&[
                acc::DOMESTIC_CUSTOMERS.code(),
                acc::FOREIGN_CUSTOMERS.code(),
                acc::SUPPLIERS.code(),
                acc::FOREIGN_SUPPLIERS.code(),
            ])
    }

    fn check_state(
        &self,
        ctx: &CheckCtx<'_>,
        org: &Id,
        area: &Area,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        // Only the state at the end of the area is checked: a leftover on the other sub-account
        // stays there until it is moved, so one finding is enough.
        let Some(end) = data_month_ends(ctx, org, area)?.last().copied() else {
            return Ok(());
        };
        let at = MomentBound::end_of_day(end);
        let mut party_of: HashMap<String, bool> = HashMap::new();
        // The database's chart of accounts is read only when a currency leftover is found.
        let mut chart = None;
        for &side in Side::ALL {
            let domestic = side_accounts(ctx, org, end, side, false)?;
            let foreign = side_accounts(ctx, org, end, side, true)?;
            // If the policy names one account for both parties, there is nothing to tell apart.
            if domestic.debt == foreign.debt {
                continue;
            }
            for (account, party) in [(&domestic.debt, false), (&foreign.debt, true)] {
                for row in ctx.account_balance(
                    org,
                    &AccountQuery::new(account).by_subconto(2).by_currency(),
                    at,
                )? {
                    let net = row.net();
                    if net.is_zero() {
                        continue;
                    }
                    let [Some(cp), Some(contract)] = [row.sub[0].clone(), row.sub[1].clone()]
                    else {
                        continue;
                    };
                    let Ok(cp_id) = Id::parse(&cp) else {
                        continue;
                    };
                    // The party is the counterparty's, not the contract's.
                    let expected = match party_of.get(&cp) {
                        Some(p) => *p,
                        None => {
                            let p = super::accounts::foreign_accounts(&ctx.read, &cp_id)?;
                            party_of.insert(cp.clone(), p);
                            p
                        }
                    };
                    if expected == party {
                        continue;
                    }
                    let right = if expected {
                        &foreign.debt
                    } else {
                        &domestic.debt
                    };
                    // The transfer: a debit balance moves by Дт <right> Кт <account>, a credit one
                    // by Дт <account> Кт <right>
                    let (dr, cr) = if net.is_positive() {
                        (right.as_str(), account.as_str())
                    } else {
                        (account.as_str(), right.as_str())
                    };
                    let who = if expected {
                        "нерезидент"
                    } else {
                        "вітчизняний контрагент"
                    };
                    // A currency debt moves with its amount in the currency (Інструкція № 291,
                    // вступ до класу 3: у гривнях і одночасно у валюті розрахунків).
                    let cur = row
                        .cur()
                        .filter(|c| c.currency().is_foreign() && !c.is_zero());
                    let amount = match cur {
                        Some(c) => format!(
                            "{} ({} {})",
                            money(net.abs()),
                            kernel::format_amount_ua(c.amount().abs()),
                            c.currency()
                        ),
                        None => money(net.abs()),
                    };
                    // In a database made by an earlier release, 361 / 631 that had entries stay
                    // hryvnia accounts, because the attributes of an account with entries never
                    // change (`engine.chart_matches_program` advises a new database). A currency
                    // debt cannot move there: `check_entry` accepts neither the transfer nor a
                    // repost, so the finding points to a new database instead.
                    let stuck = match cur {
                        Some(_) => {
                            if chart.is_none() {
                                chart = Some(ctx.read.chart()?);
                            }
                            !chart
                                .as_ref()
                                .and_then(|c| c.get(right))
                                .is_some_and(|a| a.currency)
                        }
                        None => false,
                    };
                    let todo = if stuck {
                        format!(
                            "у цій базі {right} не веде валютного обліку — валютні розрахунки з ним ведіть у новій базі"
                        )
                    } else {
                        format!("перенесіть Дт {dr} Кт {cr} {amount}")
                    };
                    let fix = if stuck {
                        format!(
                            "Базу створено до 11.12.2026: рахунок {right} у ній має проводки, а ознак рахунку з проводками програма не змінює (перевірка «Ознаки рахунку відповідають плану рахунків програми» радить нову базу). Ручну операцію Дт {dr} Кт {cr} {amount} з валютною сумою, як і перепроведення документів договору, програма не прийме: рахунок {right} у цій базі не веде валютний облік. Створіть нову базу і введіть залишок боргу на {right} з валютною сумою"
                        )
                    } else {
                        format!(
                            "Перенесіть сальдо ручною операцією Дт {dr} Кт {cr} {amount} з контрагентом і договором на обох рахунках (датою останнього дня місяця); підказку про нетипову кореспонденцію між субрахунками одного рахунку можна не враховувати (розд. I Інструкції № 291: таку кореспонденцію встановлює підприємство). Якщо період відкритий, можна натомість перепровести документи договору — вони підуть на {right}"
                        )
                    };
                    out.push(
                        Finding::new(format!(
                            "На {} {} «{}», договір «{}»: сальдо {amount} на {account}, а розрахунки з ним ведуться на {right} — {todo}",
                            kernel::format_date_ua(end),
                            who,
                            ctx.name(&cp),
                            ctx.name(&contract),
                        ))
                        .org(*org)
                        .at(end)
                        .key(json!({"account": account, "counterparty": cp, "contract": contract, "side": side.code()}))
                        .magnitude(net.abs().decimal())
                        .details(json!({
                            "account": account,
                            "expected": right,
                            "side": side.code(),
                            "counterparty": cp,
                            "contract": contract,
                            "balance": net,
                            "date": end,
                        }))
                        .cause("Інструкція № 291 ділить субрахунки розрахунків за контрагентом, а не за валютою договору: 361 / 631 — з вітчизняними покупцями й постачальниками, 362 / 632 — з іноземними; розрахунки у валюті ведуться на них у гривнях і одночасно у валюті. Раніше програма обирала субрахунок і за валютою договору: документи нерезидента за договором у гривні, проведені до 14.11.2026, лишили борг на 361 / 631, а документи вітчизняного контрагента за договором у валюті, проведені до 11.12.2026, — на 362 / 632; нові документи йдуть на субрахунок контрагента. Програма проведених документів сама не змінює")
                        .fix(fix)
                        .link(Link::Report {
                            code: "account_card".into(),
                            params: json!({"org": org, "from": NaiveDate::from_ymd_opt(end.year(), end.month(), 1), "to": end,
                                           "account": account, "sub1": cp, "sub2": contract}),
                        }),
                    );
                }
            }
        }
        Ok(())
    }
}

// --- engine.opening_settlements_currency_amount -------------------------------------------------

/// `engine.opening_settlements_currency_amount`: a movement of `settlements` written by an
/// opening document under a contract in a currency, with an amount in hryvnias, has an amount in
/// the currency (see the module documentation).
pub struct OpeningSettlementsCurrencyAmount;

impl Invariant for OpeningSettlementsCurrencyAmount {
    fn code(&self) -> &str {
        OPENING_SETTLEMENTS_CURRENCY_AMOUNT
    }

    fn label(&self) -> &str {
        "Вступний залишок розрахунків за договором у валюті має суму у валюті"
    }

    fn norm(&self) -> &str {
        "Закон № 996-XIV ст. 9 ч. 3 (операції в іноземній валюті — також у валюті розрахунків); НП(С)БО 21 п. 7 а), 8 (монетарні статті — за курсом на дату балансу, курсові різниці)"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::Document
    }

    fn meta(&self) -> RuleMeta {
        let (y, m, d) = LAW_996_REDACTION;
        let (y21, m21, d21) = NP21_REDACTION;
        RuleMeta::of(self)
            .norm(Basis::verified(LAW_996, "ст. 9 ч. 3", y, m, d))
            .also(Basis::verified(NP21, "п. 7 а), 8", y21, m21, d21))
            .area("settlements")
            .level(Level::L2)
            // The validation of «Введення залишків» and of the wizard refuses such a row; a
            // document that writes one anyway is a defect of the program.
            .gate(Gate::Commit)
            .outcome(Outcome::Bug)
            .since("0.13.2")
            .cost(Cost::PerRecorder)
            .registers(&[REGISTER])
            .accounts(COUNTERPARTY_SETTLEMENTS)
            .legal_paths(&["opening_balance"])
            .violation_test("engine/crates/engine/tests/it/integrity_core_rules.rs::an_opening_of_currency_settlements_without_the_currency_amount_is_a_defect")
    }

    fn check_document(
        &self,
        ctx: &CheckCtx<'_>,
        doc: &RecorderData,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        if !crate::accounting::invariants::opening_document(ctx, &doc.doc_type) {
            return Ok(());
        }
        // The register definition names the dimension whose object sets which currency the currency
        // amount is in (the contract, `register::def`).
        let Ok(def) = ctx.read.app().register_def(REGISTER) else {
            return Ok(());
        };
        let Some(by) = def.resources.iter().find_map(|r| r.currency_of.as_deref()) else {
            return Ok(());
        };
        let mut foreign: HashMap<Id, Option<String>> = HashMap::new();
        for m in doc.movements.iter().filter(|m| m.register == REGISTER) {
            let amount = m.row.amount(S.amount.name())?;
            let cur = m.row.amount(S.cur_amount.name())?;
            // The two signatures of the defect: no amount in the currency, or the hryvnias taken as
            // it (checked against the NBU rate below).
            if amount.is_zero() || !(cur.is_zero() || cur.abs() == amount.abs()) {
                continue;
            }
            let value = |name: &str| {
                m.row
                    .dims
                    .iter()
                    .find(|(n, _)| n == name)
                    .and_then(|(_, v)| v.as_deref())
            };
            let what = format!("вимір «{by}» регістра");
            let Some(contract) = crate::stored_id(value(by), &what)? else {
                continue;
            };
            let code = match foreign.get(&contract) {
                Some(c) => c.clone(),
                None => {
                    let c = crate::accounting::fx::foreign_currency(&ctx.read, &contract)?;
                    foreign.insert(contract, c.clone());
                    c
                }
            };
            let Some(code) = code else {
                continue;
            };
            // The same number in hryvnias and in the currency means a rate of 1,00: the hryvnias
            // were taken as the amount in the currency, unless the rate of the date is 1.
            let hryvnias = !cur.is_zero();
            if hryvnias
                && crate::accounting::fx::rate_on(&ctx.read, &code, doc.date)?
                    .is_none_or(|r| r.rate == kernel::Rate::from_int(1))
            {
                continue;
            }
            let what = if hryvnias {
                format!("сума у {code} {} дорівнює гривневій", money(cur.abs()))
            } else {
                format!("без суми у {code}")
            };
            // The key and the names of the movement: its dimensions as the register names them.
            let key: serde_json::Map<String, serde_json::Value> = m
                .row
                .dims
                .iter()
                .map(|(n, v)| (n.clone(), serde_json::Value::from(v.clone())))
                .collect();
            let names: Vec<String> = def
                .dims
                .iter()
                .filter_map(|d| {
                    value(&d.name).map(|v| {
                        let shown = if d.ref_type.is_some() {
                            ctx.name(v)
                        } else {
                            v.to_string()
                        };
                        format!("{}: {shown}", d.label)
                    })
                })
                .collect();
            let mut details = serde_json::Map::new();
            details.insert("key".into(), serde_json::Value::Object(key.clone()));
            details.insert("currency".into(), code.clone().into());
            details.insert("amount".into(), json!(amount));
            details.insert("curAmount".into(), json!(cur));
            out.push(
                Finding::new(format!(
                    "Вступний залишок розрахунків ({}) — {}, {what}: переоцінка й залік оплат за договором у валюті рахуються від суми у валюті",
                    names.join("; "),
                    money(amount.abs()),
                ))
                .document(doc.id)
                .key(serde_json::Value::Object(key))
                .magnitude(amount.abs().decimal())
                .details(serde_json::Value::Object(details))
                .cause("До 19.11.2026 «Введення залишків» брало суму у валюті рівною гривневій, коли її не вказано, або нульовою на рахунку без валюти, а майстер «Нова організація» записував одну суму у валюті і в борг, і в аванс")
                .fix("Скасуйте проведення документа введення залишків, вкажіть суму у валюті договору в кожному рядку розрахунків за ним і проведіть документ знову; якщо період закрито — спершу відкрийте його"),
            );
        }
        Ok(())
    }
}
