//! The lines of an inventory count as its print forms show them («Інвентаризаційний опис»,
//! «Порівняльна відомість результатів інвентаризації») and the materially responsible person of
//! the count.

use engine::people::{CommissionMember, Signatory};
use engine::prelude::*;
use engine::typed::FieldSet;

use crate::documents::common::stock_moment;
use crate::documents::inventory_count::{InventoryCountHeader, InventoryCountTables};
use crate::print::common::{ItemText, item_text, warehouse_text};
use crate::queries::book_balances::{book_balances, unit_cost};

/// A line of an inventory count as printed: book and counted quantities and values.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct CountRow {
    pub item: ItemText,
    pub price: Price,
    pub book_qty: Qty,
    pub book_amount: Amount,
    /// `None` if not counted yet (a blank list for the commission).
    pub actual_qty: Option<Qty>,
    /// `book_amount + price × (actual − book)`: the actual value differs from the book one by
    /// exactly the amount of the shortage or surplus.
    pub actual_amount: Option<Amount>,
    pub diff_qty: Qty,
    pub diff_amount: Amount,
}

/// The lines of an inventory count with the book balances at its moment: the same values the form
/// shows after «Записати», recomputed so that back-dated documents are reflected.
pub(crate) fn count_rows(ctx: &PrintCtx<'_>, doc: &Document) -> Result<Vec<CountRow>> {
    let h = InventoryCountHeader::read_draft(&doc.header).strict()?;
    let books = match h.warehouse {
        Some(w) => book_balances(ctx, &doc.org, w, stock_moment(doc))?,
        None => Default::default(),
    };
    let mut out = Vec::new();
    for row in doc.table_draft(InventoryCountTables::F.goods).strict()? {
        let item = row.item;
        let (book_qty, book_amount) = item
            .and_then(|i| books.get(&i).copied())
            // saturate: a row without an item or with no book stock prints zero book figures
            .unwrap_or_default();
        let price = match item {
            Some(i) => unit_cost(ctx, i, book_qty, book_amount)?,
            None => Price::ZERO,
        };
        let actual_qty = row.actual_qty;
        let (diff_qty, diff_amount, actual_amount) = match actual_qty {
            Some(actual) => {
                let diff = actual - book_qty;
                let diff_amount = price * diff;
                (diff, diff_amount, Some(book_amount + diff_amount))
            }
            None => (Qty::ZERO, Amount::ZERO, None),
        };
        out.push(CountRow {
            item: item_text(ctx, item)?,
            price,
            book_qty,
            book_amount,
            actual_qty,
            actual_amount,
            diff_qty,
            diff_amount,
        });
    }
    Ok(out)
}

/// The materially responsible person of a count on its date: the one in the document field, or else
/// the warehouse's person (the name from the person's card, the position on that date).
pub(crate) fn count_responsible(ctx: &PrintCtx<'_>, doc: &Document) -> Result<Option<Signatory>> {
    let h = InventoryCountHeader::read_draft(&doc.header).strict()?;
    if let Some(own) = engine::people::signatory_of(ctx, h.responsible, doc.date)? {
        return Ok(Some(own));
    }
    Ok(warehouse_text(ctx, h.warehouse, doc.date)?.responsible)
}

/// The commission of a count, from its table; if it is empty, the list prints blank spaces.
pub(crate) fn count_commission(doc: &Document) -> Result<Vec<CommissionMember>> {
    doc.table(InventoryCountTables::F.commission)
}
