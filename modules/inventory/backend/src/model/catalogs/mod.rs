//! Catalogs of the module: `inventory.natural_loss_norm` «Норма природного убутку» (the
//! catalog moved here from `mod-retail`).

pub mod natural_loss_norm;

pub use natural_loss_norm::{
    NATURAL_LOSS_NORM, NaturalLossNorm, NaturalLossNormCatalog, NaturalLossNormData,
};

use engine::ModuleBuilder;

/// Registers the catalogs.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.catalog(NaturalLossNormCatalog)
        .place(crate::model::SECTION, 60)
        .typed::<NaturalLossNorm>()
        .invariants();
}
