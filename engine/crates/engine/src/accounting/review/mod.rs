//! The core's adapters of «Перевірка обліку» that read the closing: the stored diagnostics of the
//! closed months (`engine.closing`), a dry run of the closing of an open month
//! (`engine.closing_preview`, the heavy review) and the checks of the closing of a year
//! (`engine.year_checks`). The platform's adapters (the rules of the books, the reconciliation, the
//! repost, the warnings of the documents) are in [`crate::platform::review::sources`]. [`register`]
//! registers all of them as the core, in the order of the checks, which is their order on the
//! screen.

pub(crate) mod closing;
pub(crate) mod closing_preview;
#[cfg(test)]
mod tests;
pub(crate) mod year_checks;

use crate::app::CoreBuilder;
use crate::platform::review::sources;

/// The checks of the core, the setting of the panel (the horizon of its deadlines) and the signal
/// of the core «Непроведені документи».
pub(crate) fn register(app: &mut CoreBuilder<'_>) {
    app.review(sources::Rules)
        .review(closing::Closing)
        .review(year_checks::YearChecks)
        .review(sources::Reconciliation)
        .review(sources::DocumentWarnings)
        .review(sources::RulesRecalculated)
        .review(closing_preview::ClosingPreview)
        .review(sources::Repost)
        .settings(crate::platform::review::SETTING_DEFS);
    let registry = app
        .app()
        .slot_mut::<crate::platform::review::ReviewRegistry>();
    // The panel shows no deadline for a period that the books of this database do not cover.
    registry.start_of_books = Some(start_of_books);
    // Adds «Непроведені документи» to the panel of every section with journals: the core counts
    // them by the menu and names no module.
    registry
        .signals
        .push(crate::platform::review::signal::unposted_entry());
    // The rule reads every closed month and the inputs of its closing over the whole history
    // (measured in the light review of a month: ≈ 640 ms of CPU out of ≈ 3 300), so the heavy
    // review evaluates it, and the light one shows what the commits and the closings recorded.
    registry
        .heavy_rules
        .push(crate::accounting::closing::CLOSED_MONTH_IS_CURRENT);
}

/// Returns the first day of the books of `org` in this database (`accounting_start`).
fn start_of_books(
    read: &crate::ctx::ReadCtx<'_>,
    org: &kernel::Id,
) -> crate::error::Result<Option<chrono::NaiveDate>> {
    crate::accounting::closing::accounting_start(read, org)
}
