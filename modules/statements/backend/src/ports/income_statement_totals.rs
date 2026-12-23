//! The provider of [`IncomeStatementTotals`]: lines 2280, 2285 and 2290 of the income statement
//! (form 2-м) of a period, without the closing entries against 79. These give the financial result
//! before tax that the profit tax starts from (пп. 134.1.1 ПКУ) and the income of the year that
//! decides its regime (п. 137.5 ПКУ).

use chrono::NaiveDate;
use engine::ports::{IncomeStatementTotals, IncomeTotals};
use engine::prelude::*;
use engine::report::Drill;

use crate::model::forms::is;
use crate::queries::totals::compute_income_statement;

/// The income statement of the statements.
struct IncomeStatement;

impl IncomeStatementTotals for IncomeStatement {
    fn totals(
        &self,
        ctx: &dyn PostingReads,
        org: &Id,
        from: NaiveDate,
        to: NaiveDate,
    ) -> Result<IncomeTotals> {
        let is = compute_income_statement(ctx, org, from, to)?;
        Ok(IncomeTotals {
            income: is.line(&is::TOTAL_INCOME),
            expenses: is.line(&is::TOTAL_EXPENSES),
            result_before_tax: is.line(&is::RESULT_BEFORE_TAX),
        })
    }

    fn report(&self, org: &Id, from: NaiveDate, to: NaiveDate) -> Drill {
        crate::reports::income_statement::drill(org, from, to)
    }
}

pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.contribute::<dyn IncomeStatementTotals>(IncomeStatement);
}
