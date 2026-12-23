//! The core ports that the financial statements provide and consume:
//!
//! * provides [`engine::closing::BalanceSheetTotals`]: the balance sheet that the step
//!   `final_checks` compares (assets = equity and liabilities, [`balance_sheet_totals`]);
//! * provides [`engine::ports::IncomeStatementTotals`]: the income and the result before tax that
//!   the profit tax starts from ([`income_statement_totals`]);
//! * provides [`engine::closing::FiledStatements`]: the years whose annual statements are filed,
//!   which are conditionally closed ([`filed_statements`]);
//! * provides [`engine::year_frame::CategoryOfYear`]: the category of the enterprise and the set of
//!   its statements for a year ([`category_of_year`]);
//! * provides [`engine::year_frame::PriorYear`]: the figures of the previous year with their
//!   source, which is the ledger, the comparatives or manual entry ([`prior_year`]);
//! * provides [`engine::ports::CashFlowMethod`]: the form 3 or 3-н of the cash flow statement that
//!   the profit tax return lists ([`cash_flow_method`], contributed in `lib.rs`);
//! * consumes [`engine::ports::ProfitTaxReturn`] (optional; provider: mod-closing): the lines of
//!   the return that the control X11 of the package compares ([`crate::queries::package`]).

pub mod balance_sheet_totals;
pub mod cash_flow_method;
pub mod category_of_year;
pub mod filed_statements;
pub mod income_statement_totals;
pub mod prior_year;

use engine::prelude::*;

pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    balance_sheet_totals::register(m);
    category_of_year::register(m);
    filed_statements::register(m);
    income_statement_totals::register(m);
    prior_year::register(m);
}
