//! The module's part of the demo template `demo_trade_retail` (`engine::demo`): the wholesale year
//! of «Приклад Трейд» plus a store «Кава і чай» kept at sale prices. The timeline is in
//! `mod-demo/src/templates/trade.rs`.
//!
//! The goods of the shop are bought for it (by the trade part), so the FIFO layers of the wholesale
//! goods (and every number of the trading year) stay as they are; the shop only adds its own
//! amounts:
//!
//! * 5 November: «Солодкий світ» supplies ground coffee, 200 pcs × 45.00 with VAT (37.50 net,
//!   7 500.00 + VAT 1 500.00); 6 November: the transfer to the shop at 50.00, Дт 282 Кт 281
//!   7 500.00, Дт 282 Кт 285 2 500.00 (the opening state of RTL-1: 282 = 10 000.00, 285 =
//!   2 500.00);
//! * 2 December: green tea, 100 pcs × 78.00 with VAT (65.00 net, 6 500.00 + VAT 1 300.00); 3
//!   December: the transfer at 100.00, Дт 282 Кт 281 6 500.00, Дт 282 Кт 285 3 500.00;
//! * 10 December: the Z-report, tea 70 × 100.00, coffee 100 × 50.00; cash 7 200.00, card 4 800.00;
//!   the daily tax invoice of type 11 on «Неплатник» (база 10 000.00, ПДВ 2 000.00);
//! * 11 December: acquiring, Дт 311 Кт 333 4 728.00, Дт 92 Кт 333 72.00 (1.5 %); the cash
//!   collection Дт 333 Кт 301 7 000.00; 12 December: Дт 311 Кт 333 7 000.00 (the cash part);
//! * 31 December: `retail.markup`, K = 6 000 / 20 000 = 30 %, the markup of the goods sold 3 600.00
//!   (tea 2 100.00, coffee 1 500.00).
//!
//! Both purchases are paid on the 26th «на підставі» their receipts, and their tax invoices are
//! registered on the 28th with the others. Norms: П(С)БО 9 п. 22 (average markup), Інструкція 291
//! (282, 285, 333), ПКУ п. 201.4, 201.10 (type 11 tax invoice, «Неплатник»).
//!
//! The shop's November and December are one-off events of the story year (`demo.once`): in the
//! later years of a volume database, the story's shop keeps its goods and the volume shops trade.
//!
//! **The volume layer**: three shops of the volume layer open on 1 November of the story year next
//! to the story's one and trade up to the cutoff, the current year included:
//!
//! * setup ([`volume_shops`]): per shop, a warehouse, a cash desk and a store with its ПРРО, and
//!   the assortment of each (about 70 % of the volume goods `vol.items`) at a retail price of the
//!   wholesale price × 1.25 with VAT;
//! * every day ([`volume_day`]): the transfers from the main warehouse (`wh.main`, at most 30 % of
//!   what it holds, so the wholesale keeps its stock; about two a week per shop) that top an item
//!   up to two to four packs, with the retail prices raised by 6 % every January (the transfer
//!   revalues the goods on hand, `autoRevalueOnReceipt`); a Z-report per shop from Monday to
//!   Saturday (about 26 a month at the full scale) selling what the shop has at its accounting
//!   price rounded to ten kopecks, 30–70 % of it by card in steps of ten (so the payment shares of
//!   every line are whole kopecks: the posting allocates the cash and the card parts to the lines
//!   separately, and a kopeck of rounding between them breaks `retail.sales_match_ledger`), and the
//!   shift numbers of a ПРРО without gaps (`retail.z_complete`).
//!
//! Every Z-report is published for the cash part in the session list `vol.retail_sales` (rows
//! [`ZReport`] of `engine::demo::vol`): the card part goes to 333 and waits for the acquiring, and
//! the cash part stays in the shop's desk until it is collected. Without the cash part the money
//! stays there (`retail.transit_check`, `cash.desk_limit` warn about it).

