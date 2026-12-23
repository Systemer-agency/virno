//! The provider of `engine::ports::ProductMaterials`: the purchase cost of the materials in a
//! quantity of a product, taken as the material articles of its planned cost (the same base as for
//! the conditional supply of a lost product, `documents::conditional::materials_base`).

use engine::kinds::Item;
use engine::ports::ProductMaterials;
use engine::prelude::*;
use engine::typed::Ref;

use crate::model::plan::planned;

/// [`ProductMaterials`] over the planned cost of the module.
pub struct PlannedMaterials;

impl ProductMaterials for PlannedMaterials {
    fn materials_cost(
        &self,
        ctx: &dyn PostingReads,
        org: &Id,
        item: Ref<Item>,
        qty: Qty,
        on: Date,
    ) -> Result<Amount> {
        let Some(plan) = planned(ctx, org, item, on)? else {
            return Ok(Amount::ZERO);
        };
        crate::documents::conditional::materials_base(ctx, &plan.amounts(qty))
    }

    /// The documents whose material issue marks the compensating liabilities of an exempt product
    /// (`documents::common::issue_requests`).
    fn issues_materials(&self, doc_type: &str) -> bool {
        doc_type == crate::documents::material_issue::MATERIAL_ISSUE
            || doc_type == crate::documents::production_output::PRODUCTION_OUTPUT
    }
}
