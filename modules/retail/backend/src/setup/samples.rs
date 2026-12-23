//! The module's sample documents for the print samples (`ledgerd print-samples`, the server test
//! `every_print_form_prints_on_the_demo_year`): the demo year of a trading company has no shop. In
//! December of the demo year, the builder opens a shop of the demo company at sale prices on goods
//! of the main warehouse: the opening balance, a transfer from the warehouse, a price change, a
//! Z-report, a return to the warehouse and the year-end count with an offset of the regrading (a
//! draft), a shortage written off and a surplus taken in; and the online sales: a payment through a
//! payment agent and its crediting, and two parcels handed to a delivery service, one of them
//! handed to the buyer and the other returned. Every call goes through the RPC methods the clients
//! use (`catalog.save`, `doc.new`, `retail.inventory.fill`, `doc.save`), and the bodies are written
//! by their structs. The server runs the builder in a savepoint that it rolls back, so the demo
//! database is never changed. The catalog items the builder creates are marked «(зразок)».

use std::collections::BTreeMap;

use engine::cash::OrderKind;
use engine::core_catalogs::{
    ContractData, CounterpartyData, CounterpartyKind, ItemData, ItemKind, WarehouseData,
    WarehouseKind,
};
use engine::kinds::{BankAccount, CashDesk, Contract, Counterparty, Item, Warehouse};
use engine::prelude::*;
use engine::stock::register::StockRecord;
use engine::typed::{Body, Kind, NumForm, Ref, RegisterRecord, TypedRow};
use kernel::{Exact, GrossAmount, Rounding};
use rust_decimal_macros::dec;
use serde::Serialize;

use crate::documents::codes::{
    RETAIL_AGENT_PAYMENT, RETAIL_AGENT_SETTLEMENT, RETAIL_DELIVERY_HANDOVER,
    RETAIL_DELIVERY_REPORT, RETAIL_DELIVERY_RETURN, RETAIL_INVENTORY, RETAIL_OPENING,
    RETAIL_PRICE_SETTING, RETAIL_REGRADING_OFFSET, RETAIL_SALES_REPORT, RETAIL_SURPLUS,
    RETAIL_TRANSFER_IN, RETAIL_TRANSFER_OUT, RETAIL_WRITEOFF,
};
use crate::documents::fields::StoreField;
use crate::documents::retail_agent_payment::{
    AgentPaymentHeader, AgentPaymentLine, AgentPaymentTables,
};
use crate::documents::retail_agent_settlement::AgentSettlementHeader;
use crate::documents::retail_delivery_handover::{HandoverHeader, HandoverLine, HandoverTables};
use crate::documents::retail_delivery_report::{
    DeliveredParcel, DeliveryReportHeader, DeliveryReportTables,
};
use crate::documents::retail_inventory::{FILL_INVENTORY, InventoryLine, InventoryTables};
use crate::documents::retail_opening::{OpeningLine, RetailOpeningTables};
use crate::documents::retail_price_setting::{PriceSettingLine, PriceSettingTables};
use crate::documents::retail_regrading_offset::{OffsetPair, OffsetTables};
use crate::documents::retail_sales_report::{ZLineBase, ZReportHeader, ZReportTables};
use crate::documents::retail_surplus::SurplusTables;
use crate::documents::retail_transfer_in::{TransferInHeader, TransferInLine, TransferInTables};
use crate::documents::retail_transfer_out::{
    Target, TransferOutHeader, TransferOutLine, TransferOutTables,
};
use crate::documents::retail_writeoff::WriteoffTables;
use crate::model::catalogs::retail_store::{RetailStore, RetailStoreData};

/// Document types the builder covers.
const TYPES: &[&str] = &[
    RETAIL_OPENING,
    RETAIL_PRICE_SETTING,
    RETAIL_TRANSFER_IN,
    RETAIL_TRANSFER_OUT,
    RETAIL_SALES_REPORT,
    RETAIL_INVENTORY,
    RETAIL_REGRADING_OFFSET,
    RETAIL_WRITEOFF,
    RETAIL_SURPLUS,
    RETAIL_AGENT_PAYMENT,
    RETAIL_AGENT_SETTLEMENT,
    RETAIL_DELIVERY_HANDOVER,
    RETAIL_DELIVERY_REPORT,
    RETAIL_DELIVERY_RETURN,
];

