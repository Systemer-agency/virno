//! `closing.cash_flow_and_equity_checks` (96): checks of the year before the annual statements,
//! without entries.
//!
//! * Cash flow (form № 3, НП(С)БО 1):
//!   - `cash_flow_item_missing`: entries on cash accounts (subconto «Стаття руху грошових коштів»)
//!     without an item. The statements infer the item from the corresponding account, so the
//!     warning asks to check the inferred line rather than blocking the year;
//!   - `cash_flow_internal_misused`: an item of kind `internal` (movements between cash accounts)
//!     used against a non-cash account, so the flow disappears from form № 3.
//!
//!   Exchange differences of the step `fx_revaluation` are classified automatically (line 3410) and
//!   are not checked; a transfer between two cash accounts is internal by nature.
//! * Equity (form № 4): `equity_movement_unclassified`: entries on the equity accounts 40–46
//!   without the subconto «Стаття руху капіталу»; form № 4 puts them into line 4290 «Інші зміни в
//!   капіталі».
//!
//! Opening balances (entries against 00) are not movements of the year and are not checked.

use engine::acc;
use std::collections::{BTreeMap, BTreeSet};

use crate::rules::notices::ClosingNotice;
use engine::core_catalogs::{CashFlowItemData, CashFlowKind};
use engine::notice::Notice;
use engine::prelude::*;

use crate::domain::format::money;
use engine::platform::closing::StepKind;

/// Subconto kind of the cash flow items.
const CASH_FLOW_ITEM: &str = "cash_flow_item";
/// Subconto kind of the equity movements.
const EQUITY_MOVEMENT: &str = "equity_movement";
/// Source of the FX revaluation entries (classified to line 3410 automatically).
const FX_SOURCE: &str = "fx_revaluation";
/// Equity accounts checked for the equity movement (Наказ 291, клас 4 без 47–49).
const EQUITY_ROOTS: &[&str] = &[
    acc::REGISTERED_CAPITAL.code(),
    acc::REVALUATION_CAPITAL.code(),
    acc::ADDITIONAL_CAPITAL.code(),
    acc::RESERVE_CAPITAL.code(),
    acc::RETAINED_EARNINGS.code(),
    acc::WITHDRAWN_CAPITAL.code(),
    acc::UNPAID_CAPITAL.code(),
];
/// How many accounts a diagnostic lists.
const MAX_LISTED: usize = 10;

pub struct CashFlowAndEquityChecks;

engine::closing_step_kind!(
    /// The step `closing.cash_flow_and_equity_checks` (96).
    pub CashFlowAndEquityChecksStep = "closing.cash_flow_and_equity_checks"
);

/// Opening balances (against 00) are not movements of the year.
fn is_opening(e: &StoredGlEntry) -> bool {
    e.entry.dr == OPENING || e.entry.cr == OPENING
}

/// Auxiliary account of opening balances.
const OPENING: &str = acc::OPENING_BALANCES.code();

#[derive(Default)]
struct Tally {
    count: usize,
    amount: Amount,
}

impl ClosingStep for CashFlowAndEquityChecks {
    fn version(&self) -> u32 {
        1
    }
    fn code(&self) -> &str {
        CashFlowAndEquityChecksStep::CODE
    }

    fn label(&self) -> &str {
        "Контроль статей руху грошових коштів і капіталу"
    }

    fn order(&self) -> u32 {
        96
    }

    fn scope(&self) -> StepScope {
        StepScope::YearEnd
    }

