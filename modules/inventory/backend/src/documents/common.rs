//! What several documents of the module share: the label of the goods table, the item field of a
//! stock row, the field paths and messages of a row, the common checks of goods rows and the
//! estimated cost of issues.

use engine::core_catalogs::{ItemData, ItemKind, STOCK_ITEM_KINDS};
use engine::kinds::{Item, Warehouse};
use engine::prelude::*;
use engine::stock::Estimated;
use engine::typed::{DocTotals, FieldId, FieldSet, Kind, Ref, TableId, TypedRow};

/// The moment at which a document "looks at" stock. It comes from the core and is shared by the
/// documents of every module.
pub(crate) use engine::stock::stock_moment;

/// Label of the goods table.
pub(crate) const GOODS_LABEL: &str = "Товари";

/// The totals of a document that issues goods at cost (a transfer, a write-off): the estimated
/// cost of the rows.
#[derive(DocTotals, Debug, Clone, PartialEq)]
pub struct IssueTotals {
    #[field(no_meta)]
    pub total: Option<Amount>,
}

/// The items a stock row offers (`#[field(meta = stock_item)]`): goods, materials, low-value items,
/// semi-finished and finished products, but no groups or services (the messages are those of
/// [`check_goods_rows`]).
pub fn stock_item(f: FieldMeta) -> FieldMeta {
    f.choice(not_group("«{value}» — група номенклатури, оберіть товар"))
        .choice(
            ChoiceParam::values(ItemData::F.kind.name(), STOCK_ITEM_KINDS)
                .message("«{value}» — послуга, її не обліковують на складі"),
        )
}

/// «An element, not a group» with the module's own text (instead of the implicit rule I2).
pub fn not_group(text: &str) -> ChoiceParam {
    ChoiceParam::is_group(false).message(text)
}

/// Field path of a row of a table: `goods[2].qty`.
pub(crate) fn path<R, T: ?Sized>(
    table: TableId<R, impl Sized>,
    i: usize,
    field: FieldId<T, impl Sized>,
) -> String {
    format!("{}[{i}].{}", table.name(), field.name())
}

/// Message prefix of a goods row: «Товари, рядок 3: …».
pub(crate) fn row_msg(i: usize, msg: &str) -> String {
    format!("{GOODS_LABEL}, рядок {}: {msg}", i + 1)
}

/// Removes a field of a row keeping the order of the other keys (as the hand-written code did:
/// the stored JSON of a recalculated row keeps its order).
pub(crate) fn clear<T: ?Sized>(row: &mut Row, field: FieldId<T, impl Sized>) {
    row.shift_remove(field.name());
}

/// The item and the quantity of a goods row of a draft, for [`check_goods_rows`].
pub(crate) struct GoodsRow {
    pub item: Option<Ref<Item>>,
    /// Zero if blank (`Fields::get_qty`).
    pub qty: Qty,
}

/// Common checks of goods rows: at least one row, goods (not services), a positive quantity. The
/// error paths are those of the table `table` with the fields `item` and `qty` of its rows.
pub(crate) fn check_goods_rows<R: FieldSet>(
    ctx: &dyn engine::BoundedReads,
    table: TableId<R, impl Sized>,
    fields: (FieldId<Ref<Item>, R>, FieldId<Qty, R>),
    rows: &[GoodsRow],
    errors: &mut Vec<FieldError>,
) -> Result<()> {
    let (item_f, qty_f) = fields;
    if rows.is_empty() {
        errors.push(FieldError::new(
            table.name(),
            "Додайте хоча б один рядок товарів",
        ));
    }
    for (i, row) in rows.iter().enumerate() {
        if let Some(item) = row.item {
            match ctx.catalog_item_opt(&item.id())? {
                Some(it) if it.catalog_type == Item::CODE && it.is_group => {
                    errors.push(FieldError::new(
                        path(table, i, item_f),
                        row_msg(
                            i,
                            &format!("«{}» — група номенклатури, оберіть товар", it.name),
                        ),
                    ))
                }
                Some(it) if it.catalog_type == Item::CODE && !ItemKind::of(&it)?.is_stock() => {
                    errors.push(FieldError::new(
                        path(table, i, item_f),
                        row_msg(
                            i,
                            &format!("«{}» — послуга, її не обліковують на складі", it.name),
                        ),
                    ))
                }
                // This arm takes a catalog item that is kept in stock, or a reference into another
                // catalog, which the reference check of the field rejects on save.
                Some(_) | None => {}
            }
        }
        if !row.qty.is_positive() {
            errors.push(FieldError::new(
                path(table, i, qty_f),
                row_msg(i, "кількість має бути більшою за нуль"),
            ));
        }
    }
    Ok(())
}

/// Fills the cost column `amount` of the rows of `table` with the estimated cost of issuing them
/// from `warehouse` at the document's moment (`engine::stock::estimate_issues`; a row with nothing
/// to estimate is cleared) and returns the total. This is the estimate for a draft: a posted
/// document is read with the cost of its entries (`DocumentTypeMeta::cost_column`).
pub(crate) fn estimate_issue_amounts<R>(
    ctx: &dyn engine::BoundedReads,
    doc: &mut Document,
    table: TableId<R, impl Sized>,
    amount: FieldId<Amount, impl Sized>,
    warehouse: Option<Ref<Warehouse>>,
) -> Result<Estimated<Amount>> {
    let costs = engine::stock::estimate_issues(ctx, doc, table.name(), warehouse.map(|w| w.id()))?;
    let mut total = Estimated::default();
    let rows = doc.tables.entry(table.name().to_string()).or_default();
    for (row, cost) in rows.iter_mut().zip(costs) {
        match cost {
            Some(cost) => {
                row.write(amount, cost.estimate());
                total += cost;
            }
            None => clear(row, amount),
        }
    }
    Ok(total)
}
