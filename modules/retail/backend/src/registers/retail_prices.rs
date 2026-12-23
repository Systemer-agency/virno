//! Periodic information register `retail.prices` «Роздрібні ціни»: the retail price set for an item
//! of a store by dimensions `[warehouse, item, document]`, value `{price, seq}`; described for the
//! report builder (`InfoRegisterDef`).

use engine::info_meta::InfoRegisterDef;
use engine::kinds::{Item, Warehouse};
use engine::prelude::*;
use engine::typed::{AnyDocRef, InfoRecordValue, Ref, RegisterRecord};

/// Code of the periodic register of retail prices.
pub const RETAIL_PRICES: &str = RetailPriceRecord::CODE;

/// «Роздрібні ціни»: the sale price of an item in a shop from the date of the document that set it.
/// `doc` keeps documents of the same date apart, so the slice is by the shop and the item.
#[derive(RegisterRecord, Debug, Clone, PartialEq)]
#[register(
    code = "retail.prices",
    label = "Роздрібні ціни",
    info,
    overlap = exclusive, class = closing_input,
    org_scoped,
    slice_key(&[RetailPriceRecord::F.warehouse.name(), RetailPriceRecord::F.item.name()])
)]
pub struct RetailPriceRecord {
    #[dim(label = "Склад магазину")]
    pub warehouse: Ref<Warehouse>,
    #[dim(label = "Номенклатура")]
    pub item: Ref<Item>,
    /// The document that set the price (a record set in bypass of the documents may have none).
    #[dim(label = "Документ")]
    pub doc: Option<AnyDocRef>,
    #[value(label = "Роздрібна ціна")]
    pub price: Price,
    /// The order within a day (a record written outside the documents may have none, which counts
    /// as 0).
    #[value(label = "Порядок у документі")]
    pub seq: Option<i64>,
}

/// The definition of the register (generated from [`RetailPriceRecord`]).
pub fn def() -> InfoRegisterDef {
    RetailPriceRecord::info_def()
}

/// Write of a retail price by a posted document.
pub fn price_write(
    doc: &Document,
    warehouse: Ref<Warehouse>,
    item: Ref<Item>,
    price: Price,
    seq: i64,
) -> InfoWrite {
    let record = RetailPriceRecord {
        warehouse,
        item,
        doc: Some(AnyDocRef(doc.id)),
        price,
        seq: Some(seq),
    };
    InfoWrite {
        register: RETAIL_PRICES.into(),
        org: Some(doc.org),
        period: doc.date,
        dims: record
            .dims()
            .into_iter()
            .map(Option::unwrap_or_default)
            .collect(),
        value: record.value(),
    }
}
