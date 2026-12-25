//! Goods received into a shop at sale prices through the port `engine::stock::RetailPricing`: the
//! sale prices of the rows, the Dt 282 Ct 631 entries and the port provider's receipt (the markup
//! on 285, the revaluation at a new price).

use crate::documents::common::TradeHeader;
use engine::prelude::*;
use engine::stock::{RetailPricing, ShopLine, StoreReceipt, store_receipt_doc};
use engine::typed::Account;
use engine::typed::{Ref, TypedRow};

use super::SALE_STORE_FLAG;
use super::model::ReceiptGoodsRow;
use crate::documents::common::{GOODS, Line, row_label, with_cur};
use crate::ports::retail_pricing::{self as retail, SaleStore};

/// The code of the rule that derives «Роздрібна ціна» in a receipt row ([`derive_retail_price`]).
pub(crate) const RETAIL_PRICE_RULE: &str = "trade.shopRetailPrice";

/// Derives «Роздрібна ціна» for a row of a receipt into a shop at sale prices: the item's current
/// price in the shop (set on or before the document date), until the accountant types another.
/// There is nothing to derive if the warehouse is not such a shop or the shop has no price for the
/// item.
pub(crate) fn derive_retail_price(
    ctx: &engine::ReadCtx<'_>,
    s: &engine::meta::derived::DeriveScope<'_>,
) -> Result<Option<serde_json::Value>> {
    let (Some(org), Some(date)) = (s.org, s.date) else {
        return Ok(None);
    };
    let (Some(wh), Some(item)) = (
        s.id(TradeHeader::F.warehouse.name()),
        s.id(ReceiptGoodsRow::F.item.name()),
    ) else {
        return Ok(None);
    };
    let reads: &dyn engine::BoundedReads = ctx;
    let wh = Ref::new(wh);
    if retail::sale_store(reads, &org, &wh)?.is_none() {
        return Ok(None);
    }
    Ok(retail::shop_price(reads, &org, &wh, &Ref::new(item), date)?
        .map(|p| engine::typed::FieldValue::write_value(&p)))
}

/// The forced «Роздрібна ціна» (`derive_force` of [`RETAIL_PRICE_RULE`]): a warehouse that is not a
/// shop at sale prices (or no warehouse) keeps no sale price, regardless of what was typed
/// (accounting at sale prices is only for retail trade, П(С)БО 9 п. 22). Returns `None` for a shop:
/// the price then follows [`derive_retail_price`].
pub(crate) fn force_retail_price(
    ctx: &engine::ReadCtx<'_>,
    s: &engine::meta::derived::DeriveScope<'_>,
) -> Result<Option<serde_json::Value>> {
    // A blank price needs no forcing: the rule itself gives none outside a shop.
    let (Some(org), Some(_)) = (s.org, s.value(ReceiptGoodsRow::F.retail_price)) else {
        return Ok(None);
    };
    let reads: &dyn engine::BoundedReads = ctx;
    let shop = match s.id(TradeHeader::F.warehouse.name()) {
        Some(wh) => retail::sale_store(reads, &org, &Ref::new(wh))?.is_some(),
        None => false,
    };
    Ok((!shop).then_some(serde_json::Value::Null))
}

/// The shop amounts of a receipt to a shop at sale prices: `retailAmount` = quantity × retail
/// price (the price is derived, [`derive_retail_price`]). Other warehouses keep no retail
/// amounts.
pub(super) fn recalc_retail(ctx: &dyn engine::BoundedReads, doc: &mut Document) -> Result<()> {
    let shop = match doc.header.read(TradeHeader::F.warehouse)? {
        Some(wh) => retail::sale_store(ctx, &doc.org, &wh)?.is_some(),
        None => false,
    };
    for row in doc.rows_mut(GOODS) {
        row.put(SALE_STORE_FLAG, shop);
        if !shop {
            // A warehouse that is not a shop at sale prices keeps no sale price.
            row.shift_remove("retailPrice");
            row.shift_remove("retailAmount");
            continue;
        }
        let g = ReceiptGoodsRow::F;
        match row.read(g.retail_price)? {
            Some(p) => {
                let q = row.read_or_default(crate::documents::model::LineFields::F.qty)?;
                row.write(g.retail_amount, p * q);
            }
            None => {
                row.unset(g.retail_amount);
            }
        }
    }
    Ok(())
}

