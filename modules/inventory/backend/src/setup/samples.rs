//! Sample document of the module for the print samples (`ledgerd print-samples`, the server test
//! `every_print_form_prints_on_the_demo_year`), because the demo year has no write-down of stock.
//! On 31 December of the demo year the builder posts a write-down to net realisable value of the
//! goods with the largest balance in `stock`. Every call goes through the RPC methods the clients
//! use (`doc.new`, the fill command of the document, `doc.save`), and fields are written through
//! their structures. The server runs the builder in a savepoint that it rolls back, so the demo
//! database is never changed. In the same way the demo year gets a free transfer of stock to a
//! military unit (`inventory.free_transfer`, posted) and an offset of a regrading of a count
//! (`inventory.regrading_offset`, a draft on a draft count, because the demo items have no group of
//! the offset).

use std::collections::BTreeMap;

use engine::kinds::{Item, Warehouse};
use engine::prelude::*;
use engine::stock::register::StockRecord;
use engine::typed::{Kind, Ref, RegisterRecord, TypedRow};
use rust_decimal_macros::dec;
use serde::Serialize;

use crate::documents::free_receipt::{
    FreeReceipt, FreeReceiptHeader, FreeReceiptLine, FreeReceiptTables,
};
use crate::documents::free_transfer::{
    FreeTransfer, FreeTransferHeader, FreeTransferLine, FreeTransferTables, RecipientKind,
};
use crate::documents::inventory_count::{
    CountRow, InventoryCount, InventoryCountHeader, InventoryCountTables,
};
use crate::documents::inventory_writedown::{
    FILL_WRITEDOWN, InventoryWritedown, WritedownHeader, WritedownLine, WritedownTables,
};
use crate::documents::regrading_offset::{RegradingOffset, RegradingOffsetTables, RegradingPair};

/// The document type of the sample.
const WRITEDOWN: &str = InventoryWritedown::CODE;

/// Registers the builder of the sample.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.contribute::<print::samples::Samples>(print::samples::sample(
        &[
            WRITEDOWN,
            FreeTransfer::CODE,
            FreeReceipt::CODE,
            RegradingOffset::CODE,
        ],
        |ctx, org, year| {
            Ok(BTreeMap::from([
                (WRITEDOWN, writedown(ctx, org, year)?),
                (FreeTransfer::CODE, free_transfer(ctx, org, year)?),
                (FreeReceipt::CODE, free_receipt(ctx, org, year)?),
                (RegradingOffset::CODE, regrading(ctx, org, year)?),
            ]))
        },
    ));
}

/// The params of `doc.new`.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DocNew<'a> {
    #[serde(rename = "type")]
    doc_type: &'a str,
    org: Id,
    date: Date,
    #[serde(skip_serializing_if = "Option::is_none")]
    based_on: Option<Id>,
}

/// Params of a fill command and of `doc.save` (`post` is used only by the save).
#[derive(Serialize)]
struct DocParams<'a> {
    doc: &'a Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    post: Option<bool>,
}

fn id_of(v: &Value) -> Result<Id> {
    let id = v["id"]
        .as_str()
        .ok_or_else(|| Error::internal("зразок: метод не повернув id"))?;
    Id::parse(id).map_err(|_| Error::internal("зразок: метод не повернув id"))
}

/// The object of a JSON value (a header, a row of a table) to write its fields.
fn object(v: &mut Value) -> Result<&mut Row> {
    v.as_object_mut()
        .ok_or_else(|| Error::internal("зразок: метод повернув неочікуваний документ"))
}

/// A balance of `stock`: `(warehouse, item, qty, amount)`.
type StockRow = (Ref<Warehouse>, Ref<Item>, Qty, Amount);

/// Goods in stock at the end of a day, the largest quantity first.
fn goods_in_stock(ctx: &WriteCtx<'_>, org: Id, on: Date) -> Result<Vec<StockRow>> {
    let f = StockRecord::F;
    let rows = ctx.read().balance(
        StockRecord::CODE,
        &org,
        MomentBound::end_of_day(on),
        &DimFilter::default(),
        &[f.warehouse.name(), f.item.name()],
    )?;
    let mut out = Vec::new();
    for row in &rows {
        let r = StockRecord::from_reg_row(row)?;
        if let (Some(warehouse), Some(item)) = (r.warehouse, r.item)
            && r.qty.is_positive()
            && r.amount.is_positive()
        {
            out.push((warehouse, item, r.qty, r.amount));
        }
    }
    out.sort_by_key(|a| std::cmp::Reverse(a.2));
    Ok(out)
}

