//! Catalogs of the module.

pub mod prod_bom;

use engine::ModuleBuilder;

/// Registers the catalog types with their invariants.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.catalog(prod_bom::BomCatalog)
        .place(crate::model::SECTION, 10)
        .typed::<prod_bom::Bom>()
        .invariants();
}
