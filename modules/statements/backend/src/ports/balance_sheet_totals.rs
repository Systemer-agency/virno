//! The provider of [`BalanceSheetTotals`]: lines 1300 and 1900 of the balance sheet (form 1-м) on
//! the last day of a month, for the step `final_checks` of the core's closing.

use chrono::NaiveDate;
use engine::closing::{BalanceSheetTotals, BalanceTotals};
use engine::prelude::*;

use crate::queries::totals::balance_sheet_totals;

/// The balance sheet of the statements.
struct BalanceSheet;

impl BalanceSheetTotals for BalanceSheet {
    fn totals(&self, ctx: &dyn PostingReads, org: &Id, date: NaiveDate) -> Result<BalanceTotals> {
        let (assets, liabilities) = balance_sheet_totals(ctx, org, date)?;
        Ok(BalanceTotals {
            assets,
            liabilities,
            report: crate::reports::balance_sheet::link(org, date),
        })
    }
}

pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.contribute::<dyn BalanceSheetTotals>(BalanceSheet);
}
