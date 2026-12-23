//! The category of an enterprise and its set of financial statements for a year. They are data of a
//! year from one provider, not the undated fields of the card that the wizard «freezes». The
//! category is that of ст. 2 ч. 2 Закону № 996-XIV («за показниками річної фінансової звітності за
//! рік, що передує звітному»), with the rule of two years in a row, and the set of statements
//! follows from it (ст. 11: мікро — 1-мс / 2-мс, мале — 1-м / 2-м, середнє і велике — повна).
//!
//! The provider is mod-statements (the port [`CategoryOfYear`]). It takes, in this order: the
//! manual choice of the card (`enterpriseCategory`) while the wizard still writes it (transitional:
//! the databases that have it keep their category), else the category recorded for the year
//! (`statements.category.set`), else the one computed from the figures of the previous year (the
//! port [`super::PriorYear`]) by the norms `statements.category_*` when every indicator is known,
//! each with its source. A category that the program does not know is `None`, never «мікро» by zero
//! indicators.
//!
//! The readers get a [`YearCategory`] only from [`of_year`]: the vacation reserve of the payroll
//! (471, НП(С)БО 25 розд. I п. 7), the deferred tax (НП(С)БО 17, the full statements), the
//! depreciation of a micro enterprise, the calendar and the statements. The witness has no public
//! constructor, so a reader that «looks at the card itself» does not get the type it needs.

use kernel::{Id, Year};

use crate::core_catalogs::{EnterpriseCategory, ReportingFramework};
use crate::error::Result;
use crate::posting::PostingReads;

/// Where the category of a year comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CategorySource {
    /// Recorded for the year (`statements.category.set`: the computation confirmed, or the
    /// accountant's override of the year).
    Recorded,
    /// Computed from the indicators of the previous year by the norms of the year.
    Computed,
    /// The manual category on the organization card (undated; transitional).
    Card,
}

/// What the provider answers for a year.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CategoryAnswer {
    /// `None` if the category is not known.
    pub category: Option<EnterpriseCategory>,
    pub source: Option<CategorySource>,
    /// The set of statements for the year (`None` if not known).
    pub framework: Option<ReportingFramework>,
}

/// The port for the category of a year (`Optional`; mod-statements provides it).
#[engine_macros::scoped]
pub trait CategoryOfYear: Send + Sync {
    /// The category and set of statements of `org` for `year`.
    fn of_year(&self, ctx: &dyn PostingReads, org: &Id, year: Year) -> Result<CategoryAnswer>;
}

mod witness {
    use super::{CategoryAnswer, CategorySource, EnterpriseCategory, ReportingFramework};

    /// The category of a year as the port gave it. Made only by [`super::of_year`].
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct YearCategory(CategoryAnswer);

    impl YearCategory {
        pub(super) fn of_port(a: CategoryAnswer) -> YearCategory {
            YearCategory(a)
        }

        /// A category for the tests of the readers.
        #[cfg(any(test, feature = "test-stubs"))]
        pub fn for_test(a: CategoryAnswer) -> YearCategory {
            YearCategory(a)
        }

        pub fn category(&self) -> Option<EnterpriseCategory> {
            self.0.category
        }

        pub fn source(&self) -> Option<CategorySource> {
            self.0.source
        }

        pub fn framework(&self) -> Option<ReportingFramework> {
            self.0.framework
        }

        /// Whether it is a micro enterprise in the year (by its category, or by the micro
        /// statements that a non-entrepreneurial society compiles): НП(С)БО 25 розд. I п. 7 lets it
        /// not create the provisions and the reserve of doubtful debts.
        pub fn micro(&self) -> bool {
            self.0.category == Some(EnterpriseCategory::Micro)
                || self.0.framework == Some(ReportingFramework::Micro)
        }
    }
}

pub use witness::YearCategory;

/// Whether `org` compiles only the annual balance in `year`: it is a FOP (no financial statements),
/// or a micro enterprise and a non-entrepreneurial society (the statements of a micro enterprise,
/// Порядок № 419 п. 2 абз. 16: the annual statements only). Every other enterprise also has the
/// balance dates of the interim statements (the first quarter, the half-year, nine months: Закон
/// № 996-XIV ст. 13 ч. 1; НП(С)БО 1 розд. II п. 1), and the reserve for doubtful debts (НП(С)БО 10
/// п. 7) and the net realizable value of inventories (НП(С)БО 9 п. 24, 25) are determined on each
/// of them. So «on the annual balance date only» is a legal value of those options for this
/// organization alone. An unknown category is not taken for «мікро».
pub fn annual_balance_only(ctx: &dyn PostingReads, org: &Id, year: Year) -> Result<bool> {
    if ctx.org_profile(org)?.is_some_and(|p| p.is_fop()) {
        return Ok(true);
    }
    Ok(of_year(ctx, org, year)?.micro())
}

/// The category of `org` for `year`; in an application without the provider, nothing is known.
pub fn of_year(ctx: &dyn PostingReads, org: &Id, year: Year) -> Result<YearCategory> {
    let answer = match ctx.port::<dyn CategoryOfYear>() {
        Some(port) => port.of_year(ctx, org, year)?,
        None => CategoryAnswer {
            category: None,
            source: None,
            framework: None,
        },
    };
    Ok(YearCategory::of_port(answer))
}
