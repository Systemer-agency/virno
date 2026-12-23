//! The module's rules:
//!
//! * after a month is closed (state rules; the step `production.final_check` (39) calls them
//!   through `check_rules`, one check per rule):
//!   * [`wip`], `production.wip_matches_ledger`: the debit balance of 23 per division and product
//!     equals the work in progress that the levels valued (`prod_calc.wip`);
//!     `production.wip_not_credit`: 23 has no credit balance per division and product;
//!   * [`overhead`], `production.overhead_fully_allocated`: 91 has no balance after the allocation;
//! * for every document (document rules, checked before the commit):
//!   * [`output`], `production.output_matches_ledger`: a document's «Випуск продукції»
//!     (`production.output`) equals its entries Dt 20 / 25 / 26 Кт 23 (quantity and planned
//!     amount);
//!   * [`issues`], `production.issues_match_ledger`: a document's «Витрати матеріалів у
//!     виробництво» (`production.issues`) equals the quantity of its Кт entries of the stock
//!     accounts.

pub mod issues;
pub mod months;
pub mod notices;
pub mod output;
pub mod overhead;
pub mod wip;

use engine::ModuleBuilder;
use serde::Serialize;
use serde_json::Value;

/// The JSON of the key or the details of a finding (a plain structure: its `Serialize` does not
/// fail).
fn json_of(value: &impl Serialize) -> Value {
    // saturate: a structure of ids, dates and texts always serializes
    serde_json::to_value(value).unwrap_or(Value::Null)
}

/// Registers the rules of the module.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.notices::<notices::ProductionNotice>();
    m.rule(wip::WipMatchesLedger);
    m.rule(wip::WipNotCredit);
    m.rule(overhead::OverheadFullyAllocated);
    m.rule(output::OutputMatchesLedger);
    m.rule(issues::IssuesMatchLedger);
}
