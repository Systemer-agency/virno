//! The module's catalogs: `retail.store` «Магазин (торгова точка)». The norms of natural loss are a
//! catalog of «Склад», because the write-off reads them through the port
//! `engine::ports::NaturalLossNorms` and refers to them by the capability `Cap::NaturalLossNorms`.

pub mod retail_store;

pub use retail_store::{
    PRICE_ACCOUNTING, PriceAccounting, RETAIL_STORE, RetailStore, RetailStoreCatalog,
    RetailStoreData, Store,
};

use engine::ModuleBuilder;

/// Registers the catalogs.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.catalog(RetailStoreCatalog)
        .place(crate::model::MODULE, 10)
        .typed::<RetailStore>()
        .invariants();
}
