//! The ports the module provides: the costing protocol of the core's stock service
//! (`engine::stock::CostingProvider`), so that production, retail and other modules can preview the
//! cost of their issues without depending on this crate; and the norms of natural loss from its
//! catalog (`engine::ports::NaturalLossNorms`), which the shop write-off reads.

mod costing;
mod natural_loss;

use engine::prelude::*;

pub use costing::InventoryCosting;
pub use natural_loss::InventoryLossNorms;

/// Provides the module's ports.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.contribute::<dyn engine::stock::CostingProvider>(InventoryCosting);
    m.contribute::<dyn engine::ports::NaturalLossNorms>(InventoryLossNorms);
}
