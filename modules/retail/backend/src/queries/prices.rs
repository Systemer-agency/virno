//! The accounting price of goods in a store: the price of the balance, the retail price set in
//! `retail.prices`, the default price of the item.

use engine::core_catalogs::ItemData;
use engine::kinds::{Item, Warehouse};
use engine::prelude::*;
use engine::typed::{InfoRecordValue, Ref};

use crate::domain::balance::Balance;
use crate::registers::RetailPriceRecord;

/// Retail price of an item of a store set on or before `date` (`retail.prices`): the record of
/// the latest date, and of the latest document within a day.
pub fn set_price(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    warehouse: Ref<Warehouse>,
    item: Ref<Item>,
    date: Date,
) -> Result<Option<Price>> {
    latest_price(ctx, org, warehouse, item, date, None)
}

/// [`set_price`] on the date of `doc`, excluding what `doc` itself and the later documents of its
/// day set, so that «Стара ціна» of a reposted document is the one it had at the first posting.
fn latest_price(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    warehouse: Ref<Warehouse>,
    item: Ref<Item>,
    date: Date,
    doc: Option<&Document>,
) -> Result<Option<Price>> {
    let records = ctx.info_history(
        RetailPriceRecord::CODE,
        Some(org),
        &[&warehouse.to_string(), &item.to_string()],
    )?;
    let mut best: Option<((Date, i64), Price)> = None;
    for r in records.iter().filter(|r| r.period <= date) {
        // A record that cannot be read is an error, never an item without a price.
        let v = RetailPriceRecord::from_record(r)?;
        // saturate: a record without a sequence ranks first among those of its date
        let rank = (r.period, v.seq.unwrap_or(0));
        if let Some(d) = doc
            && (r.recorder == Some(d.id) || (d.seq != 0 && rank >= (d.date, d.seq)))
        {
            continue;
        }
        // Of records with the same rank, the later one in reading order wins.
        if best.as_ref().is_none_or(|(b, _)| rank >= *b) {
            best = Some((rank, v.price));
        }
    }
    Ok(best.map(|(_, price)| price))
}

/// The price an item is valued at in a store: the accounting price of the balance, else the
/// price set in `retail.prices`, else the default price of the item.
pub fn current_price(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    warehouse: Ref<Warehouse>,
    item: Ref<Item>,
    balance: Balance,
    date: Date,
) -> Result<Price> {
    if let Some(p) = balance.price() {
        return Ok(p);
    }
    fallback_price(ctx, org, warehouse, item, date)
}

/// The price of an item without a positive balance: `retail.prices`, else `item.defaultPrice`.
pub fn fallback_price(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    warehouse: Ref<Warehouse>,
    item: Ref<Item>,
    date: Date,
) -> Result<Price> {
    match set_price(ctx, org, warehouse, item, date)? {
        Some(p) => Ok(p),
        None => default_price(ctx, item),
    }
}

/// The price of an item in the store before `doc` («Стара ціна» of a document that sets prices):
/// the accounting price of the balance, else the price set before the document, else the item's
/// default price.
pub fn price_before(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    warehouse: Ref<Warehouse>,
    item: Ref<Item>,
    balance: Balance,
) -> Result<Price> {
    if let Some(p) = balance.price() {
        return Ok(p);
    }
    match latest_price(ctx, &doc.org, warehouse, item, doc.date, Some(doc))? {
        Some(p) => Ok(p),
        None => default_price(ctx, item),
    }
}

/// `item.defaultPrice`.
fn default_price(ctx: &dyn engine::BoundedReads, item: Ref<Item>) -> Result<Price> {
    Ok(match ctx.catalog_item_opt(&item.id())? {
        Some(it) => it
            .data_draft::<ItemData>()
            .strict()?
            .default_price
            // saturate: a card without a default price gives zero, and the check of the row asks
            // for a price
            .unwrap_or_default(),
        None => Price::ZERO,
    })
}