    fn run(&self, cx: &mut StepCtx<'_, '_>, org: &Id, period: Period) -> Result<StepOutcome> {
        let read = cx.read();
        let chart = read.chart()?;
        let from = period.year_start().first_day();
        let to = period.last_day();
        let mut out = StepOutcome::default();

        // Cash accounts are the leaf accounts with the cash flow item subconto.
        let cash: BTreeMap<String, usize> = chart
            .all()
            .filter(|a| chart.is_leaf(&a.code))
            .filter_map(|a| {
                a.subconto_index(CASH_FLOW_ITEM)
                    .map(|i| (a.code.clone(), i))
            })
            .collect();
        let mut internal: BTreeSet<String> = BTreeSet::new();
        for i in read.catalog_items(CASH_FLOW_ITEM, None)? {
            if i.data_draft::<CashFlowItemData>().strict()?.kind == Some(CashFlowKind::Internal) {
                internal.insert(i.id.to_string());
            }
        }
        let mut missing: BTreeMap<String, Tally> = BTreeMap::new();
        let mut misused: BTreeMap<String, Tally> = BTreeMap::new();
        let mut seen: BTreeSet<i64> = BTreeSet::new();
        for account in cash.keys() {
            for e in read.gl_entries(&EntryQuery {
                org: Some(*org),
                from: Some(from),
                to: Some(to),
                account: Some(account.clone()),
                ..Default::default()
            })? {
                if e.source == FX_SOURCE || !seen.insert(e.id) || is_opening(&e) {
                    continue;
                }
                let dr_cash = cash.get(e.entry.dr.as_str());
                let cr_cash = cash.get(e.entry.cr.as_str());
                if dr_cash.is_some() && cr_cash.is_some() {
                    continue; // a transfer between cash accounts
                }
                let (cash_account, item) = match (dr_cash, cr_cash) {
                    (Some(i), _) => (&e.entry.dr, e.entry.dr_sub[*i].clone()),
                    (_, Some(i)) => (&e.entry.cr, e.entry.cr_sub[*i].clone()),
                    _ => continue,
                };
                let target = match item {
                    None => &mut missing,
                    Some(ref id) if internal.contains(id) => &mut misused,
                    Some(_) => continue,
                };
                let t = target.entry(cash_account.to_string()).or_default();
                t.count += 1;
                t.amount += e.entry.amount;
            }
        }
        let list = |m: &BTreeMap<String, Tally>| -> String {
            m.iter()
                .take(MAX_LISTED)
                .map(|(a, t)| {
                    format!(
                        "{a} — {} ({})",
                        money(t.amount),
                        kernel::words::counted(t.count, ["проводка", "проводки", "проводок"])
                    )
                })
                .collect::<Vec<_>>()
                .join("; ")
        };
        if !missing.is_empty() {
            out.diagnostics.push(
                Diagnostic::from(Notice::new(ClosingNotice::CashFlowItemMissing,
                    format!(
                        "Рух грошових коштів за {} рік без статті руху коштів: {}",
                        period.year(),
                        list(&missing)
                    )))
                .cause("Звіт про рух грошових коштів (форма № 3) складається за статтями; без статті рядок визначається за кореспондуючим рахунком автоматично")
                .link(super::links::account_card(
                    org,
                    from,
                    to,
                    // saturate: the text names the first missing key; an empty name if there is
                    // none
                    missing.keys().next().map(String::as_str).unwrap_or_default(),
                )),
            );
        }
        if !misused.is_empty() {
            out.diagnostics.push(
                Diagnostic::from(Notice::new(ClosingNotice::CashFlowInternalMisused,
                    format!(
                        "Стаття «внутрішнє переміщення» використана в розрахунках з негрошовими рахунками: {}",
                        list(&misused)
                    )))
                .cause("Внутрішнє переміщення між власними рахунками не потрапляє у форму № 3; оплата постачальнику чи надходження від покупця з такою статтею зникне зі звіту"),
            );
        }

        // Equity movements.
        let mut unclassified: BTreeMap<String, Tally> = BTreeMap::new();
        let mut seen: BTreeSet<i64> = BTreeSet::new();
        for root in EQUITY_ROOTS {
            if chart.get(root).is_none() {
                continue;
            }
            for e in read.gl_entries(&EntryQuery {
                org: Some(*org),
                from: Some(from),
                to: Some(to),
                account: Some(root.to_string()),
                ..Default::default()
            })? {
                if !seen.insert(e.id) || is_opening(&e) {
                    continue;
                }
                for (account, sub) in [
                    (&e.entry.dr, &e.entry.dr_sub),
                    (&e.entry.cr, &e.entry.cr_sub),
                ] {
                    if !EQUITY_ROOTS.iter().any(|r| account.starts_with(r)) {
                        continue;
                    }
                    let Some(index) = chart
                        .get(account)
                        .and_then(|a| a.subconto_index(EQUITY_MOVEMENT))
                    else {
                        continue;
                    };
                    if sub[index].is_none() {
                        let t = unclassified.entry(account.to_string()).or_default();
                        t.count += 1;
                        t.amount += e.entry.amount;
                    }
                }
            }
        }
        if !unclassified.is_empty() {
            out.diagnostics.push(
                Diagnostic::from(Notice::new(ClosingNotice::EquityMovementUnclassified,
                    format!(
                        "Зміни власного капіталу за {} рік без статті руху капіталу: {}",
                        period.year(),
                        list(&unclassified)
                    )))
                .cause("Звіт про власний капітал (форма № 4) розподіляє зміни за статтями; некласифіковані зміни потрапляють у рядок 4290 «Інші зміни в капіталі»"),
            );
        }
        if out.diagnostics.is_empty() {
            out.diagnostics.push(Diagnostic::from(Notice::new(
                ClosingNotice::YearClassificationOk,
                format!(
                    "Рух грошових коштів і зміни капіталу за {} рік класифіковано за статтями",
                    period.year()
                ),
            )));
        }
        out.skipped = true;
        Ok(out)
    }
}
