//! The command «Заповнити за обліковими залишками» of the inventory count form
//! (`inventory.count.fill`).

use std::collections::HashSet;

use engine::kinds::Item;
use engine::prelude::*;
use engine::typed::{Ref, TypedRow};

use super::{CountRow, InventoryCountHeader, InventoryCountTables};
use crate::documents::common::stock_moment;
use crate::queries::book_balances::book_balances;

/// Fills a count with every item that has a book balance in its warehouse (`inventory.count.fill`):
/// existing rows keep their counted quantity, and new rows take the book quantity as the counted
/// one.
pub fn fill_count(ctx: &ReadCtx<'_>, doc: &mut Document) -> Result<()> {
    let f = InventoryCountHeader::F;
    let warehouse = doc.header.read(f.warehouse)?.ok_or_else(|| {
        Error::field(
            f.warehouse.name(),
            "Оберіть склад, щоб заповнити інвентаризацію",
        )
    })?;
    let books = book_balances(ctx, &doc.org, warehouse, stock_moment(doc))?;
    let goods = InventoryCountTables::F.goods;
    let r = CountRow::F;
    let mut present: HashSet<Ref<Item>> = HashSet::new();
    for row in doc.rows(goods.name()) {
        if let Some(item) = row.read(r.item)? {
            present.insert(item);
        }
    }
    let names = ctx.names();
    let mut missing: Vec<(String, Ref<Item>, Qty)> = books
        .iter()
        .filter(|(item, (qty, amount))| {
            !present.contains(*item) && (!qty.is_zero() || !amount.is_zero())
        })
        .map(|(item, (qty, _))| (names.sort_key(&item.id().to_string()), *item, *qty))
        .collect();
    missing.sort();
    let rows = doc.tables.entry(goods.name().to_string()).or_default();
    for (_, item, qty) in missing {
        let mut row = Row::new();
        row.write(r.item, item);
        row.write(r.actual_qty, qty.max_of(Qty::ZERO));
        rows.push(row);
    }
    Ok(())
}
