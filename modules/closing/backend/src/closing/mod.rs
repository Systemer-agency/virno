//! Closing steps of the module: the profit tax and the deferred tax, the reserve for doubtful
//! debts, the year-end adjustments and the overhead without the production module. The general
//! steps (`period_checks` 6, `close_income_expense` 70, `close_profit_tax` 85, `close_79` 90,
//! `final_checks` 99) and the orchestrator belong to the closing of the core
//! (`engine::closing::steps`), the revaluation of currency (`fx_revaluation` 10) to the service
//! «Валюта» (`engine::fx`); the steps of other modules (depreciation, costing check, VAT control,
//! payroll check) are registered by those modules. All run in `order`.
//!
//! | order | code | scope |
//! |---|---|---|
//! | 40 | `closing.overhead_allocation` (skipped when the production module distributes 91) | every month |
//! | 41 | `closing.services_cost` — Дт 903 Кт 23 by the object of costs with revenue (skipped with the production module) | every month |
//! | 46 | `closing.doubtful_debts_reserve` — Дт 944 Кт 38 / Дт 38 Кт 719 | year end (quarter by policy) |
//! | 80 | `closing.profit_tax` — from the result *before* 98 is closed | quarter end (year by policy) |
//! | 81 | `closing.deferred_tax` — 17 / 54 against 981, full framework only | year end |
//! | 92 | `closing.liabilities_reclassification` — Дт 50x Кт 611 by the repayment schedules | quarter end |
//! | 95 | `closing.close_443_to_441` — Дт 441 (442) Кт 443, Дт 441 Кт 442 | year end |
//! | 96 | `closing.cash_flow_and_equity_checks` — items of forms № 3 and № 4 | year end |
//!
//! Every step declares the accounts it posts to (`posts_to`), which the order rules check.

mod cash_flow_and_equity_checks;
mod close_443_to_441;
mod deferred_tax;
pub(crate) mod doubtful_debts_reserve;
pub mod inputs;
mod liabilities_reclassification;
pub(crate) mod links;
mod overhead_allocation;
mod profit_tax;
mod services_cost;

pub mod print {
    pub mod closing_certificate;
}

use engine::ModuleBuilder;

pub use deferred_tax::{DeferredTax, DeferredTaxComputation, compute_deferred_tax};
pub use doubtful_debts_reserve::{
    DoubtfulDebtsReserve, EXPENSE_ITEM as DOUBTFUL_EXPENSE_ITEM,
    INCOME_ITEM as DOUBTFUL_INCOME_ITEM,
};
// The revaluation of monetary items is a step of the core (`engine::fx`); its names
// stay reachable here for the policy check and the statements.
pub use crate::domain::profit_tax::percent;
pub use cash_flow_and_equity_checks::CashFlowAndEquityChecks;
pub use close_443_to_441::Close443;
pub use engine::fx::{
    FxActivity, FxRevaluation, NON_OPERATING_DEFAULT, NON_OPERATING_POLICY_KEY, fx_activity,
    non_operating_prefixes,
};
pub use liabilities_reclassification::{CURRENT_PORTION_RECLASSIFIED, LiabilitiesReclassification};
pub use overhead_allocation::{OverheadAllocation, overhead_distributed_elsewhere};
pub use profit_tax::{
    AssetTaxDifferences, LargePayerLoss, ProfitTax, ProfitTaxComputation, ReserveTaxDifferences,
    SingleTaxPurchases, asset_tax_differences, compute_profit_tax, reserve_remark,
    reserve_tax_differences, reserve_warnings, single_tax_purchases,
};
pub use services_cost::{PARTIAL_REVENUE, ServicesCost};

/// The markers of the steps of the module (`engine::closing_step_kind!`):
/// a rule or a step names a step by its marker, not by text.
pub mod steps {
    pub use super::cash_flow_and_equity_checks::CashFlowAndEquityChecksStep;
    pub use super::close_443_to_441::Close443Step;
    pub use super::deferred_tax::DeferredTaxStep;
    pub use super::doubtful_debts_reserve::DoubtfulDebtsReserveStep;
    pub use super::liabilities_reclassification::LiabilitiesReclassificationStep;
    pub use super::overhead_allocation::OverheadAllocationStep;
    pub use super::profit_tax::ProfitTaxStep;
    pub use super::services_cost::ServicesCostStep;
}

/// Registers the steps of the closing module.
pub fn register(m: &mut ModuleBuilder<'_>) {
    m.closing_step(OverheadAllocation)
        .closing_step(ServicesCost)
        .closing_step(DoubtfulDebtsReserve)
        .closing_step(ProfitTax)
        .closing_step(DeferredTax)
        .closing_step(LiabilitiesReclassification)
        .closing_step(Close443)
        .closing_step(CashFlowAndEquityChecks);
    m.rule(CURRENT_PORTION_RECLASSIFIED);
    inputs::register(m);
    // The print form of the closing document of the core (`month_closing`): a reference to the
    // core, so `m.print_form` and not the handle of a type of the module.
    m.print_form(print::closing_certificate::ClosingCertificate);
}