use chrono::{Datelike, Weekday};
use engine::cash::CashDeskData;
use engine::core_catalogs::{
    ItemData, ItemKind, OrganizationData, Unit, WarehouseData, WarehouseKind,
};
use engine::demo::generators::{addresses, calendar};
use engine::demo::vol::{VolItem, ZReport};
use engine::demo::{Demo, DemoPart, id_of};
use engine::kinds::{CashDesk, Employee, Item, Organization, Warehouse};
use engine::prelude::*;
use engine::typed::{Body, Kind, Ref};
use engine::vat::VatRate;
use kernel::{Address, GrossAmount};
use rust_decimal::prelude::ToPrimitive;
use serde::{Deserialize, Serialize};

use crate::documents::fields::StoreField;
use crate::documents::retail_sales_report::{
    RetailSalesReport, TaxLine, ZLineBase, ZReportHeader as Zh, ZReportTables,
};
use crate::documents::retail_transfer_in::{
    RetailTransferIn, TransferInHeader, TransferInLine, TransferInTables,
};
use crate::model::catalogs::retail_store::{RetailStore, RetailStoreData};
use crate::queries::stock::stock_balances;

const T: &str = "demo_trade_retail";

/// Name of the shop.
pub const STORE_NAME: &str = "Магазин «Кава і чай»";
/// Fiscal number of the shop's software cash register (ПРРО), fictitious.
pub const PRRO: &str = "4000123456";
/// The cash limit of the shop's desk, UAH.
const STORE_DESK_LIMIT: i64 = 10_000;

/// The params of `catalog.get`.
#[derive(Serialize)]
struct CatalogGet {
    #[serde(rename = "type")]
    catalog_type: &'static str,
    id: Id,
}

/// The params of `catalog.save` of a stored card.
#[derive(Serialize)]
struct CatalogSave<'a> {
    #[serde(rename = "type")]
    catalog_type: &'static str,
    item: SavedItem<'a>,
}

/// The card of [`CatalogSave`].
#[derive(Serialize)]
struct SavedItem<'a> {
    id: Id,
    name: &'a Value,
    data: Value,
}

/// The JSON of RPC params.
fn params(p: impl Serialize) -> Result<Value> {
    Ok(serde_json::to_value(p)?)
}

/// The demo person for the module's own role «Бухгалтер роздробу» (`engine::demo::people`): the
/// people for the roles of the core come from `mod-demo`, and the person for a module's role comes
/// from the module that owns it, so `mod-demo` names no code of a module's role. Password `demo`.
pub const PEOPLE: &[engine::demo::DemoPerson] = &[engine::demo::DemoPerson::own(
    "Вікторія Шевчук",
    "Бухгалтер роздробу",
    &crate::sections::ACCOUNTANT,
)];

fn people(demo: &mut Demo<'_, '_>) -> Result<()> {
    demo.people(PEOPLE)
}

pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.demo(DemoPart::setup(T, 110, "Магазин «Кава і чай»", shop))
        .demo(DemoPart::setup(
            T,
            991,
            "Демо-людина ролі «Бухгалтер роздробу» (пароль demo)",
            people,
        ))
        .demo(
            DemoPart::setup(
                T,
                115,
                "Обсяг: три магазини, їхні каси, ПРРО й асортимент",
                volume_shops,
            )
            .volume(),
        )
        .demo(DemoPart::day(
            T,
            260,
            "Обсяг: передачі в магазини, Z-звіти магазинів",
            volume_day,
        ))
        .demo(
            DemoPart::month(T, 150, "Передача в магазин, Z-звіт", transfers_and_sales).multi_year(),
        );
}