/// The fiscal number of the sample ПРРО, fictitious.
const PRRO: &str = "4000123456";

/// Registers the builder of the samples.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.contribute::<print::samples::Samples>(print::samples::sample(TYPES, build));
}

/// The params of `catalog.list`.
#[derive(Serialize)]
struct CatalogList<'a> {
    #[serde(rename = "type")]
    catalog_type: &'a str,
    limit: u32,
}

/// The params of `catalog.save`: a new card.
#[derive(Serialize)]
struct CatalogSave<'a> {
    #[serde(rename = "type")]
    catalog_type: &'a str,
    item: NewItem<'a>,
}

/// The card of [`CatalogSave`]: its name and data.
#[derive(Serialize)]
struct NewItem<'a> {
    name: &'a str,
    data: Value,
}

/// A new document: of `doc.save` (with its header and tables) or of `doc.new` (without them,
/// maybe on the basis of another document).
#[derive(Serialize)]
struct NewDoc<'a> {
    #[serde(rename = "type")]
    doc_type: &'a str,
    org: Id,
    date: Date,
    #[serde(skip_serializing_if = "Option::is_none")]
    header: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    tables: Option<Value>,
    #[serde(rename = "basedOn", skip_serializing_if = "Option::is_none")]
    based_on: Option<Id>,
}

/// The params of `doc.save` and of a fill command (`post` is only for the save).
#[derive(Serialize)]
struct DocParams<'a, D: Serialize> {
    doc: &'a D,
    #[serde(skip_serializing_if = "Option::is_none")]
    post: Option<bool>,
}

fn id_of(v: &Value) -> Result<Id> {
    let id = v["id"]
        .as_str()
        .ok_or_else(|| Error::internal("зразок: метод не повернув id"))?;
    Id::parse(id).map_err(|_| Error::internal("зразок: метод не повернув id"))
}

/// The text of a JSON value (empty for `null`).
fn text_of(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        other @ (Value::Bool(_) | Value::Number(_) | Value::Array(_) | Value::Object(_)) => {
            other.to_string()
        }
    }
}

/// The object of a JSON value (a header, a row of a table) to write its fields.
fn object(v: &mut Value) -> Result<&mut Row> {
    v.as_object_mut()
        .ok_or_else(|| Error::internal("зразок: метод повернув неочікуваний документ"))
}

/// The first item of a catalog of the organization (or any, for an item without `org`).
fn first_of(ctx: &mut WriteCtx<'_>, catalog_type: &str, org: Id) -> Result<Option<Id>> {
    let params = CatalogList {
        catalog_type,
        limit: 1000,
    };
    let list = ctx.call_method("catalog.list", serde_json::to_value(params)?)?;
    let org = org.to_string();
    list["items"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|i| i["isGroup"] != true)
        .find(|i| i["data"]["org"].is_null() || text_of(&i["data"]["org"]) == org)
        .map(id_of)
        .transpose()
}

/// Creates a card of the catalog `K` (`catalog.save`); returns its id.
fn card<K: Kind>(ctx: &mut WriteCtx<'_>, name: &str, data: Body) -> Result<Id> {
    let params = CatalogSave {
        catalog_type: K::CODE,
        item: NewItem {
            name,
            data: data.into(),
        },
    };
    id_of(&ctx.call_method("catalog.save", serde_json::to_value(params)?)?)
}

/// Saves a document (`doc.save`), posted when `post`; returns its id.
fn save<D: Serialize>(ctx: &mut WriteCtx<'_>, doc: &D, post: bool) -> Result<Id> {
    let params = DocParams {
        doc,
        post: Some(post),
    };
    id_of(&ctx.call_method("doc.save", serde_json::to_value(params)?)?)
}

/// Posts a new document with its header and tables; returns its id.
fn post(
    ctx: &mut WriteCtx<'_>,
    doc_type: &str,
    (org, date): (Id, Date),
    header: Body,
    tables: Body,
) -> Result<Id> {
    let doc = NewDoc {
        doc_type,
        org,
        date,
        header: Some(header.into()),
        tables: Some(tables.into()),
        based_on: None,
    };
    save(ctx, &doc, true)
}

