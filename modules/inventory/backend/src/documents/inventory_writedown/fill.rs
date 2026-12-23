//! The command «Заповнити за залишками» of the write-down form (`inventory.writedown.fill`).

use engine::core_catalogs::Item;
use engine::prelude::*;
use engine::typed::{Ref, TypedRow};

use super::meta::{WritedownHeader, WritedownLine, WritedownTables};
use crate::documents::common::stock_moment;
use crate::queries::book_balances::{book_balances, unit_cost};

/// Fills the document with every item in stock in its warehouse (`inventory.writedown.fill`):
/// existing rows stay, and new rows get the book quantity, with the book unit cost as the NRV.
pub fn fill_writedown(ctx: &ReadCtx<'_>, doc: &mut Document) -> Result<()> {
    let f = WritedownHeader::F;
    let warehouse = doc
        .header
        .read(f.warehouse)?
        .ok_or_else(|| Error::field(f.warehouse.name(), "Оберіть склад, щоб заповнити уцінку"))?;
    let books = book_balances(ctx, &doc.org, warehouse, stock_moment(doc))?;
    let goods = WritedownTables::F.goods;
    let l = WritedownLine::F;
    let mut present: Vec<Ref<Item>> = Vec::new();
    for r in doc.rows(goods.name()) {
        if let Some(item) = r.read(l.item)? {
            present.push(item);
        }
    }
    let names = ctx.names();
    let mut missing: Vec<(String, Ref<Item>, Qty, Amount)> = books
        .iter()
        .filter(|(item, (qty, _))| !present.contains(item) && qty.is_positive())
        .map(|(item, (qty, amount))| (names.sort_key(&item.id().to_string()), *item, *qty, *amount))
        .collect();
    missing.sort();
    for (_, item, qty, amount) in missing {
        let price = unit_cost(ctx, item, qty, amount)?;
        let mut row = Row::new();
        row.write(l.item, item);
        row.write(l.qty, qty);
        row.write(l.nrv_price, price);
        doc.tables
            .entry(goods.name().to_string())
            .or_default()
            .push(row);
    }
    Ok(())
}
