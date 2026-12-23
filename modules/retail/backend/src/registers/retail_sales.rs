//! Register `retail.sales` «Роздрібні продажі», a turnover register: the sales of the Z-reports by
//! `warehouse`, `item` and `rate`; resources `qty`, `gross` (revenue with VAT), `vat`, `sale` (sale
//! value written off). Returns are expense movements (sign −1). It is the source of the realized
//! sale value in the markup calculation, of the turnover for natural loss and of the reports.

use engine::kinds::{Item, Warehouse};
use engine::prelude::*;
use engine::typed::{Ref, RegisterRecord};
use engine::vat::VatRate;

/// Code of the register of retail sales.
pub const RETAIL_SALES: &str = RetailSalesRecord::CODE;

/// A record of `retail.sales`: a sale (+) or a return (−) of a Z-report per store warehouse, item
/// and VAT rate (the codes of the line rates, `engine::vat::LINE_VAT_RATES`).
#[derive(RegisterRecord, Debug, Clone, PartialEq)]
#[register(code = "retail.sales", label = "Роздрібні продажі", turnover)]
pub struct RetailSalesRecord {
    #[dim(label = "Склад магазину")]
    pub warehouse: Option<Ref<Warehouse>>,
    #[dim(label = "Номенклатура")]
    pub item: Option<Ref<Item>>,
    #[dim(label = "Ставка ПДВ")]
    pub rate: Option<VatRate>,
    #[resource(label = "Кількість")]
    pub qty: Qty,
    #[resource(label = "Виручка з ПДВ")]
    pub gross: Amount,
    #[resource(label = "ПДВ")]
    pub vat: Amount,
    #[resource(label = "Облікова продажна вартість")]
    pub sale: Amount,
}

/// The definition of the register (generated from [`RetailSalesRecord`]).
pub fn def() -> RegisterDef {
    RetailSalesRecord::register_def()
}
