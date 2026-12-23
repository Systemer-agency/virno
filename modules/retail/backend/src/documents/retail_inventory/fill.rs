//! The form command `retail.inventory.fill` of the store count.

use engine::kinds::Item;
use engine::prelude::*;
use engine::typed::{FieldSet, Ref, TypedRow};

use super::{InventoryHeader, InventoryLine, InventoryTables};
use crate::documents::common::store_field_name;
use crate::model::catalogs::Store;
use crate::queries::stock::{doc_moment, stock_balances, stock_total};

/// RPC method of the form command «Заповнити за обліковими залишками».
pub const FILL_INVENTORY: &str = "retail.inventory.fill";

/// Fills a count with every item in the store's book balance (`retail.inventory.fill`): existing
/// rows keep their counted quantity, and new rows get the book quantity as the counted one. A store
/// without item accounting gets one row with the book amount.
pub fn fill_inventory(ctx: &dyn engine::BoundedReads, doc: &mut Document) -> Result<()> {
    let store_id = InventoryHeader::read_draft(&doc.header)
        .strict()?
        .store
        .store
        .ok_or_else(|| {
            Error::field(
                store_field_name(),
                "Оберіть магазин, щоб заповнити інвентаризацію",
            )
        })?;
    let store = Store::load(ctx, &doc.org, &store_id, store_field_name())?;
    store.require_sale_prices(store_field_name())?;
    let at = MomentBound::Before(doc_moment(doc));
    let goods = InventoryTables::F.goods.name();
    let f = InventoryLine::F;
    if !store.item_accounting {
        if doc.rows(goods).is_empty() {
            let total = stock_total(ctx, &doc.org, store.warehouse, at)?;
            let mut row = Row::new();
            row.write(f.sale_actual, total.sale);
            doc.rows_mut(goods).push(row);
        }
        return Ok(());
    }
    let books = stock_balances(ctx, &doc.org, store.warehouse, at)?;
    let mut present: Vec<Ref<Item>> = Vec::new();
    for r in doc.rows(goods) {
        if let Some(item) = r.read(f.item)? {
            present.push(item);
        }
    }
    let names = ctx.names();
    let mut missing: Vec<(String, Ref<Item>, Qty)> = books
        .iter()
        .filter_map(|(item, b)| item.map(|i| (i, *b)))
        .filter(|(i, b)| !present.contains(i) && (!b.qty.is_zero() || !b.sale.is_zero()))
        .map(|(i, b)| (names.sort_key(&i.to_string()), i, b.qty))
        .collect();
    missing.sort();
    let rows = doc.rows_mut(goods);
    for (_, item, qty) in missing {
        let mut row = Row::new();
        row.write(f.item, item);
        row.write(f.qty_actual, qty.max_of(Qty::ZERO));
        rows.push(row);
    }
    Ok(())
}
