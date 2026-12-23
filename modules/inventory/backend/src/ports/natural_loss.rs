//! `engine::ports::NaturalLossNorms` by the catalog «Норма природного убутку» of the module
//! ([`crate::model::catalogs::natural_loss_norm`]): the write-off of a shop (`mod-retail`) reads
//! the norms of its count through the port without depending on this crate.

use engine::ports::{LossBase, LossNorm, NaturalLossNorms};
use engine::prelude::*;

use crate::model::catalogs::natural_loss_norm;

/// The provider of the port of the norms of natural loss.
pub struct InventoryLossNorms;

impl NaturalLossNorms for InventoryLossNorms {
    fn load(&self, ctx: &dyn PostingReads, id: &Id) -> Result<LossNorm> {
        natural_loss_norm::load(ctx, id)
    }

    fn in_effect(
        &self,
        ctx: &dyn engine::BoundedReads,
        date: Date,
        base: LossBase,
        warehouse: Option<Id>,
    ) -> Result<Vec<LossNorm>> {
        natural_loss_norm::in_effect(ctx, date, base, warehouse)
    }

    /// Reads the field of the item card (`crate::extensions::item`), the same one the warehouse
    /// offset reads.
    fn regrading_group(&self, ctx: &dyn engine::BoundedReads, item: &Id) -> Result<Option<String>> {
        match ctx.catalog_item_opt(item)? {
            Some(c) => crate::extensions::item::group_of(&c),
            None => Ok(None),
        }
    }
}
