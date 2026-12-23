//! Choice predicate `@kvedOfStatus` of the FOP module: the kinds of activity
//! (КВЕД) of the tax status in force on the date. Income from another kind of activity is
//! legal but taxed at 15 % (п. 293.4 ПКУ), so the condition is soft.

use std::collections::HashSet;

use engine::prelude::*;
use kernel::OnDate;

use crate::model::status::Timeline;
use engine::core_catalogs::KVED;

/// `@kvedOfStatus ← date`.
pub const KVED_OF_STATUS: ChoicePredicate = ChoicePredicate {
    code: "kvedOfStatus",
    target: KVED,
    label: "КВЕД податкового статусу",
    eval: kveds_of_status,
    holds: kved_of_status,
};

/// The КВЕДи listed in the status of `org` on `date` (none when no status is in force).
pub fn kveds_on(ctx: &dyn engine::BoundedReads, org: &Id, date: Date) -> Result<HashSet<Id>> {
    Ok(Timeline::load(ctx, org)?
        .on(date)
        .map(OnDate::into_value)
        .map(|s| s.kveds.iter().map(|(k, _)| k.id()).collect())
        // saturate: an organisation without the timeline of its status has none
        .unwrap_or_default())
}

/// The date in the argument (the form's date as the client sends it), or `on` if it is blank or not
/// yet a date.
fn status_date(arg: &Value, on: Option<Date>) -> Option<Date> {
    // saturate: a choice with no date (or a malformed one) is judged on the given date
    arg.as_str().and_then(|s| kernel::parse_date(s).ok()).or(on)
}

/// [`KVED_OF_STATUS`] for one КВЕД: looks in the organization's status on the date (its timeline is
/// read by the organization's key, a bounded read).
fn kved_of_status(ctx: &dyn engine::InteractiveReads, q: &engine::ChoiceHolds<'_>) -> Result<bool> {
    let engine::ChoiceHolds { org, arg, on, id } = *q;
    match status_date(arg, on) {
        Some(d) => Ok(kveds_on(ctx, org, d)?.contains(id)),
        None => Ok(false),
    }
}

fn kveds_of_status(
    ctx: &ReadCtx<'_>,
    org: &Id,
    arg: &Value,
    on: Option<Date>,
) -> Result<HashSet<Id>> {
    match status_date(arg, on) {
        Some(d) => kveds_on(ctx, org, d),
        None => Ok(HashSet::new()),
    }
}

/// Registers the predicate.
pub fn register(m: &mut ModuleBuilder<'_>) {
    m.contribute::<engine::app::ChoicePredicates>(KVED_OF_STATUS);
}