/// Marks the organization as keeping a retail shop (the «Роздріб» sections) and creates the shop's
/// warehouse, cash desk, store and goods. Roles: `shop.store`, `shop.desk`, `shop.coffee` (ground
/// coffee, transferred in November, RTL-1 goods «Б»), `shop.tea` (green tea, transferred in
/// December, RTL-1 goods «А»).
fn shop(demo: &mut Demo<'_, '_>) -> Result<()> {
    let org = demo.org;
    let get = CatalogGet {
        catalog_type: Organization::CODE,
        id: org,
    };
    let mut card = demo.call("catalog.get", params(get)?)?;
    let data = if let Value::Object(row) = card["data"].take() {
        Body::from_row(row)
    } else {
        Body::new()
    };
    let save = CatalogSave {
        catalog_type: Organization::CODE,
        item: SavedItem {
            id: org,
            name: &card["name"],
            data: data.set(OrganizationData::F.has_retail, true).into(),
        },
    };
    demo.call("catalog.save", params(save)?)?;
    let pcs = demo.by_code(Unit::CODE, "pcs")?;
    let goods = |uktzed: &str, sku: &str| {
        let f = ItemData::F;
        Body::new()
            .set(f.kind, ItemKind::Goods)
            .set(f.unit, Ref::new(pcs))
            .set(f.uktzed, uktzed.to_string())
            .set(f.vat_rate, VatRate::Twenty)
            .set(f.sku, sku.to_string())
            .into()
    };
    let coffee = demo.catalog(
        Item::CODE,
        "Кава мелена, пачка 250 г",
        goods("0901210000", "COF-250"),
    )?;
    demo.set_ref("shop.coffee", coffee);
    let tea = demo.catalog(
        Item::CODE,
        "Чай зелений, 100 пакетиків",
        goods("0902100090", "TEA-G100"),
    )?;
    demo.set_ref("shop.tea", tea);
    let wh = Body::new()
        .set(WarehouseData::F.kind, WarehouseKind::Retail)
        .set(
            WarehouseData::F.address,
            Address::from_text("м. Київ, вул. Хорива, 4"),
        );
    let warehouse = demo.catalog(Warehouse::CODE, "Склад магазину «Кава і чай»", wh.into())?;
    // The cashier is the person of the employee record of the shop manager (a reference, not a
    // text).
    let manager: Ref<Employee> = Ref::new(demo.r("employee.manager")?);
    let cashier = engine::people::person_of_record(&demo.ctx.read(), manager)?
        .ok_or_else(|| Error::business("демо: картка керівника магазину без фізичної особи"))?;
    // The limit as the template writes it: `catalog.save` keeps the text of a card's amount.
    let desk_card = Body::new()
        .org(org)
        .text(CashDeskData::F.limit, Amount::from_int(STORE_DESK_LIMIT))
        .set(CashDeskData::F.cashier, cashier);
    let desk = demo.catalog(
        CashDesk::CODE,
        "Каса магазину «Кава і чай»",
        desk_card.into(),
    )?;
    demo.set_ref("shop.desk", desk);
    let s = RetailStoreData::F;
    let store_card = Body::new()
        .org(org)
        .set(s.warehouse, Ref::new(warehouse))
        .set(s.cash_desk, Ref::new(desk))
        .set(s.prro_fiscal_number, PRRO.to_string())
        .set(s.responsible, Ref::new(demo.r("employee.manager")?))
        .set(s.address, "04071, м. Київ, вул. Хорива, 4".to_string());
    let store = demo.catalog(RetailStore::CODE, STORE_NAME, store_card.into())?;
    demo.set_ref("shop.store", store);
    Ok(())
}

/// «Передача в магазин» at the sale price (Дт 282 Кт 281 at cost, Дт 282 Кт 285 the markup).
fn transfer(demo: &mut Demo<'_, '_>, day: u32, item: &str, qty: i64, price: i64) -> Result<()> {
    let date = demo.day(day)?;
    let header = transfer_header(
        Ref::new(demo.r("wh.main")?),
        Ref::new(demo.r("shop.store")?),
    );
    let line = transfer_line(demo.r(item)?, Qty::from_int(qty), Price::from_int(price));
    let tables = Body::new().table(TransferInTables::F.goods, [line]);
    demo.post(RetailTransferIn::CODE, date, header.into(), tables.into())?;
    Ok(())
}

