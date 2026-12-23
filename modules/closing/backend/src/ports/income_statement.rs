//! The income statement of the financial statements as the profit tax reads it: the core port
//! [`IncomeStatementTotals`] (provided by mod-statements). The object of the profit tax starts from
//! the financial result before tax (пп. 134.1.1 ПКУ), and the regime of the tax from the income of
//! the previous year (п. 137.5 ПКУ).

use chrono::NaiveDate;
use engine::ports::{IncomeStatementTotals, IncomeTotals};
use engine::prelude::*;
use engine::report::Drill;

/// The provider of the service (a point of one); the manifest of the module
/// `requires` it, so `build` refuses an application without one (D09).
fn provider(ctx: &dyn PostingReads) -> Result<&dyn IncomeStatementTotals> {
    ctx.service::<dyn IncomeStatementTotals>()
}

/// Lines 2280, 2285 and 2290 of the income statement of `org` for `from..=to`.
pub fn totals(
    ctx: &dyn PostingReads,
    org: &Id,
    from: NaiveDate,
    to: NaiveDate,
) -> Result<IncomeTotals> {
    provider(ctx)?.totals(ctx, org, from, to)
}

/// The report of the income statement of `org` for `from..=to`.
pub fn report(ctx: &dyn PostingReads, org: &Id, from: NaiveDate, to: NaiveDate) -> Result<Drill> {
    Ok(provider(ctx)?.report(org, from, to))
}

/// A provider of the port for the unit tests of the crate, as a test application builds only with
/// one (the real provider is mod-statements, which a module does not depend on).
#[cfg(test)]
pub(crate) mod stub {

    use super::*;

    /// A module that provides zero totals.
    pub struct Statements;

    struct Zero;

    impl IncomeStatementTotals for Zero {
        fn totals(
            &self,
            _: &dyn engine::posting::PostingReads,
            _: &Id,
            _: NaiveDate,
            _: NaiveDate,
        ) -> Result<IncomeTotals> {
            Ok(IncomeTotals {
                income: Amount::ZERO,
                expenses: Amount::ZERO,
                result_before_tax: Amount::ZERO,
            })
        }

        fn report(&self, org: &Id, from: NaiveDate, to: NaiveDate) -> Drill {
            Drill::report(
                "test_income",
                engine::report::std_params(org, from, to, Value::Object(Default::default())),
            )
        }
    }

    impl Module for Statements {
        fn manifest(&self) -> engine::Manifest {
            engine::Manifest::new("test_statements", "test_statements")
                .applies_to_all("тестова реєстрація")
                .version("0.1.0")
        }
        fn register(&self, m: &mut engine::ModuleBuilder<'_>) {
            m.contribute::<dyn IncomeStatementTotals>(Zero);
        }
    }
}
