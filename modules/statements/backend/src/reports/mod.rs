//! Reports of the statements with drill-down from every line to the accounts that form it and
//! further to the GL reports of the engine:
//!
//! * `statements.balance_sheet` — form 1 / 1-м / 1-мс (by the reporting framework or the `form` parameter);
//! * `statements.income_statement` — form 2 / 2-м / 2-мс;
//! * `statements.cash_flow_statement` — form 3 (direct) or 3-н (indirect), by the policy or `form`;
//! * `statements.equity_statement` — form 4;
//! * `statements.statement_notes` — the sections of form 5;
//! * `statements.enterprise_survey` — the statistical form № 1-підприємництво (річна) of Держстат.
//!
//! Every report has the `view` parameter: `exact` (hryvnias with kopecks, with drill-down, the
//! default) or `presented` (thousands of hryvnias in the step of the form, as filed).

pub mod balance_sheet;
pub mod cash_flow_statement;
pub mod common;
pub(crate) mod drill;
pub mod enterprise_survey;
pub mod equity_statement;
pub mod income_statement;
pub mod statement_notes;

use engine::ModuleBuilder;
use engine::app::{ItemRef, Menu};

/// Registers the reports in their order, each with its print form.
pub fn register(m: &mut ModuleBuilder<'_>) {
    balance_sheet::register(m);
    income_statement::register(m);
    cash_flow_statement::register(m);
    equity_statement::register(m);
    statement_notes::register(m);
    m.report(enterprise_survey::EnterpriseSurvey);
    for p in enterprise_survey::placements() {
        m.menu(Menu::place(ItemRef::report(enterprise_survey::CODE), p));
    }
}
