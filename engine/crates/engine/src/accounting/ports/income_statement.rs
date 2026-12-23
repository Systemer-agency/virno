//! The port for the income statement: the totals of a period's financial result, for a module whose
//! rule starts from the accounting result.
//!
//! The object of the profit tax is the financial result before tax of the financial statements
//! adjusted by the tax differences (пп. 134.1.1 ПКУ), and the income of the year decides the regime
//! of the tax (пп. 134.1.1, п. 137.5 ПКУ: 40 млн грн «визначений за правилами бухгалтерського
//! обліку»). The income statement (the mapping of the chart of accounts to its lines and the
//! editions of the forms, НП(С)БО 1, НП(С)БО 25) belongs to `mod-statements`, which provides the
//! port (`app.provide::<dyn IncomeStatementTotals>(…)`); `mod-closing` calls
//! `ctx.service::<dyn IncomeStatementTotals>()` (an extension point with exactly one provider) and
//! declares it required (`Manifest::requires`) without depending on that crate.

use chrono::NaiveDate;
use kernel::{Amount, Id};

use crate::error::Result;
use crate::platform::report::Drill;
use crate::posting::PostingReads;

/// The totals of the income statement (form № 2 / 2-м) for a period, without the closing
/// entries against 79.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IncomeTotals {
    /// Line 2280 «Разом доходи».
    pub income: Amount,
    /// Line 2285 «Разом витрати».
    pub expenses: Amount,
    /// Line 2290 «Фінансовий результат до оподаткування».
    pub result_before_tax: Amount,
}

/// The income statement of an organization.
#[engine_macros::scoped]
pub trait IncomeStatementTotals: Send + Sync {
    /// The totals of `org` for `from..=to`.
    fn totals(
        &self,
        ctx: &dyn PostingReads,
        org: &Id,
        from: NaiveDate,
        to: NaiveDate,
    ) -> Result<IncomeTotals>;

    /// The report that shows the income statement of `org` for `from..=to` (the drill-down for the
    /// lines of a return taken from it).
    fn report(&self, org: &Id, from: NaiveDate, to: NaiveDate) -> Drill;
}