/// A write-down to net realisable value of goods in stock on the 31st of December: NRV = 90 %
/// of the book unit cost (П(С)БО 9 п. 28).
fn writedown(ctx: &mut WriteCtx<'_>, org: Id, year: i32) -> Result<Id> {
    let on = Date::from_ymd_opt(year, 12, 31)
        .ok_or_else(|| Error::internal("зразок: некоректна дата"))?;
    let stock = goods_in_stock(ctx, org, on)?;
    let Some((warehouse, item, _, _)) = stock.first().cloned() else {
        return Err(Error::business("у демо-даних на 31.12 немає запасів"));
    };
    let new = DocNew {
        doc_type: WRITEDOWN,
        org,
        date: on,
        based_on: None,
    };
    let mut d = ctx.call_method("doc.new", serde_json::to_value(new)?)?;
    let h = WritedownHeader::F;
    let header = object(&mut d["header"])?;
    header.write(h.warehouse, warehouse);
    header.write(
        h.basis,
        "Наказ про оцінку запасів на дату балансу".to_string(),
    );
    let fill = DocParams {
        doc: &d,
        post: None,
    };
    let mut d = ctx.call_method(FILL_WRITEDOWN, serde_json::to_value(fill)?)?;
    let goods = WritedownTables::F.goods.name();
    let no_stock = || Error::business("на складі немає запасів для уцінки");
    let rows = d["tables"][goods].as_array().ok_or_else(no_stock)?;
    let l = WritedownLine::F;
    let mut chosen = None;
    for r in rows {
        let r = r
            .as_object()
            .ok_or_else(|| Error::internal("зразок: некоректний рядок уцінки"))?;
        if r.read(l.item)? == Some(item) {
            chosen = Some(r.clone());
            break;
        }
    }
    let first = rows.first().and_then(Value::as_object).cloned();
    let Some(mut row) = chosen.or(first) else {
        return Err(no_stock());
    };
    let price = row.read(l.nrv_price)?.ok_or_else(no_stock)?;
    let nrv = price.decimal() * dec!(0.9);
    row.write(
        l.nrv_price,
        Price::new(nrv.round_dp_with_strategy(2, kernel::ROUNDING)),
    );
    d["tables"][goods] = Value::Array(vec![Value::Object(row)]);
    let save = DocParams {
        doc: &d,
        post: Some(true),
    };
    id_of(&ctx.call_method("doc.save", serde_json::to_value(save)?)?)
}

/// The 30th of December of the demo year, with the two largest balances of `stock` of one
/// warehouse.
fn two_goods(ctx: &WriteCtx<'_>, org: Id, year: i32) -> Result<(Date, Vec<StockRow>)> {
    let on = Date::from_ymd_opt(year, 12, 30)
        .ok_or_else(|| Error::internal("зразок: некоректна дата"))?;
    let stock = goods_in_stock(ctx, org, on)?;
    let Some(first) = stock.first().cloned() else {
        return Err(Error::business("у демо-даних на 30.12 немає запасів"));
    };
    let same: Vec<StockRow> = stock
        .into_iter()
        .filter(|r| r.0 == first.0)
        .take(2)
        .collect();
    Ok((on, same))
}

/// Posts a free transfer of one unit of the goods with the largest balance to a military unit (no
/// VAT, п. 32-1 підрозд. 2 розд. XX ПКУ).
fn free_transfer(ctx: &mut WriteCtx<'_>, org: Id, year: i32) -> Result<Id> {
    let (on, goods) = two_goods(ctx, org, year)?;
    let Some((warehouse, item, _, _)) = goods.first().cloned() else {
        return Err(Error::business("у демо-даних немає запасів"));
    };
    let recipient = ctx
        .read()
        .catalog_items(<engine::kinds::Counterparty as Kind>::CODE, None)?
        .into_iter()
        .find(|c| !c.is_group && !c.deletion_mark)
        .ok_or_else(|| Error::business("у демо-даних немає контрагентів"))?;
    let new = DocNew {
        doc_type: FreeTransfer::CODE,
        org,
        date: on,
        based_on: None,
    };
    let mut d = ctx.call_method("doc.new", serde_json::to_value(new)?)?;
    let h = FreeTransferHeader::F;
    let header = object(&mut d["header"])?;
    header.write(h.warehouse, warehouse);
    header.write(h.recipient, Ref::new(recipient.id));
    header.write(h.recipient_kind, RecipientKind::Defense);
    header.write(
        h.supporting_document,
        "Акт приймання-передачі № 1; запит військової частини № 15".to_string(),
    );
    let l = FreeTransferLine::F;
    let mut row = Row::new();
    row.write(l.item, item);
    row.write(l.qty, Qty::from_int(1));
    d["tables"][FreeTransferTables::F.goods.name()] = Value::Array(vec![Value::Object(row)]);
    let save = DocParams {
        doc: &d,
        post: Some(true),
    };
    id_of(&ctx.call_method("doc.save", serde_json::to_value(save)?)?)
}

