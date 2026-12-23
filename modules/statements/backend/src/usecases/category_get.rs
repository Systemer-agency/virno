//! `statements.category.get {org, year, assets?, revenue?, employees?}`: the enterprise category
//! for `year`, determined by the previous year's indicators (Закон № 996-XIV, ст. 2 ч. 2): assets
//! (1300), net revenue (2000), average number of employees, with thresholds in euros at the average
//! annual NBU rate; «2 з 3» is computed as the median. Nothing is saved: `statements.category.set`
//! records the result.

use crate::domain::category::{Category, Eur, EurRate, Hryvnias};
use crate::model::edition::Framework;
use crate::queries::category::CategoryComputation;
use crate::queries::store::CategoryRecord;
use engine::access::ProcAction;
use engine::prelude::*;
use engine::usecase::Access;
use serde::Serialize;

use crate::queries::category::{Entered, compute_for_year};
use crate::queries::store;

engine::input! {
    #[derive(Debug)]
    pub struct CategoryInput {
        org: ["required", "uuid"],
        year: ["required", "integer"],
        assets: ["amount"],
        revenue: ["amount"],
        employees: [{"min_number": 0}, "integer"],
    }
}

/// An enterprise's category for a year: the computation and the register record.
#[derive(Debug, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "StatementsCategory")]
pub struct CategoryOutput {
    pub computation: CategoryComputation,
    pub category: Category,
    /// The simplest set of statements the category allows.
    pub framework: Framework,
    /// The year's record in the `org_category` register.
    pub recorded: Option<CategoryRecord>,
    pub assets_eur: Eur,
    pub revenue_eur: Eur,
    /// The previous year's average annual NBU euro rate.
    pub rate: EurRate,
}

pub struct CategoryGet;

impl Query for CategoryGet {
    const NAME: &'static str = "statements.category.get";
    /// A method of the screen «Фінансова звітність: комплект і затвердження». It writes nothing, so
    /// it needs `VIEW` on the processor.
    const ACCESS: Access = Access::processor("statements.packageScreen", ProcAction::View);
    const DESCRIPTION: &'static str =
        "Категорія підприємства на рік за показниками попереднього року (ст. 2 Закону № 996-XIV)";
    /// Unknown organization; indicators not provided.
    const ERRORS: &'static [engine::usecase::ErrorCode] = &[
        engine::usecase::ErrorCode::NotFound,
        engine::usecase::ErrorCode::Business,
    ];
    const LABELS: &'static [(&'static str, &'static str)] = &[
        ("year", "Рік"),
        ("assets", "Балансова вартість активів"),
        ("revenue", "Чистий дохід"),
        ("employees", "Середня кількість працівників"),
    ];
    type Speed = engine::usecase::SlowOnLargeData;
    type Input = CategoryInput;
    type Output = CategoryOutput;

    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(&self, input: CategoryInput, ctx: &engine::ReadCtx<'_>) -> Result<CategoryOutput> {
        super::require_legal_org(ctx, &input.org)?;
        let year = super::check_year(input.year)?;
        let c = compute_for_year(
            ctx,
            &input.org,
            year,
            Entered {
                assets: input.assets.map(|a| Hryvnias::new(a.decimal())),
                revenue: input.revenue.map(|a| Hryvnias::new(a.decimal())),
                employees: input.employees,
            },
        )?;
        let recorded = store::category_record(ctx, &input.org, year)?;
        Ok(CategoryOutput {
            category: c.category,
            framework: c.category.simplest_framework(),
            recorded,
            assets_eur: c.assets_eur,
            revenue_eur: c.revenue_eur,
            rate: c.indicators.rate,
            computation: c,
        })
    }
}
