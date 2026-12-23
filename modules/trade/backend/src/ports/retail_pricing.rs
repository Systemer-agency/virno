//! Shops kept at sale prices in trade documents, through the port `engine::stock::RetailPricing` of
//! the retail module: that module recognises the shop, gives its retail price and receives the
//! goods (the revaluation at a new price, the markup, its register), so trade knows neither its
//! catalog nor its registers. Without a provider of the port there are no such shops.
//!
//! Goods of such a shop are kept on 282 «Товари в торгівлі» at sale prices with the trade markup on
//! 285 «Торгова націнка» (Інструкція 291, рахунки 282, 285; П(С)БО 9 п. 22):
//!
//! * `trade.purchase_receipt` to such a shop: Dt 282 Ct 631 at the price without VAT, Dt 282 Ct 285
//!   for the markup up to the sale value; a new retail price revalues the goods already in the shop
//!   and becomes the shop's price;
//! * `trade.sales_invoice`, `trade.customer_return`, `trade.supplier_return` with such a shop are
//!   rejected ([`refuse_sale_store`]): the shop sells through the Z-reports of `mod-retail`, and
//!   returns go through its documents.

use engine::kinds::{Item, Warehouse};
use engine::prelude::*;
use engine::stock::RetailPricing;
use engine::typed::{FieldId, Ref};

pub use engine::stock::{RETAIL_GOODS as GOODS_IN_TRADE, SaleStore};

/// The shop at sale prices on a warehouse of an organization, if any.
pub fn sale_store(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    warehouse: &Ref<Warehouse>,
) -> Result<Option<SaleStore>> {
    engine::stock::retail::sale_store(ctx, org, warehouse)
}

/// The current retail price of an item in the shop on a warehouse (the price set on or before
/// `date`).
pub fn shop_price(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    warehouse: &Ref<Warehouse>,
    item: &Ref<Item>,
    date: Date,
) -> Result<Option<Price>> {
    match ctx.port::<dyn RetailPricing>() {
        Some(p) => p.retail_price(ctx, org, warehouse, item, date),
        None => Ok(None),
    }
}

/// The message refusing a trade document for a shop at sale prices.
pub fn refused(doc_type: &str, store: &SaleStore) -> String {
    match doc_type {
        "trade.sales_invoice" => format!(
            "«{}» — магазин у цінах продажу. Оптова реалізація з магазину в цінах продажу не підтримується; перемістіть товар на склад документом «Повернення товарів з магазину»",
            store.name
        ),
        "trade.supplier_return" => format!(
            "«{}» — магазин у цінах продажу. Поверніть товар з магазину на склад документом «Повернення товарів з магазину», потім оформіть повернення постачальнику",
            store.name
        ),
        "trade.customer_return" => format!(
            "«{}» — магазин у цінах продажу. Повернення від покупців магазину оформлюється у звіті про роздрібні продажі (Z-звіті)",
            store.name
        ),
        _ => format!(
            "«{}» — магазин у цінах продажу. Для магазину в цінах продажу використовуйте документи модуля «Роздріб»",
            store.name
        ),
    }
}

/// Rejects a trade document on a warehouse that is a shop at sale prices, with the error on the
/// warehouse field `field` of the `org` document of type `doc_type`.
pub fn refuse_sale_store(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    doc_type: &str,
    field: FieldId<Ref<Warehouse>, impl Sized>,
    warehouse: Option<Ref<Warehouse>>,
    errors: &mut Vec<FieldError>,
) -> Result<()> {
    if let Some(wh) = warehouse
        && let Some(store) = sale_store(ctx, org, &wh)?
    {
        errors.push(field.error(refused(doc_type, &store)));
    }
    Ok(())
}
