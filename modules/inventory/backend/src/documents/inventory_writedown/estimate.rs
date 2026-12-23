//! Estimates a write-down before posting: takes the costing state of each row's key just before the
//! document and revalues it row by row, exactly as the calculator `inventory.costing` does on
//! posting. The form shows the estimate, and the print form of a draft prints it.

use std::collections::HashMap;

use engine::core_catalogs::Item;
use engine::prelude::*;
use engine::typed::{AnyDocRef, Ref, TypedRow};

use super::meta::{WritedownHeader, WritedownLine, WritedownTables};
use crate::documents::common::stock_moment;
use crate::domain::costing::{CostState, StockKey};
use crate::queries::costing_state::state_before;

/// Effect of one row at the document's moment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RowEstimate {
    /// The total stock of the item in the warehouse before the document.
    pub book_qty: Qty,
    pub book_amount: Amount,
    /// Carrying amount of the units assessed before the revaluation.
    pub carrying: Amount,
    /// Write-down (≥ 0).
    pub writedown: Amount,
    /// Restoration (≥ 0).
    pub restoration: Amount,
}

/// The effects of the rows: the costing state just before the document (without its own
/// revaluation), revalued row by row exactly as the `inventory.costing` calculator does on posting.
pub fn row_effects(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
) -> Result<Vec<Option<RowEstimate>>> {
    let rows = doc.rows(WritedownTables::F.goods.name());
    let Some(warehouse) = doc.header.read(WritedownHeader::F.warehouse)? else {
        return Ok(vec![None; rows.len()]);
    };
    let at = stock_moment(doc);
    let exclude = (doc.seq > 0).then_some(AnyDocRef(doc.id));
    let method = ctx.policy(&doc.org, doc.date)?.inventory_method;
    let l = WritedownLine::F;
    let mut states: HashMap<Ref<Item>, CostState> = HashMap::new();
    let mut out = Vec::new();
    for row in rows {
        let (Ok(Some(item)), Ok(qty), Ok(Some(nrv))) =
            (row.read(l.item), row.read(l.qty), row.read(l.nrv_price))
        else {
            out.push(None);
            continue;
        };
        // saturate: a blank quantity of a draft estimates no effect (zero), as the form shows it
        let qty = qty.unwrap_or_default();
        let state = match states.entry(item) {
            std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
            std::collections::hash_map::Entry::Vacant(e) => e.insert(state_before(
                ctx,
                &doc.org,
                &StockKey::new(warehouse, item),
                at,
                exclude.as_ref(),
            )?),
        };
        let mut est = RowEstimate {
            book_qty: state.qty(),
            book_amount: state.amount(),
            carrying: state.carrying(method, qty, None),
            ..Default::default()
        };
        for r in state.revalue(method, qty, nrv, None) {
            if r.delta.is_negative() {
                est.writedown -= r.delta;
            } else {
                est.restoration += r.delta;
            }
        }
        out.push(Some(est));
    }
    Ok(out)
}