/// The header of «Передача в магазин»: from the warehouse into the store.
fn transfer_header(from: Ref<Warehouse>, store: Ref<RetailStore>) -> Body {
    Body::new()
        .set(TransferInHeader::F.warehouse_from, from)
        .set(StoreField::F.store, store)
}

/// A row of «Передача в магазин»: the item, the quantity and the sale price.
fn transfer_line(item: Id, qty: Qty, price: Price) -> Body {
    Body::new()
        .set(TransferInLine::F.item, Ref::new(item))
        .set(TransferInLine::F.qty, qty)
        .set(TransferInLine::F.price, price)
}

/// A tax group of a Z-report: the rate, the sales with VAT and their VAT.
fn tax_line(rate: VatRate, gross: Amount, vat: Amount) -> Body {
    Body::new()
        .set(TaxLine::F.rate, rate)
        .set(TaxLine::F.sales_gross, GrossAmount::from_amount(gross))
        .set(TaxLine::F.sales_vat, vat)
}

/// A sale of a Z-report: the item, the quantity and the revenue with VAT.
fn sale_line(item: Id, qty: Qty, amount: Amount) -> Body {
    Body::new()
        .set(ZLineBase::F.item, Ref::new(item))
        .set(ZLineBase::F.qty, qty)
        .set(ZLineBase::F.amount, GrossAmount::from_amount(amount))
}

/// November: the coffee transferred; December: the tea transferred and the Z-report of the 10th
/// with the cash and card payments.
fn transfers_and_sales(demo: &mut Demo<'_, '_>) -> Result<()> {
    match demo.month {
        11 if demo.once(11) => transfer(demo, 6, "shop.coffee", 200, 50),
        12 if demo.once(12) => {
            transfer(demo, 3, "shop.tea", 100, 100)?;
            let date = demo.day(10)?;
            let header = Body::new()
                .set(StoreField::F.store, Ref::new(demo.r("shop.store")?))
                .set(Zh::F.prro_fiscal_number, PRRO.to_string())
                .set(Zh::F.z_fiscal_number, "1210".to_string())
                .set(Zh::F.sales_cash, Amount::from_int(7200))
                .set(Zh::F.sales_card, Amount::from_int(4800));
            let int = Amount::from_int;
            let tables = Body::new()
                .table(
                    ZReportTables::F.taxes,
                    [tax_line(VatRate::Twenty, int(12000), int(2000))],
                )
                .table(
                    ZReportTables::F.sales,
                    [
                        sale_line(demo.r("shop.tea")?, Qty::from_int(70), int(7000)),
                        sale_line(demo.r("shop.coffee")?, Qty::from_int(100), int(5000)),
                    ],
                );
            demo.post(RetailSalesReport::CODE, date, header.into(), tables.into())?;
            Ok(())
        }
        _ => Ok(()),
    }
}

// ---- the volume layer ------------------------------------------------------------------------

/// The volume shops in the session (written by the setup, read and updated every day).
const SHOPS: &str = "retail.vol.shops";
/// The number of volume shops.
const SHOP_COUNT: u32 = 3;
/// Z-reports a month of a shop at the full scale: Monday to Saturday.
const Z_PER_MONTH: u32 = 26;
/// Transfers into a shop a month at the full scale: about two a week.
const TRANSFERS_PER_MONTH: u32 = 8;
/// The share of the volume goods a shop sells, ‰.
const ASSORTMENT: u32 = 700;
/// The retail markup on the wholesale price, ‰ (the retail price = the wholesale price ×
/// 1.25 with VAT).
const RETAIL_MARKUP: u32 = 250;
/// The yearly raise of the retail prices every January, ‰.
const YEARLY_RAISE: u32 = 60;
/// The largest share of the main warehouse's stock that a transfer takes, ‰.
const TRANSFER_SHARE: u32 = 300;
/// The cash limit of a shop's desk, UAH (the enterprise sets it itself, Положення НБУ № 148
/// п. 14).
const DESK_LIMIT: i64 = 15_000;
/// The first ПРРО fiscal number of the volume shops (fictitious).
const PRRO_FIRST: u64 = 4_000_900_001;
/// The names of the volume shops (fictitious).
const SHOP_NAMES: [&str; 3] = [
    "Магазин «Смачна комора» № 1",
    "Магазин «Смачна комора» № 2",
    "Магазин «Смачна комора» № 3",
];

