//! The provider of [`engine::year_frame::CategoryOfYear`]: the category of the enterprise and its
//! set of statements for a year. This is the only place the readers (the vacation reserve, the
//! deferred tax, the depreciation and the statements) take them from, instead of the undated fields
//! of the card.
//!
//! The category, in this order:
//! 1. the manual category of the card (`enterpriseCategory`), transitional while the wizard writes
//!    it (the card's own field is undated, and the source says so);
//! 2. the record of the year in the register `org_category` (`statements.category.set`);
//! 3. the category computed for the year ([`crate::queries::category::compute_for_year`]: the
//!    figures of the previous year from the provider of `PriorYear`, the norms
//!    `statements.category_*` and the rule of two years in a row), only when all three indicators
//!    are known and the average euro rate of the previous year is set: an unknown indicator is not
//!    a zero that makes everyone «мікро».
//!
//! The set of statements is the card's `reportingFramework` (the accountant's choice, not simpler
//! than the category allows, per the control X12), or else the simplest set of the category.

use engine::core_catalogs::{EnterpriseCategory, OrgKind, OrganizationData, ReportingFramework};
use engine::kinds::Organization;
use engine::prelude::*;
use engine::typed::Kind;
use engine::year_frame::{CategoryAnswer, CategoryOfYear, CategorySource};

use crate::domain::category::Category;
use crate::model::edition::Framework;
use crate::queries::category::{Entered, IndicatorSource, compute_for_year};
use crate::queries::store;

struct StatementsCategory;

impl CategoryOfYear for StatementsCategory {
    fn of_year(
        &self,
        ctx: &dyn PostingReads,
        org: &Id,
        year: kernel::Year,
    ) -> Result<CategoryAnswer> {
        category_of_year(ctx, org, year)
    }
}

pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.contribute::<dyn CategoryOfYear>(StatementsCategory);
}

fn engine_category(c: Category) -> EnterpriseCategory {
    match c {
        Category::Micro => EnterpriseCategory::Micro,
        Category::Small => EnterpriseCategory::Small,
        Category::Medium => EnterpriseCategory::Medium,
        Category::Large => EnterpriseCategory::Large,
    }
}

fn engine_framework(f: Framework) -> ReportingFramework {
    match f {
        Framework::Micro => ReportingFramework::Micro,
        Framework::Small => ReportingFramework::Small,
        Framework::Full => ReportingFramework::Full,
    }
}

/// The category and the set of statements of `org` for `year` (see the module docs).
pub fn category_of_year(
    ctx: &dyn PostingReads,
    org: &Id,
    year: kernel::Year,
) -> Result<CategoryAnswer> {
    let item = ctx.catalog_item_of(Organization::CODE, org)?;
    let none = CategoryAnswer {
        category: None,
        source: None,
        framework: None,
    };
    // A ФОП compiles no financial statements (Закон № 996-XIV ст. 2).
    if OrgKind::of(&item)? == OrgKind::Fop {
        return Ok(none);
    }
    let card = item.data_draft::<OrganizationData>().strict()?;
    let category = if let Some(c) = card.enterprise_category {
        Some((Category::of(c), CategorySource::Card))
    } else if let Some(r) = store::category_record(ctx, org, year.get())? {
        Some((r.category, CategorySource::Recorded))
    } else {
        computed(ctx, org, year)?.map(|c| (c, CategorySource::Computed))
    };
    let framework = card
        .reporting_framework
        .or_else(|| category.map(|(c, _)| engine_framework(c.simplest_framework())));
    Ok(CategoryAnswer {
        category: category.map(|(c, _)| engine_category(c)),
        source: category.map(|(_, s)| s),
        framework,
    })
}

/// Only the set of statements of `org` for `year`: the same as [`category_of_year`]`.framework`,
/// but without computing the category (which is computed over the books of the previous year) when
/// the card sets the set itself.
pub(crate) fn framework_of_year(
    ctx: &dyn PostingReads,
    org: &Id,
    year: kernel::Year,
) -> Result<Option<ReportingFramework>> {
    let item = ctx.catalog_item_of(Organization::CODE, org)?;
    if OrgKind::of(&item)? != OrgKind::Fop {
        let card = item.data_draft::<OrganizationData>().strict()?;
        if card.reporting_framework.is_some() {
            return Ok(card.reporting_framework);
        }
    }
    Ok(category_of_year(ctx, org, year)?.framework)
}

/// The category computed for `year` when every indicator of the previous year is known and the euro
/// rate is set; otherwise `None` (not known).
fn computed(ctx: &dyn PostingReads, org: &Id, year: kernel::Year) -> Result<Option<Category>> {
    let Some(prev) = year.prev() else {
        return Ok(None);
    };
    // Takes the average euro rate of the previous year. The NBU publishes it after the year ends,
    // so a year that has none yet (when its December is closed or re-closed) is a separate state:
    // the category is not computed. It is not a «не задано» gap of the norm (it is read as a
    // version, not as a rejection that the watch of a run would note).
    if crate::model::norms::EUR_AVG_RATE
        .version(ctx, &prev.get().to_string(), prev.last_day())?
        .is_none()
    {
        return Ok(None);
    }
    let c = compute_for_year(ctx, org, year.get(), Entered::default())?;
    let known = [c.assets_source, c.revenue_source, c.employees_source]
        .iter()
        .all(|s| *s != IndicatorSource::Missing);
    Ok(known.then_some(c.category))
}
