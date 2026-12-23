//! Negative stock balances in warehouses: the shared rule of the signal «Від'ємні залишки»
//! ([`crate::review`]) and of the filter «Лише від'ємні залишки» of «Залишки товарів», which the
//! signal opens.
//!
//! A position is an item in a warehouse (the dimensions by which the register `stock` controls its
//! balance, `control_negative(warehouse, item)`) whose quantity at the end of a day is below zero.
//! Such a balance arises only while the accounting policy allows negative stock
//! (`allowNegativeStock`); otherwise the register rejects the document. The rule only reads and
//! writes nothing.

use engine::core_catalogs::{Item, Warehouse};
use engine::prelude::*;
use engine::stock::register::StockRecord;
use engine::typed::Ref;

/// An item in a warehouse with a negative balance.
#[derive(Debug, Clone, PartialEq)]
pub struct NegativePosition {
    pub warehouse: Option<Ref<Warehouse>>,
    pub item: Option<Ref<Item>>,
    /// The quantity, below zero.
    pub qty: Qty,
}

impl NegativePosition {
    /// The key of the position: the warehouse and the item.
    pub fn key(&self) -> (Option<Ref<Warehouse>>, Option<Ref<Item>>) {
        (self.warehouse, self.item)
    }
}

/// The positions of `org` with a negative balance at the end of `date`.
pub fn negative_positions(
    ctx: &dyn PostingReads,
    org: &Id,
    date: Date,
) -> Result<Vec<NegativePosition>> {
    let s = StockRecord::F;
    let rows = ctx.balance(
        StockRecord::CODE,
        org,
        MomentBound::end_of_day(date),
        &DimFilter::new(),
        &[s.warehouse.name(), s.item.name()],
    )?;
    let mut out = Vec::new();
    for r in &rows {
        let qty = r.qty(s.qty.name())?;
        if qty.is_negative() {
            out.push(NegativePosition {
                warehouse: r.ref_id(s.warehouse)?.map(Ref::new),
                item: r.ref_id(s.item)?.map(Ref::new),
                qty,
            });
        }
    }
    Ok(out.into_iter().collect())
}