/// A volume shop.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Shop {
    store: Id,
    warehouse: Id,
    desk: Id,
    prro: String,
    opened: Date,
    items: Vec<ShopItem>,
    /// The number of the last shift closed by a Z-report.
    shift: u32,
}

/// An item of a shop's assortment.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ShopItem {
    item: Id,
    /// The retail price with VAT in the story year.
    price: Price,
    /// The VAT rate of the card.
    rate: String,
    pack: Qty,
}

/// `value × per_mille / 1000`.
fn per_mille(value: Decimal, per_mille: u32) -> Decimal {
    value * Decimal::from(per_mille) / Decimal::from(1000)
}

/// A price rounded to ten kopecks.
fn to_tens(value: Decimal) -> Price {
    Price::new(
        (value * Decimal::from(10)).round_dp_with_strategy(0, kernel::ROUNDING) / Decimal::from(10),
    )
}

/// The volume shops: a warehouse, a cash desk and a store per shop, and the assortment of each (see
/// the module documentation). Does nothing without volume goods or the main warehouse.
fn volume_shops(demo: &mut Demo<'_, '_>) -> Result<()> {
    let goods: Vec<VolItem> = demo.vol()?;
    if goods.is_empty() || demo.find_ref("wh.main").is_none() {
        return Ok(());
    }
    let org = demo.org;
    let rates = engine::vat::VatRates::on(&demo.ctx.read(), demo.today_of_run())?;
    let mut items = Vec::new();
    for g in &goods {
        let card = demo.ctx.catalog_item_of(Item::CODE, &g.item)?;
        let data = card.data_draft::<ItemData>().strict()?;
        if data.kind != Some(ItemKind::Goods) || !g.price.is_positive() {
            continue;
        }
        // The rate of the card, the basic one for a card without it (`engine::vat::item_rate`).
        let rate = engine::vat::item_rate(&card, &rates)?.code().to_string();
        let gross = g.price.decimal() + engine::vat::on_net(&rates, g.price, &rate).decimal();
        items.push(ShopItem {
            item: g.item,
            price: to_tens(per_mille(gross, 1000 + RETAIL_MARKUP)),
            rate,
            pack: if g.pack.is_positive() {
                g.pack
            } else {
                Qty::from_int(1)
            },
        });
    }
    if items.is_empty() {
        return Ok(());
    }
    let mut rng = demo.rng("retail.shops");
    let opened = demo.date(11, 1)?;
    let mut shops = Vec::new();
    for (n, name) in (0..SHOP_COUNT).zip(SHOP_NAMES) {
        let address = addresses::address(&mut rng).text();
        // «Склад магазину «Смачна комора» № 1»: the word «Магазин» of the name is said already
        let place = match name.strip_prefix("Магазин ") {
            Some(place) => place,
            None => name,
        };
        let wh = Body::new()
            .set(WarehouseData::F.kind, WarehouseKind::Retail)
            .set(
                WarehouseData::F.address,
                Address::from_text(address.clone()),
            );
        let warehouse = demo.catalog(
            Warehouse::CODE,
            &format!("Склад магазину {place}"),
            wh.into(),
        )?;
        let desk_card = Body::new()
            .org(org)
            .text(CashDeskData::F.limit, Amount::from_int(DESK_LIMIT));
        let desk = demo.catalog(
            CashDesk::CODE,
            &format!("Каса магазину {place}"),
            desk_card.into(),
        )?;
        let prro = (PRRO_FIRST + u64::from(n)).to_string();
        let s = RetailStoreData::F;
        let store_card = Body::new()
            .org(org)
            .set(s.warehouse, Ref::new(warehouse))
            .set(s.cash_desk, Ref::new(desk))
            .set(s.prro_fiscal_number, prro.clone())
            .set(s.address, address);
        let store = demo.catalog(RetailStore::CODE, name, store_card.into())?;
        let mut own: Vec<ShopItem> = items
            .iter()
            .filter(|_| rng.chance(ASSORTMENT))
            .cloned()
            .collect();
        if own.is_empty() {
            own.push(items[rng.index(items.len())].clone());
        }
        shops.push(Shop {
            store,
            warehouse,
            desk,
            prro,
            opened,
            items: own,
            shift: 0,
        });
    }
    demo.put(SHOPS, &shops)
}

