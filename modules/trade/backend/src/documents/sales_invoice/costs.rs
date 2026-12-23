//! The costs a posted sale wrote off, read by its returns (the cost of the returned goods) and its
//! adjustments (the minimum-base warning).

use std::collections::BTreeMap;

use engine::prelude::*;

/// Costs of the goods a sale wrote off: the derived (calculator) `stock` expenses per item, that
/// is, the movements of the sale as a recorder (a bounded read: the rows of one recorder).
pub fn sale_costs(
    ctx: &dyn engine::BoundedReads,
    sale: &Document,
) -> Result<BTreeMap<Id, (Qty, Amount)>> {
    let mut out: BTreeMap<Id, (Qty, Amount)> = BTreeMap::new();
    for m in ctx.recorder_movements(&sale.id)? {
        if m.register != "stock" || m.source == "primary" || m.sign >= 0 {
            continue;
        }
        let Some(item) = m.row.ref_id(engine::stock::register::StockRecord::F.item)? else {
            continue;
        };
        let e = out.entry(item).or_insert((Qty::ZERO, Amount::ZERO));
        e.0 += m
            .row
            .qty(engine::stock::register::StockRecord::F.qty.name())?;
        e.1 += m
            .row
            .amount(engine::stock::register::StockRecord::F.amount.name())?;
    }
    Ok(out)
}
