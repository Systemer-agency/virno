//! `production.plannedCost.calculate {org, item, date}` proposes the planned materials cost of a
//! product from its specification and the stock cost of the materials on the date. It is read-only:
//! the accountant puts the rows into «Встановлення планової собівартості» and adds the other
//! articles.

use crate::documents::PlannedCostSetting;
use engine::access::DocAction;
use engine::kinds::{Item, Organization};
use engine::prelude::*;
use engine::typed::{Kind, Ref};
use engine::usecase::Access;

use super::PLANNED_FROM_BOM;
use crate::documents::planned_cost_setting::from_bom::{FromBom, planned_from_bom};

engine::input! {
    #[derive(Debug)]
    pub struct PlannedCostFromBomInput {
        org: ["required", "uuid"],
        item: ["required", "uuid"],
        date: ["required", "date"],
    }
}

pub struct PlannedCostCalculate;

impl Query for PlannedCostCalculate {
    const NAME: &'static str = PLANNED_FROM_BOM;
    /// The calculation of the form «Встановлення планової собівартості»: `READ` of the type.
    const ACCESS: Access = Access::doc::<PlannedCostSetting>(DocAction::Read);
    const DESCRIPTION: &'static str = "Запропонувати планову собівартість матеріалів продукту за специфікацією і собівартістю матеріалів на дату";
    const LABELS: &'static [(&'static str, &'static str)] = &[("item", "Продукт")];
    type Speed = engine::usecase::SlowOnLargeData;
    type Input = PlannedCostFromBomInput;
    type Output = FromBom;

    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(
        &self,
        input: PlannedCostFromBomInput,
        ctx: &engine::ReadCtx<'_>,
    ) -> Result<FromBom> {
        ctx.catalog_item_of(Organization::CODE, &input.org)?;
        ctx.catalog_item_of(Item::CODE, &input.item)?;
        planned_from_bom(ctx, &input.org, Ref::new(*input.item), *input.date)
    }
}