/// Monday to Saturday weigh 1 000, Sunday nothing.
fn trading(date: Date) -> u32 {
    if date.weekday() == Weekday::Sun {
        0
    } else {
        1000
    }
}

/// The retail price of an item in the year of `date`: raised by [`YEARLY_RAISE`] every January
/// after the story year.
fn price_in(demo: &Demo<'_, '_>, item: &ShopItem, date: Date) -> Price {
    // saturate: demo database: a date before the story year has no indexation
    let years = u32::try_from(date.year() - demo.story_year()).unwrap_or(0);
    let mut p = item.price.decimal();
    for _ in 0..years {
        p = per_mille(p, 1000 + YEARLY_RAISE);
    }
    to_tens(p)
}

/// The volume shops of a day: the transfers, then the Z-reports (see the module documentation).
fn volume_day(demo: &mut Demo<'_, '_>) -> Result<()> {
    let Some(shops) = demo.get(SHOPS).cloned() else {
        return Ok(());
    };
    let mut shops: Vec<Shop> = serde_json::from_value(shops)
        .map_err(|e| Error::internal(format!("демо-шаблон {T}: магазини обсягу: {e}")))?;
    let today = demo.today_of_run();
    let transfers = calendar::spread(
        demo.scaled(TRANSFERS_PER_MONTH),
        today,
        calendar::weekdays_only,
    );
    let reports = calendar::spread(demo.scaled(Z_PER_MONTH), today, trading);
    for (n, shop) in shops.iter_mut().enumerate() {
        if today < shop.opened {
            continue;
        }
        if transfers > 0 || today == shop.opened {
            transfer_to_shop(demo, shop, n, today)?;
        }
        if reports > 0 && today > shop.opened {
            z_report(demo, shop, n, today)?;
        }
    }
    demo.put(SHOPS, &shops)
}

/// A transfer from the main warehouse into a shop: it tops up every item of the assortment to two
/// to four packs and takes at most [`TRANSFER_SHARE`] of the main warehouse's stock of the item.
fn transfer_to_shop(demo: &mut Demo<'_, '_>, shop: &Shop, n: usize, today: Date) -> Result<()> {
    let main = demo.r("wh.main")?;
    let mut rng = demo.rng(&format!("retail.transfer.{n}"));
    let balances = stock_balances(
        &demo.ctx.read(),
        &demo.org,
        engine::typed::Ref::new(shop.warehouse),
        MomentBound::end_of_day(today),
    )?;
    let mut rows = Vec::new();
    for item in &shop.items {
        let have = balances
            .get(&Some(engine::typed::Ref::new(item.item)))
            // saturate: demo database: an item with no stock has zero
            .map_or(Decimal::ZERO, |b| b.qty.decimal());
        let target = item.pack.decimal() * Decimal::from(rng.range_u32(2, 4));
        let need = (target - have).floor();
        if need <= Decimal::ZERO {
            continue;
        }
        let spare = per_mille(
            demo.stock_on_hand(
                engine::typed::Ref::new(main),
                engine::typed::Ref::new(item.item),
            )?
            .decimal(),
            TRANSFER_SHARE,
        )
        .floor();
        let qty = need.min(spare);
        if qty <= Decimal::ZERO {
            continue;
        }
        rows.push(transfer_line(
            item.item,
            Qty::new(qty),
            price_in(demo, item, today),
        ));
    }
    if rows.is_empty() {
        return Ok(());
    }
    let tables = Body::new().table(TransferInTables::F.goods, rows);
    demo.post(
        RetailTransferIn::CODE,
        today,
        transfer_header(Ref::new(main), Ref::new(shop.store)).into(),
        tables.into(),
    )?;
    Ok(())
}

