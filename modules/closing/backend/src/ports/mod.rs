//! The core ports that the module provides and consumes («Порти»):
//!
//! * provides [`engine::ports::ProfitTaxReturn`]: lines 01, 02 of the profit tax return, which the
//!   financial statements compare with form 2 ([`profit_tax_return`]);
//! * requires [`engine::ports::IncomeStatementTotals`]: the income and the result before tax of the
//!   income statement, from which the profit tax starts ([`statements.income_statement`]; provided
//!   by mod-statements; the manifest declares the port required).

pub mod income_statement;
pub mod profit_tax_return;

use engine::ModuleBuilder;

pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    profit_tax_return::register(m);
}
