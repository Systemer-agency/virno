//! «Перевірка обліку» for a ФОП: the review of how much of the income limit is used
//! (`fop.income_limit_use`, the light set and the panel) and the source of the deadlines of the tax
//! calendar (`fop.calendar`, the panel). The module applies to a ФОП and to a payer of the single
//! tax (its manifest), so neither is counted for any other organization.

pub mod calendar;
pub mod income_limit;
pub mod signals;

use engine::ModuleBuilder;

pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.review(income_limit::IncomeLimitUse)
        .deadlines(calendar::FopCalendar);
    signals::register(m);
}