/// The Z-report of a shop's day: four to twelve of the items it has, one to six units each, at
/// their accounting price (to ten kopecks), with the share of the card in tens of per cent; the
/// shift numbers follow one another.
fn z_report(demo: &mut Demo<'_, '_>, shop: &mut Shop, n: usize, today: Date) -> Result<()> {
    let mut rng = demo.rng(&format!("retail.z.{n}"));
    let balances = stock_balances(
        &demo.ctx.read(),
        &demo.org,
        engine::typed::Ref::new(shop.warehouse),
        MomentBound::end_of_day(today),
    )?;
    let mut on_hand: Vec<(&ShopItem, Decimal, Price)> = shop
        .items
        .iter()
        .filter_map(|i| {
            let b = balances.get(&Some(engine::typed::Ref::new(i.item)))?;
            let price = b.price()?;
            let units = b.qty.decimal().floor();
            (units >= Decimal::ONE).then_some((i, units, price))
        })
        .collect();
    if on_hand.is_empty() {
        return Ok(());
    }
    rng.shuffle(&mut on_hand);
    on_hand.truncate(usize::try_from(rng.range_u32(4, 12)).map_err(Error::internal)?);
    let mut goods = Vec::new();
    let mut taxes: Vec<(String, Amount, Amount)> = Vec::new();
    let mut gross = Amount::ZERO;
    for (item, units, price) in on_hand {
        // saturate: demo database: at most 6 units, which always fits i64
        let max = units.min(Decimal::from(6)).to_i64().unwrap_or(1);
        let qty = Qty::from_int(rng.range(1, max));
        let amount = Amount::new(to_tens((price * qty).decimal()).decimal());
        goods.push(sale_line(item.item, qty, amount));
        gross += amount;
        match taxes.iter_mut().find(|t| t.0 == item.rate) {
            Some(t) => t.1 += amount,
            None => taxes.push((item.rate.clone(), amount, Amount::ZERO)),
        }
    }
    let rates = engine::vat::VatRates::on(&demo.ctx.read(), today)?;
    for t in &mut taxes {
        t.2 = engine::vat::in_gross(&rates, t.1, &t.0);
    }
    let card = Amount::new(per_mille(gross.decimal(), rng.range_u32(3, 7) * 100));
    let cash = gross - card;
    shop.shift += 1;
    let day = today.format("%Y-%m-%d");
    let header = Body::new()
        .set(StoreField::F.store, Ref::new(shop.store))
        .set(Zh::F.prro_fiscal_number, shop.prro.clone())
        .set(Zh::F.z_fiscal_number, shop.shift.to_string())
        .set(Zh::F.shift_number, i64::from(shop.shift))
        .set(Zh::F.shift_opened_at, format!("{day}T08:00"))
        .set(Zh::F.shift_closed_at, format!("{day}T21:00"))
        .set(Zh::F.sales_cash, cash)
        .set(Zh::F.sales_card, card);
    let mut tax_rows = Vec::new();
    for (rate, g, v) in &taxes {
        let rate = VatRate::parse(rate).ok_or_else(|| {
            Error::internal(format!(
                "демо-шаблон {T}: ставка ПДВ «{rate}» картки товару"
            ))
        })?;
        tax_rows.push(tax_line(rate, *g, *v));
    }
    let tables = Body::new()
        .table(ZReportTables::F.taxes, tax_rows)
        .table(ZReportTables::F.sales, goods);
    let report = demo.post(RetailSalesReport::CODE, today, header.into(), tables.into())?;
    demo.vol_push(&ZReport {
        doc: id_of(&report)?,
        date: today,
        store: shop.store,
        desk: shop.desk,
        cash,
        card,
    })
}
