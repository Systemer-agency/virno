pub mod catalogs {
    pub mod accrual_kind;
    pub mod gph_contract;
    pub mod item_diia;
}
pub mod income_feature;
pub mod norms;
pub mod rates;

use engine::ModuleBuilder;

/// Registers the catalogs of the area.
pub fn register(m: &mut ModuleBuilder<'_>) {
    catalogs::accrual_kind::register(m);
    catalogs::gph_contract::register(m);
}
