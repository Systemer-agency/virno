//! A warehouse's book balance by item (the `stock` register) and the unit cost of a balance. The
//! inventory count compares the counted quantities with them, and the write-down to net realisable
//! value starts from them (Положення про інвентаризацію активів та зобов'язань, наказ Мінфіну від
//! 02.09.2014 № 879; П(С)БО 9 п. 24).

use std::collections::HashMap;

use engine::core_catalogs::ItemData;
use engine::kinds::{Item, Warehouse};
use engine::prelude::*;
use engine::stock::register::StockRecord;
use engine::typed::{Ref, TypedRow};

/// Returns a warehouse's book balance by item just before `at`.
///
/// The warehouse is the first dimension of `stock`, so this is a bounded read of one register key;
/// the forms of the count and of the write-down read it.
pub fn book_balances(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    warehouse: Ref<Warehouse>,
    at: Moment,
) -> Result<HashMap<Ref<Item>, (Qty, Amount)>> {
    let f = StockRecord::F;
    let rows = ctx.key_balance(
        StockRecord::CODE,
        org,
        MomentBound::Before(at),
        &engine::registers::RegKey::of(warehouse.id()),
        &[f.item.name()],
    )?;
    let mut out = Vec::new();
    for r in rows {
        if let Some(i) = r.ref_id(f.item)? {
            out.push((
                Ref::new(i),
                (r.qty(f.qty.name())?, r.amount(f.amount.name())?),
            ));
        }
    }
    Ok(out.into_iter().collect())
}

/// Unit cost of a book balance; the item's default price when there is no positive balance.
pub fn unit_cost(
    ctx: &dyn engine::BoundedReads,
    item: Ref<Item>,
    qty: Qty,
    amount: Amount,
) -> Result<Price> {
    if qty.is_positive()
        && let Some(p) = amount.unit_price(qty)
    {
        return Ok(p);
    }
    Ok(match ctx.catalog_item_opt(&item.id())? {
        // saturate: no stock to average and no default price on the card: zero unit price, as for a card that is not found right below
        Some(it) => it.data.read(ItemData::F.default_price)?.unwrap_or_default(),
        None => Price::ZERO,
    })
}