/// Posts a goods line of a receipt into a shop at sale prices: Dt 282 Ct 631 at the price without
/// VAT. The `engine::stock::RetailPricing` provider adds Dt 282 Ct 285 for the trade markup up to
/// the sale value and the movement of its register; there is no `stock` movement. The sale value
/// may not be below the purchase price without VAT: a shop does not keep goods above their net
/// realisable value (П(С)БО 9 п. 22, 25). A new retail price revalues the goods already in the shop
/// and becomes the shop's price, as in «Передача в магазин» ([`ShopReceipt`]); an item has one
/// retail price per document.
pub(super) fn retail_receipt(
    ctx: &PostingCtx<'_>,
    doc: &Document,
    set: &mut MovementSet,
    l: &Line,
    row: &ReceiptGoodsRow,
    shop: &mut ShopReceipt<'_>,
) -> Result<()> {
    let (store, payable, parties) = (shop.store, shop.payable, shop.parties);
    let path = |f: &str| format!("goods[{}].{f}", l.index);
    let at = row_label("Товари", l.index);
    let warehouse = store.warehouse;
    if let Some(it) = ctx.catalog_item_opt(&l.item)?
        && engine::core_catalogs::ItemKind::of(&it)? != engine::core_catalogs::ItemKind::Goods
    {
        return Err(Error::field(
            path("item"),
            format!(
                "{at}: «{}» не є товаром. Від постачальника в магазин у цінах продажу надходять лише товари; власну продукцію передайте зі складу документом «Передача в магазин»",
                it.name
            ),
        ));
    }
    let price = match row.retail_price {
        Some(p) if p.is_positive() => p,
        _ => {
            return Err(Error::field(
                path("retailPrice"),
                format!("{at}: вкажіть роздрібну ціну — товар надходить у магазин у цінах продажу"),
            ));
        }
    };
    let sale = price * l.qty;
    let net = l.uah.net();
    let markup = sale - net;
    if markup.is_negative() {
        return Err(Error::field(
            path("retailPrice"),
            format!(
                "{at}: роздрібна ціна нижча за ціну придбання без ПДВ: сума в цінах продажу {} грн менша за {} грн",
                kernel::format_amount_ua(sale),
                kernel::format_amount_ua(net)
            ),
        ));
    }
    // One retail price of an item in a shop (as in «Передача в магазин»).
    if store.item_accounting {
        match shop.prices.iter().find(|(item, _, _)| *item == l.item) {
            Some((_, first, row)) if *first != price => {
                return Err(Error::field(
                    path("retailPrice"),
                    format!(
                        "{at}: роздрібна ціна відрізняється від ціни того самого товару в рядку {}: у магазині товар має одну роздрібну ціну",
                        row + 1
                    ),
                ));
            }
            Some(_) => {}
            None => shop.prices.push((l.item, price, l.index)),
        }
    }
    // Revalues the goods already in the shop at the new price and makes it the shop's price, using
    // the port provider's «Передача в магазин» code (П(С)БО 9 п. 22, 25).
    shop.receipt.revalue(ctx, set, doc, l.item, price)?;
    shop.receipt.record_price(set, doc, l.item, price);
    let chart = ctx.chart()?;
    let mut subs282: Vec<(&str, Id)> = vec![("warehouse", warehouse)];
    if store.item_accounting {
        subs282.push(("item", l.item));
    }
    let mut entry = GlEntry::between(engine::acc::GOODS_IN_RETAIL.account(), payable.clone(), net)
        .dr_by_kind(&chart, &subs282)
        .cr_subs(*parties)
        .content(format!("Надходження товарів у магазин, {}", doc.number));
    if store.item_accounting {
        entry = entry.dr_qty(l.qty);
    }
    set.entry(with_cur(entry, false, l.cur_net()));
    shop.receipt.receive(
        ctx,
        set,
        doc,
        ShopLine {
            item: l.item,
            qty: l.qty,
            cost: net,
            sale,
            line_no: l.line_no(),
        },
    )
}

/// The goods of one receipt into a shop at sale prices: the shop, the receipt from the
/// `engine::stock::RetailPricing` provider, the retail price of each item met (with the row index
/// for the message), and what every line credits: the supplier debt account and its subconto
/// (counterparty, contract).
pub(super) struct ShopReceipt<'a> {
    receipt: Box<dyn StoreReceipt>,
    prices: Vec<(Id, Price, usize)>,
    store: &'a SaleStore,
    payable: &'a Account,
    parties: &'a [Id; 2],
}

impl<'a> ShopReceipt<'a> {
    /// Returns `None` if no module provides the port (then [`retail::sale_store`] finds no shop
    /// either).
    pub(super) fn new(
        ctx: &PostingCtx<'_>,
        doc: &Document,
        store: &'a SaleStore,
        payable: &'a Account,
        parties: &'a [Id; 2],
    ) -> Result<Option<Self>> {
        let Some(port) = ctx.port::<dyn RetailPricing>() else {
            return Ok(None);
        };
        // The purchase declares `STORE_RECEIPT` (`meta.rs`), and the port takes only its witness.
        let doc = store_receipt_doc(ctx.app(), doc).ok_or_else(|| {
            Error::internal(format!(
                "тип документа {} не має можливості STORE_RECEIPT",
                doc.doc_type
            ))
        })?;
        Ok(Some(ShopReceipt {
            receipt: port.receipt(ctx, doc, store)?,
            prices: Vec::new(),
            store,
            payable,
            parties,
        }))
    }
}
