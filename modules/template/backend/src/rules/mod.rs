//! The module's rules over the books, declared with the core's templates, one file per rule: the
//! code, the declaration and its metadata (norm, gate, outcome, cases). The mirror rules of
//! `template.balance` (Т1) are derived from its declaration (`registers/`); the rules below give
//! one example of every other template:
//!
//! | Rule | Template | What |
//! |---|---|---|
//! | [`place_within_capacity`] | Т4 `Bounded` | the values at a place ≤ its capacity |
//! | [`amount_at_act_price`] | Т5 `RateTimesBase` | movement amount = quantity × the price in the act |
//! | [`custody_returned_by_term`] | Т6 `CoverageByDeadline` | values accepted for a term are returned by the end of it |
//! | [`place_open_for_receipts`] | Т7 `Lifecycle` | a closed place accepts no values |
//! | [`statement_matches_ledger`] | Т9 `FormLine` | the statement of the values = the balance of 023 |
//! | [`operation_reposts_identically`] | Т10 `DocRecompute` | reposting an act writes the same rows |
//! | [`act_responsible_on_date`] | Т11 `NormPresent` | the place of an act has a materially responsible person on the act date |
//! | [`balance_equals_act_total`] | Т12 `DocTotalsMirror` | the movements of an act = its total |

pub mod act_responsible_on_date;
pub mod amount_at_act_price;
pub mod balance_equals_act_total;
pub mod custody_returned_by_term;
pub mod notices;
pub mod operation_reposts_identically;
pub mod place_open_for_receipts;
pub mod place_within_capacity;
pub mod statement_matches_ledger;

use engine::prelude::*;

use crate::documents::template_operation::TEMPLATE_OPERATION;

/// The program version that introduced the rules (`RuleMeta::since`).
pub(crate) const SINCE: &str = "0.8.0";

/// The posted operations of an organization dated up to `to` (inclusive), in their order.
pub(crate) fn posted_operations(
    ctx: &ReadCtx<'_>,
    org: &Id,
    to: Option<Date>,
) -> Result<Vec<Document>> {
    ctx.all_documents(&DocFilter {
        org: Some(*org),
        types: Some(vec![TEMPLATE_OPERATION.to_string()]),
        to,
        status: Some(DocStatus::Posted),
        ascending: true,
        ..Default::default()
    })
}

/// Registers the rules in the order of the table above (`m.rule`: the rule belongs to the module,
/// and its code carries the module prefix, D03).
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.notices::<notices::TemplateNotice>();
    m.rule(place_within_capacity::RULE);
    m.rule(amount_at_act_price::RULE);
    m.rule(custody_returned_by_term::RULE);
    m.rule(place_open_for_receipts::RULE);
    m.rule(statement_matches_ledger::RULE);
    m.rule(operation_reposts_identically::RULE);
    m.rule(act_responsible_on_date::RULE);
    m.rule(balance_equals_act_total::RULE);
}