/// A new document from `doc.new` (on the basis of `based_on`, if any).
fn new_doc(
    ctx: &mut WriteCtx<'_>,
    doc_type: &str,
    (org, date): (Id, Date),
    based_on: Option<Id>,
) -> Result<Value> {
    let doc = NewDoc {
        doc_type,
        org,
        date,
        header: None,
        tables: None,
        based_on,
    };
    ctx.call_method("doc.new", serde_json::to_value(doc)?)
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

/// The card of an item: whether it is goods (`kind` empty or `GOODS`) and its default price.
fn item_card(ctx: &WriteCtx<'_>, item: Ref<Item>) -> Result<(bool, Option<Price>)> {
    let card = ctx.read().catalog_item_of(Item::CODE, &item.id())?;
    let f = ItemData::F;
    let goods = matches!(card.data.read(f.kind)?, None | Some(ItemKind::Goods));
    Ok((goods, card.data.read(f.default_price)?))
}

/// The commission of a sample act or count: up to three employee records of `org` working on `on`,
/// the first one being the chair (`engine::people::working_commission`); none if there are no
/// records.
fn commission(ctx: &WriteCtx<'_>, org: Id, on: Date) -> Result<Vec<Body>> {
    let f = engine::people::CommissionMember::F;
    Ok(
        engine::people::working_commission(&ctx.read(), &org, &[], None, on, 3)?
            .into_iter()
            .map(|m| {
                Body::new()
                    .set(f.employee, m.employee)
                    .set(f.chairman, m.chairman)
            })
            .collect(),
    )
}

/// A sale price rounded to kopecks, half away from zero.
fn kopecks(value: Exact) -> Price {
    Price::new(value.round(Rounding::Kopeck).decimal())
}

/// A shop of the demo company at sale prices: the opening balance, a transfer from the main
/// warehouse, a price change, a Z-report, a return to the warehouse and the year-end count
/// with a shortage written off and a surplus taken in.
fn build(ctx: &mut WriteCtx<'_>, org: Id, year: i32) -> Result<BTreeMap<&'static str, Id>> {
    let d = |day: u32| -> Result<Date> {
        Date::from_ymd_opt(year, 12, day).ok_or_else(|| Error::internal("зразок: некоректна дата"))
    };
    let mut goods = Vec::new();
    for row in goods_in_stock(ctx, org, d(1)?)? {
        if row.2 >= Qty::from_int(10) && item_card(ctx, row.1)?.0 {
            goods.push(row);
        }
    }
    let Some((warehouse, item, qty, amount)) = goods.first().cloned() else {
        return Err(Error::business(
            "у демо-даних на 01.12 немає товару на складі (потрібно щонайменше 10 одиниць)",
        ));
    };
    let unit_cost = amount
        .unit_price(qty)
        .ok_or_else(|| Error::internal("зразок: товар без кількості"))?;
    // The prices keep every digit of the cost and are rounded to kopecks only once.
    let base = match item_card(ctx, item)?.1 {
        Some(p) if p.is_positive() => p.decimal(),
        Some(_) | None => unit_cost.decimal() * dec!(1.5),
    };
    let price = kopecks(Exact::new(base * dec!(1.3)));
    let desk = first_of(ctx, CashDesk::CODE, org)?
        .ok_or_else(|| Error::business("у демо-даних немає каси"))?;
    let shop = card::<Warehouse>(
        ctx,
        "Склад магазину (зразок)",
        // The warehouse is not a catalog of an organization: no `org` (суворе введення, S1).
        Body::new().set(WarehouseData::F.kind, WarehouseKind::Retail),
    )?;
    let s = RetailStoreData::F;
    let store = card::<RetailStore>(
        ctx,
        "Магазин (зразок)",
        Body::new()
            .org(org)
            .set(s.warehouse, Ref::new(shop))
            .set(s.cash_desk, Ref::new(desk))
            .set(s.prro_fiscal_number, PRRO.to_string())
            .set(s.address, "м. Київ, вул. Прикладна, 1".to_string()),
    )?;
    let store: Ref<RetailStore> = Ref::new(store);
    let at_store = || Body::new().set(StoreField::F.store, store);
    let mut out = BTreeMap::new();

    let o = OpeningLine::F;
    let opening = Body::new()
        .set(o.item, item)
        .text(o.qty, Qty::from_int(50))
        .form(o.price, price, NumForm::Fixed(2))
        .set(o.cost, unit_cost * Qty::from_int(50));
    let tables = Body::new().table(RetailOpeningTables::F.goods, [opening]);
    let id = post(ctx, RETAIL_OPENING, (org, d(1)?), at_store(), tables)?;
    out.insert(RETAIL_OPENING, id);

    let header = Body::new()
        .set(TransferInHeader::F.warehouse_from, warehouse)
        .set(StoreField::F.store, store);
    let t = TransferInLine::F;
    let line = Body::new()
        .set(t.item, item)
        .text(t.qty, Qty::from_int(5))
        .form(t.price, price, NumForm::Fixed(2));
    let tables = Body::new().table(TransferInTables::F.goods, [line]);
    let id = post(ctx, RETAIL_TRANSFER_IN, (org, d(2)?), header, tables)?;
    out.insert(RETAIL_TRANSFER_IN, id);

    let new_price = kopecks(Exact::new(price.decimal() * dec!(1.1)));
    let header = at_store();
    let p = PriceSettingLine::F;
    let line = Body::new()
        .set(p.item, item)
        .form(p.new_price, new_price, NumForm::Fixed(2));
    let tables = Body::new()
        .table(PriceSettingTables::F.goods, [line])
        .table(
            PriceSettingTables::F.commission,
            commission(ctx, org, d(3)?)?,
        );
    let id = post(ctx, RETAIL_PRICE_SETTING, (org, d(3)?), header, tables)?;
    out.insert(RETAIL_PRICE_SETTING, id);

    let order = engine::cash::require_order_number(ctx, &org, OrderKind::Receipt, d(10)?)?;
    let sales = new_price * Qty::from_int(10);
    let z = ZReportHeader::F;
    let header = at_store()
        .set(z.prro_fiscal_number, PRRO.to_string())
        .set(z.z_fiscal_number, "1".to_string())
        .set(z.shift_number, 1)
        .set(z.sales_cash, sales)
        .set(z.cash_order_number, order);
    let l = ZLineBase::F;
    let line = Body::new()
        .set(l.item, item)
        .text(l.qty, Qty::from_int(10))
        .set(l.amount, GrossAmount::from_amount(sales));
    let tables = Body::new().table(ZReportTables::F.sales, [line]);
    let id = post(ctx, RETAIL_SALES_REPORT, (org, d(10)?), header, tables)?;
    out.insert(RETAIL_SALES_REPORT, id);

    let r = TransferOutHeader::F;
    let header = at_store()
        .set(r.target, Target::Warehouse)
        .set(r.warehouse_to, warehouse);
    let back = Body::new()
        .set(TransferOutLine::F.item, item)
        .text(TransferOutLine::F.qty, Qty::from_int(2));
    let tables = Body::new().table(TransferOutTables::F.goods, [back]);
    let id = post(ctx, RETAIL_TRANSFER_OUT, (org, d(11)?), header, tables)?;
    out.insert(RETAIL_TRANSFER_OUT, id);

    // The year-end count: one unit short of the book; one unit of another item found.
    let mut count = new_doc(ctx, RETAIL_INVENTORY, (org, d(31)?), None)?;
    let header = object(&mut count["header"])?;
    header.write_explicit(StoreField::F.store, store);
    let fill = DocParams {
        doc: &count,
        post: None,
    };
    let mut count = ctx.call_method(FILL_INVENTORY, serde_json::to_value(fill)?)?;
    let table = InventoryTables::F.goods.name();
    let i = InventoryLine::F;
    let mut rows = Vec::new();
    for row in count["tables"][table].as_array().into_iter().flatten() {
        let mut row = row
            .as_object()
            .cloned()
            .ok_or_else(|| Error::internal("зразок: некоректний рядок інвентаризації"))?;
        let book = row
            .read(i.qty_book)?
            .ok_or_else(|| Error::internal("зразок: рядок інвентаризації без залишку"))?;
        let actual = if row.read(i.item)? == Some(item) {
            book - Qty::from_int(1)
        } else {
            book
        };
        row.write_explicit(i.qty_actual, actual);
        rows.push(Value::Object(row));
    }
    let other = goods.iter().find(|g| g.1 != item).map(|g| g.1);
    if let Some(other) = other {
        let found = Body::new()
            .set(i.item, other)
            .text(i.qty_actual, Qty::from_int(1));
        rows.push(found.into());
    }
    count["tables"][table] = Value::Array(rows);
    count["tables"][InventoryTables::F.commission.name()] = Value::Array(
        commission(ctx, org, d(31)?)?
            .into_iter()
            .map(Value::from)
            .collect(),
    );
    let count = save(ctx, &count, false)?;
    out.insert(RETAIL_INVENTORY, count);
    // The count's regrading offset is saved as a draft: the goods of the demo year have no offset
    // group, and a posted offset would take the shortage and the surplus that the write-off and the
    // surplus below print.
    if let Some(other) = other {
        let mut offset = new_doc(ctx, RETAIL_REGRADING_OFFSET, (org, d(31)?), Some(count))?;
        let p = OffsetPair::F;
        let pair = Body::new()
            .set(p.shortage_item, item)
            .set(p.surplus_item, other)
            .text(p.qty, Qty::from_int(1));
        offset["tables"][OffsetTables::F.pairs.name()] = Value::Array(vec![pair.into()]);
        out.insert(RETAIL_REGRADING_OFFSET, save(ctx, &offset, false)?);
    }
    let by_count = [
        (RETAIL_WRITEOFF, WriteoffTables::F.goods.name()),
        (RETAIL_SURPLUS, SurplusTables::F.goods.name()),
    ];
    for (ty, goods) in by_count {
        let doc = new_doc(ctx, ty, (org, d(31)?), Some(count))?;
        if doc["tables"][goods]
            .as_array()
            .is_some_and(|g| !g.is_empty())
        {
            out.insert(ty, save(ctx, &doc, true)?);
        }
    }
    online(ctx, org, d, (warehouse, item, price), &mut out)?;
    Ok(out)
}

/// The documents of the online sales: a buyer's payment through a payment agent and its crediting
/// by the agent; a parcel handed to a delivery service, then handed to the buyer and reported, and
/// another one returned.
fn online(
    ctx: &mut WriteCtx<'_>,
    org: Id,
    d: impl Fn(u32) -> Result<Date>,
    (warehouse, item, price): (Ref<Warehouse>, Ref<Item>, Price),
    out: &mut BTreeMap<&'static str, Id>,
) -> Result<()> {
    let buyer = crate::model::nonpayer::nonpayer_id(&ctx.read())?
        .ok_or_else(|| Error::business("у демо-даних немає контрагента «Неплатник»"))?;
    // The demo company of the samples has no shop, so the builder ensures the contract «Роздрібна
    // торгівля» of «Неплатник», which otherwise comes with an organization that the wizard marks as
    // a retailer.
    crate::model::nonpayer::ensure_contract(ctx, &org)?;
    let buyer_contract = crate::model::nonpayer::retail_contract(&ctx.read(), &org)?
        .ok_or_else(|| Error::business("у демо-даних немає договору «Роздрібна торгівля»"))?;
    let (buyer, buyer_contract): (Ref<Counterparty>, Ref<Contract>) =
        (Ref::new(buyer), Ref::new(buyer_contract));
    // A hryvnia account of the demo company: the agent credits hryvnias.
    let mut bank = None;
    for b in ctx.read().catalog_items(BankAccount::CODE, Some(&org))? {
        let holder = engine::cash::Holder::load(
            &ctx.read(),
            engine::cash::HolderKind::Bank,
            &org,
            engine::cash::HolderRef::new(b.id),
        )?;
        if holder.currency == kernel::Currency::UAH.as_str() && !b.deletion_mark {
            bank = Some(b.id);
            break;
        }
    }
    let bank =
        bank.ok_or_else(|| Error::business("у демо-даних немає гривневого банківського рахунку"))?;
    let c = CounterpartyData::F;
    let k = ContractData::F;
    let party = |ctx: &mut WriteCtx<'_>,
                 name: &str,
                 contract: &str,
                 edrpou: &str|
     -> Result<(Ref<Counterparty>, Ref<Contract>)> {
        let cp = card::<Counterparty>(
            ctx,
            name,
            Body::new()
                .set(c.kind, CounterpartyKind::Legal)
                .set(c.edrpou, edrpou.to_string()),
        )?;
        let ct = card::<Contract>(
            ctx,
            contract,
            Body::new()
                .org(org)
                .set(k.counterparty, Ref::<Counterparty>::new(cp))
                .set(
                    k.kind,
                    engine::core_catalogs::CONTRACT_KIND_OTHER.to_string(),
                ),
        )?;
        Ok((Ref::new(cp), Ref::new(ct)))
    };
    // The agent: the payment of an order and its crediting less the fee.
    let (agent, agent_contract) = party(
        ctx,
        "ТОВ «ПейСервіс» (зразок)",
        "Договір про прийом платежів (зразок)",
        "42000084",
    )?;
    let ah = AgentPaymentHeader::F;
    let header = Body::new()
        .set(ah.agent, agent)
        .set(ah.agent_contract, agent_contract);
    let al = AgentPaymentLine::F;
    let row = Body::new()
        .set(al.counterparty, buyer)
        .set(al.contract, buyer_contract)
        .set(al.order, "1001".to_string())
        .set(al.amount, price * Qty::from_int(2));
    let tables = Body::new().table(AgentPaymentTables::F.buyer_payments, [row]);
    let payment = post(ctx, RETAIL_AGENT_PAYMENT, (org, d(12)?), header, tables)?;
    out.insert(RETAIL_AGENT_PAYMENT, payment);
    let mut settlement = new_doc(ctx, RETAIL_AGENT_SETTLEMENT, (org, d(13)?), Some(payment))?;
    let sh = AgentSettlementHeader::F;
    let header = object(&mut settlement["header"])?;
    header.write_explicit(sh.bank_account, Ref::<BankAccount>::new(bank));
    header.write_explicit(
        sh.withheld_fee,
        kopecks(Exact::new(price.decimal() * dec!(0.05))) * Qty::from_int(1),
    );
    out.insert(RETAIL_AGENT_SETTLEMENT, save(ctx, &settlement, true)?);

    // The delivery service: two parcels handed over, one handed to the buyer, one returned.
    let (carrier, delivery_service_contract) = party(
        ctx,
        "ТОВ «Швидка Доставка» (зразок)",
        "Договір про доставку і накладений платіж (зразок)",
        "42000090",
    )?;
    let transit = card::<Warehouse>(
        ctx,
        "Товари у службі доставки (зразок)",
        Body::new().set(WarehouseData::F.kind, WarehouseKind::Wholesale),
    )?;
    let hh = HandoverHeader::F;
    let hl = HandoverLine::F;
    let mut handovers = Vec::new();
    for tracking_number in ["20450000000001", "20450000000002"] {
        let header = Body::new()
            .set(hh.counterparty, buyer)
            .set(hh.contract, buyer_contract)
            .set(hh.delivery_service, carrier)
            .set(hh.delivery_service_contract, delivery_service_contract)
            .set(hh.warehouse, warehouse)
            .set(hh.delivery_warehouse, Ref::<Warehouse>::new(transit))
            .set(hh.tracking_number, tracking_number.to_string());
        let line = Body::new()
            .set(hl.item, item)
            .text(hl.qty, Qty::from_int(1))
            .form(hl.price, price, NumForm::Fixed(2));
        let tables = Body::new().table(HandoverTables::F.goods, [line]);
        handovers.push(post(
            ctx,
            RETAIL_DELIVERY_HANDOVER,
            (org, d(14)?),
            header,
            tables,
        )?);
    }
    out.insert(RETAIL_DELIVERY_HANDOVER, handovers[0]);
    let rh = DeliveryReportHeader::F;
    let header = Body::new()
        .set(rh.delivery_service, carrier)
        .set(rh.delivery_service_contract, delivery_service_contract);
    let parcel = Body::new().set(
        DeliveredParcel::F.handover,
        engine::typed::Link::<
            engine::links::Executes,
            crate::documents::retail_delivery_handover::RetailDeliveryHandover,
        >::new(handovers[0]),
    );
    let tables = Body::new().table(DeliveryReportTables::F.parcels, [parcel]);
    out.insert(
        RETAIL_DELIVERY_REPORT,
        post(ctx, RETAIL_DELIVERY_REPORT, (org, d(16)?), header, tables)?,
    );
    let ret = new_doc(
        ctx,
        RETAIL_DELIVERY_RETURN,
        (org, d(17)?),
        Some(handovers[1]),
    )?;
    out.insert(RETAIL_DELIVERY_RETURN, save(ctx, &ret, true)?);
    Ok(())
}
