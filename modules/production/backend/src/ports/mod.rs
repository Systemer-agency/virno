//! The ports the module provides: the distribution of the overhead of 91 by the module's closing
//! steps (`engine::ports::OverheadDistributor`), through which the closing module's fallback step
//! `closing.overhead_allocation` stands aside without naming this module; the materials in products
//! for Д4 of the VAT module (`engine::ports::ProductMaterials`); and the work in progress from its
//! counts (`engine::ports::WipCount`).

mod materials;
mod overhead;
mod wip;

use engine::prelude::*;

pub use materials::PlannedMaterials;
pub use overhead::ProductionOverhead;
pub use wip::ProductionWipCounts;

/// Provides the module's ports.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.contribute::<dyn engine::ports::OverheadDistributor>(ProductionOverhead);
    m.contribute::<dyn engine::ports::ProductMaterials>(PlannedMaterials);
    m.contribute::<dyn engine::ports::WipCount>(ProductionWipCounts);
}
