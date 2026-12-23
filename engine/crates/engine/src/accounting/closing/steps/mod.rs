//! The general closing steps of the core: every organization closes its months with them, whatever
//! modules the application has. The modules register their own steps (depreciation, cost
//! calculation, VAT control, profit tax, …), and the same orchestrator runs them in `order`.
//!
//! | order | code | scope |
//! |---|---|---|
//! | 6 | `period_checks`: preconditions (drafts, negative balances; after `cash.control` 5) | every month |
//! | 8 | `class8_writeoff`: 80–84 → 23 / 91–94 (classes 8 and 9) | every month |
//! | 10 | `fx_revaluation`: a step of the core service «Валюта» (`crate::accounting::fx`) | every month |
//! | 70 | `close_income_expense`: classes 7 and 9 except 91 and 98 → 79 | every month |
//! | 85 | `close_profit_tax`: 98 → 79 (after the profit tax, 80, and the deferred tax, 81) | every month |
//! | 90 | `close_79`: 79 → 441 / 442 | year end, or monthly by policy |
//! | 99 | `final_checks`: classes 7/9 and 79 closed, the balance sheet balances | every month |
//!
//! Orders follow the closing sequence; every step declares the accounts it posts to (`posts_to`),
//! which the order rules check ([`super::order_violations`]).

mod checks;
mod class8;
mod close79;
mod income_expense;

use crate::app::CoreBuilder;

pub use checks::{FinalChecks, PeriodChecks};
pub use class8::{CLASS8_ACCOUNTS, Class8Writeoff};
pub use close79::{Close79, NET_PROFIT_MOVEMENT};
pub use income_expense::{
    CloseIncomeExpense, CloseProfitTax, months_with_deductions_closed_to_revenue,
};

/// Step codes.
pub mod code {
    pub const PERIOD_CHECKS: &str = "period_checks";
    pub const CLASS8_WRITEOFF: &str = "class8_writeoff";
    pub const CLOSE_INCOME_EXPENSE: &str = "close_income_expense";
    pub const CLOSE_PROFIT_TAX: &str = "close_profit_tax";
    pub const CLOSE_79: &str = "close_79";
    pub const FINAL_CHECKS: &str = "final_checks";
}

/// The codes of the general steps of the core (the revaluation of currency, `fx_revaluation`,
/// belongs to the service «Валюта»).
pub const GENERAL: [&str; 6] = [
    code::PERIOD_CHECKS,
    code::CLASS8_WRITEOFF,
    code::CLOSE_INCOME_EXPENSE,
    code::CLOSE_PROFIT_TAX,
    code::CLOSE_79,
    code::FINAL_CHECKS,
];

/// Registers the general steps.
pub(crate) fn register(app: &mut CoreBuilder<'_>) {
    app.closing_step(PeriodChecks)
        .closing_step(Class8Writeoff)
        .closing_step(CloseIncomeExpense)
        .closing_step(CloseProfitTax)
        .closing_step(Close79)
        .closing_step(FinalChecks);
}