/// Posts a free receipt from a counterparty of two units of the goods with the largest balance, at
/// a fair value equal to their unit cost (НП(С)БО 9 п. 12).
fn free_receipt(ctx: &mut WriteCtx<'_>, org: Id, year: i32) -> Result<Id> {
    let (on, goods) = two_goods(ctx, org, year)?;
    let Some((warehouse, item, qty, amount)) = goods.first().cloned() else {
        return Err(Error::business("у демо-даних немає запасів"));
    };
    let donor = ctx
        .read()
        .catalog_items(<engine::kinds::Counterparty as Kind>::CODE, None)?
        .into_iter()
        .find(|c| !c.is_group && !c.deletion_mark)
        .ok_or_else(|| Error::business("у демо-даних немає контрагентів"))?;
    let new = DocNew {
        doc_type: FreeReceipt::CODE,
        org,
        date: on,
        based_on: None,
    };
    let mut d = ctx.call_method("doc.new", serde_json::to_value(new)?)?;
    let h = FreeReceiptHeader::F;
    let header = object(&mut d["header"])?;
    header.write(h.warehouse, warehouse);
    header.write(h.donor, Ref::new(donor.id));
    header.write(h.supporting_document, "Договір дарування № 3".to_string());
    let l = FreeReceiptLine::F;
    let mut row = Row::new();
    row.write(l.item, item);
    row.write(l.qty, Qty::from_int(2));
    // The unit cost of the balance serves as the fair value for the sample (`goods_in_stock` gives
    // a positive quantity, so there is a price).
    let price = amount
        .unit_price(qty)
        .ok_or_else(|| Error::internal("зразок: залишок без кількості"))?;
    row.write(l.fair_value, price);
    d["tables"][FreeReceiptTables::F.goods.name()] = Value::Array(vec![Value::Object(row)]);
    let save = DocParams {
        doc: &d,
        post: Some(true),
    };
    id_of(&ctx.call_method("doc.save", serde_json::to_value(save)?)?)
}

/// Creates a draft count of the warehouse that holds the two largest balances (one unit short of
/// the first item, one unit in surplus of the second) and a draft offset of that pair on it.
fn regrading(ctx: &mut WriteCtx<'_>, org: Id, year: i32) -> Result<Id> {
    let (on, goods) = two_goods(ctx, org, year)?;
    let [(warehouse, short, short_qty, _), (_, over, over_qty, _)] = goods.as_slice() else {
        return Err(Error::business("на складі демо-даних менше двох товарів"));
    };
    let new = DocNew {
        doc_type: InventoryCount::CODE,
        org,
        date: on,
        based_on: None,
    };
    let mut c = ctx.call_method("doc.new", serde_json::to_value(new)?)?;
    let ch = InventoryCountHeader::F;
    object(&mut c["header"])?.write(ch.warehouse, *warehouse);
    let r = CountRow::F;
    let mut rows = Vec::new();
    for (item, actual) in [
        (*short, *short_qty - Qty::from_int(1)),
        (*over, *over_qty + Qty::from_int(1)),
    ] {
        let mut row = Row::new();
        row.write(r.item, item);
        row.write(r.actual_qty, actual);
        rows.push(Value::Object(row));
    }
    c["tables"][InventoryCountTables::F.goods.name()] = Value::Array(rows);
    let save = DocParams {
        doc: &c,
        post: Some(false),
    };
    let count = id_of(&ctx.call_method("doc.save", serde_json::to_value(save)?)?)?;
    let new = DocNew {
        doc_type: RegradingOffset::CODE,
        org,
        date: on,
        based_on: Some(count),
    };
    let mut d = ctx.call_method("doc.new", serde_json::to_value(new)?)?;
    let l = RegradingPair::F;
    let mut row = Row::new();
    row.write(l.shortage_item, *short);
    row.write(l.surplus_item, *over);
    row.write(l.qty, Qty::from_int(1));
    d["tables"][RegradingOffsetTables::F.pairs.name()] = Value::Array(vec![Value::Object(row)]);
    let save = DocParams {
        doc: &d,
        post: Some(false),
    };
    id_of(&ctx.call_method("doc.save", serde_json::to_value(save)?)?)
}
