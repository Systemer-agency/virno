//! Sample documents of the module for the print samples (`ledgerd print-samples`, the server test
//! `every_print_form_prints_on_the_demo_year`).
//!
//! The demo year has no vehicles. The builder adds, in December of the demo year, a fuel store with
//! diesel and petrol, a car and a truck with their tanks, a norm order, a waybill of each vehicle
//! (the truck one above the norm) and the write-off act of the month. Catalog items get the suffix
//! «(зразок)»; the server runs the builder in a savepoint it rolls back. Every call goes through
//! the RPC methods the clients use; the cards and the documents are written through their
//! structures.

use std::collections::BTreeMap;

use engine::acc;
use engine::core_catalogs::{
    IncomeItem, ItemData, ItemKind, Unit, VehicleData, VehicleFuel, VehicleType, WarehouseData,
    WarehouseKind,
};
use engine::core_docs::{EntryLine, ManualOperation, ManualOperationTables};
use engine::kinds::{Employee, ExpenseItem, Item, Warehouse};
use engine::prelude::*;
use engine::typed::{Account, FieldSet, Kind, Link, Ref, SubcontoValue, Tables, TypedRow};
use kernel::{Month, Percent, Year};
use rust_decimal_macros::dec;
use serde::Serialize;

use crate::documents::fuel_norm_order::{CoefficientLine, NormLine, NormOrderHeader};
use crate::documents::fuel_writeoff_act::{ActHeader, ActLine, ActTables};
use crate::documents::waybill::{RefuelLine, RouteLine, WaybillHeader};
use crate::documents::{fuel_norm_order as norm_order, fuel_writeoff_act as act, waybill};
use crate::domain::coefficients::CoefficientCode;
use crate::domain::norms::{Km, Odometer, PerHundredKm, PerHundredTkm, SegmentKind, Tkm};
use crate::model::catalogs::{FuelPlace, Vehicle, VehicleFuelData, WarehouseFuelData};

pub fn register(m: &mut ModuleBuilder<'_>) {
    m.contribute::<print::samples::Samples>(print::samples::sample(
        &[norm_order::DOC_TYPE, waybill::DOC_TYPE, act::DOC_TYPE],
        build,
    ));
}

fn id_of(v: &Value) -> Result<Id> {
    v["id"]
        .as_str()
        // saturate(own_value): demo database: the id in the server's own answer; a missing id is
        // reported just below (ok_or_else)
        .and_then(|s| Id::parse(s).ok())
        .ok_or_else(|| Error::internal("зразок ПММ: немає id"))
}

/// The parameters of `catalog.save`: a new item.
#[derive(Serialize)]
struct CatalogSave<'a> {
    #[serde(rename = "type")]
    catalog_type: &'a str,
    item: NewItem<'a>,
}

/// A new item of `catalog.save`: its name and data.
#[derive(Serialize)]
struct NewItem<'a> {
    name: &'a str,
    data: Row,
}

/// A new document of `doc.save`.
#[derive(Serialize)]
struct NewDoc<'a> {
    #[serde(rename = "type")]
    doc_type: &'a str,
    org: Id,
    date: Date,
    comment: &'a str,
    header: Row,
    tables: Tables,
}

/// The parameters of `doc.save`.
#[derive(Serialize)]
struct DocSave<'a> {
    doc: NewDoc<'a>,
    post: bool,
}

/// The parameters of `fuel.tank.create`.
#[derive(Serialize)]
struct TankCreate {
    org: Id,
    /// The vehicle.
    id: Id,
}

/// Saves a card of the catalog `K` with its data (`catalog.save`).
fn card<K: Kind>(ctx: &mut WriteCtx<'_>, name: &str, data: Row) -> Result<Ref<K>> {
    let params = CatalogSave {
        catalog_type: K::CODE,
        item: NewItem { name, data },
    };
    let v = ctx.call_method("catalog.save", serde_json::to_value(params)?)?;
    Ok(Ref::new(id_of(&v)?))
}

/// The data of a card: the structures written one after another.
fn data(parts: &[&dyn Fn(&mut Row)]) -> Row {
    let mut row = Row::new();
    for p in parts {
        p(&mut row);
    }
    row
}

/// Posts a document (`doc.save {post: true}`).
fn post(
    ctx: &mut WriteCtx<'_>,
    ty: &str,
    org: Id,
    date: Date,
    comment: &str,
    header: Row,
    tables: Tables,
) -> Result<Id> {
    let doc = NewDoc {
        doc_type: ty,
        org,
        date,
        comment,
        header,
        tables,
    };
    let params = serde_json::to_value(DocSave { doc, post: true })?;
    id_of(&ctx.call_method("doc.save", params)?)
}

/// A row of a table part written field by field.
fn row(write: impl FnOnce(&mut Row)) -> Row {
    let mut r = Row::new();
    write(&mut r);
    r
}

/// Tables of a document by their identifiers.
fn tables(parts: Vec<(&'static str, Vec<Row>)>) -> Tables {
    parts
        .into_iter()
        .map(|(name, rows)| (name.to_string(), rows))
        .collect()
}

/// A fuel item: a material on 203 measured in litres.
fn fuel_item(ctx: &mut WriteCtx<'_>, name: &str, unit: Ref<Unit>) -> Result<Ref<Item>> {
    let item = ItemData {
        kind: ItemKind::Material,
        unit: Some(unit),
        stock_account: Some(acc::FUEL.account()),
        uktzed: Some("2710".into()),
        imei_per_unit: None,
        dkpp: None,
        imported: false,
        vat_rate: Some(engine::vat::VatRate::Twenty),
        vat_benefit_code: None,
        kzep: None,
        reduced_service: None,
        default_price: None,
        sku: None,
        name_en: None,
        packaged: false,
    };
    card::<Item>(ctx, name, data(&[&|r| item.write(r)]))
}

/// A vehicle with fuel accounting.
fn vehicle(
    ctx: &mut WriteCtx<'_>,
    org: Id,
    name: &str,
    card_data: VehicleData,
    fuel: VehicleFuelData,
) -> Result<Ref<Vehicle>> {
    let mut d = data(&[&|r| card_data.write(r), &|r| fuel.write(r)]);
    d.insert("org".into(), Value::String(org.to_string()));
    card::<Vehicle>(ctx, name, d)
}

/// Builds the samples for `org` in December of `year`.
pub fn build(ctx: &mut WriteCtx<'_>, org: Id, year: i32) -> Result<BTreeMap<String, Id>> {
    let december = Period::from_parts(
        Year::new(year).map_err(|e| Error::internal(e.to_string()))?,
        Month::DECEMBER,
    );
    // The days of the samples (1–31) are days of December.
    let d = |day: i64| kernel::dates::add_days(december.first_day(), day - 1);
    let unit = Ref::new(engine::seeding::require_seeded(
        ctx,
        Unit::CODE,
        Unit::L.code(),
    )?);
    let petrol = fuel_item(ctx, "Бензин А-95 (зразок)", unit)?;
    let diesel = fuel_item(ctx, "Паливо дизельне (зразок)", unit)?;
    let store_data = (
        WarehouseData {
            kind: WarehouseKind::Wholesale,
            address: None,
            responsible: None,
        },
        WarehouseFuelData {
            fuel_place: Some(FuelPlace::Store),
            vehicle: None,
        },
    );
    let store = card::<Warehouse>(
        ctx,
        "Склад ПММ (зразок)",
        data(&[&|r| store_data.0.write(r), &|r| store_data.1.write(r)]),
    )?;
    let driver: Ref<Employee> = ctx
        .catalog_items(Employee::CODE, Some(&org))?
        .into_iter()
        .next()
        .map(|e| Ref::new(e.id))
        .ok_or_else(|| Error::business("зразок ПММ: в організації немає працівників"))?;
    let vehicle_card = |vehicle_type,
                        reg: &str,
                        model: &str,
                        year: i64,
                        fuel,
                        cc,
                        account: Account,
                        item: Option<Ref<ExpenseItem>>|
     -> Result<VehicleData> {
        Ok(VehicleData {
            vehicle_type,
            reg_number: Some(reg.into()),
            vin: None,
            brand: None,
            model: Some(model.into()),
            manufacture_year: Some(year),
            fuel_type: Some(fuel),
            engine_cc: cc,
            asset: None,
            expense: Some(engine::analytics::CostAddress::by_kind(
                account,
                [(ExpenseItem::CODE, item)],
            )?),
        })
    };
    let fuel_section = |item, capacity: i64, odometer: i64| VehicleFuelData {
        fuel_accounting: true,
        fuel_item: Some(item),
        tank: None,
        tank_capacity: Some(Qty::from_int(capacity)),
        ownership: None,
        driver: Some(driver),
        odometer_start: Some(Odometer::from_int(odometer)),
        odometer_start_date: None,
    };
    let car = vehicle(
        ctx,
        org,
        "Легковий седан АА 1234 ВВ (зразок)",
        vehicle_card(
            VehicleType::Car,
            "АА 1234 ВВ",
            "Седан 2.0",
            2022,
            VehicleFuel::Petrol,
            Some(2000),
            acc::ADMINISTRATIVE_EXPENSES.account(),
            None,
        )?,
        fuel_section(petrol, 50, 45000),
    )?;
    let delivery = Ref::new(engine::seeding::require_seeded(
        ctx,
        ExpenseItem::CODE,
        ExpenseItem::DELIVERY.code(),
    )?);
    let truck = vehicle(
        ctx,
        org,
        "Вантажний бортовий АА 5678 ВВ (зразок)",
        vehicle_card(
            VehicleType::Truck,
            "АА 5678 ВВ",
            "Бортовий 7,5 т",
            2016,
            VehicleFuel::Diesel,
            None,
            acc::SELLING_EXPENSES.account(),
            Some(delivery),
        )?,
        fuel_section(diesel, 200, 180000),
    )?;
    for v in [car, truck] {
        let params = TankCreate { org, id: v.id() };
        ctx.call_method(crate::usecases::TANK_CREATE, serde_json::to_value(params)?)?;
    }
    // Fuel in the store. A manual operation of the core (Дт 203 Кт 719, a surplus at the book
    // price) keeps the sample independent of suppliers and of the documents of other modules. 200 ×
    // 50,00 = 10 000,00 and 500 × 45,00 = 22 500,00 are the batches that the waybills issue.
    let surplus =
        engine::seeding::require_seeded(ctx, IncomeItem::CODE, IncomeItem::SURPLUS.code())?;
    let e = EntryLine::F;
    let entry = |fuel: Ref<Item>, amount: i64, qty: i64| {
        row(|r| {
            r.write(e.dr, acc::FUEL.account());
            r.write(e.dr_sub1, SubcontoValue::Ref(fuel.id()));
            r.write(e.dr_sub2, SubcontoValue::Ref(store.id()));
            r.write(e.cr, acc::OTHER_OPERATING_INCOME_ITEMS.account());
            r.write(e.cr_sub1, SubcontoValue::Ref(surplus));
            r.write(e.amount, Amount::from_int(amount));
            r.write(e.qty, Qty::from_int(qty));
        })
    };
    post(
        ctx,
        ManualOperation::CODE,
        org,
        d(1),
        "Пальне на складі ПММ (зразок)",
        Row::new(),
        tables(vec![(
            ManualOperationTables::F.entries.name(),
            vec![entry(petrol, 10000, 200), entry(diesel, 22500, 500)],
        )]),
    )?;
    let mut order_header = Row::new();
    NormOrderHeader {
        order_number: Some("12-ПММ".into()),
        basis: Some("Базові норми витрат (доповнення до МР), ред. 1; контрольний замір".into()),
        // blank: the head of the organization approves
        approved_by: None,
    }
    .write(&mut order_header);
    let norm = |vehicle: Ref<Vehicle>,
                base: PerHundredKm,
                transport: Option<PerHundredTkm>,
                outside: Option<PerHundredTkm>,
                source: &str| NormLine {
        vehicle,
        base_norm: Some(base),
        transport_norm: transport,
        transport_norm_outside: outside,
        trailer_mass: None,
        trailer_norm: None,
        equipment_norm: None,
        heater_norm: None,
        norm_source: Some(source.into()),
    };
    let coefficient = |vehicle: Option<Ref<Vehicle>>, code, percent: i64| CoefficientLine {
        vehicle,
        code,
        percent: Percent::from_int(percent),
        date_from: None,
        date_to: None,
        comment: None,
    };
    let order_tables = norm_order::NormOrderTables {
        norms: vec![
            norm(
                car,
                PerHundredKm::new(dec!(8.0)),
                None,
                None,
                "Базові норми витрат, таблиця 1",
            ),
            norm(
                truck,
                PerHundredKm::new(dec!(25.0)),
                Some(PerHundredTkm::new(dec!(1.3))),
                Some(PerHundredTkm::new(dec!(0.9))),
                "Базові норми витрат, таблиця 3",
            ),
        ],
        coefficients: vec![
            CoefficientLine {
                date_from: Some(d(1)),
                date_to: Date::from_ymd_opt(year + 1, 2, 28),
                comment: Some("−5…−10 °C (Укргідрометцентр)".into()),
                ..coefficient(None, CoefficientCode::Winter, 4)
            },
            coefficient(Some(car), CoefficientCode::City, 10),
            coefficient(Some(car), CoefficientCode::Outside, -15),
            coefficient(Some(truck), CoefficientCode::Age, 5),
            coefficient(Some(truck), CoefficientCode::City, 5),
            coefficient(Some(truck), CoefficientCode::Outside, -5),
        ],
    };
    let mut written = Tables::new();
    engine::typed::TableSet::write(&order_tables, &mut written);
    let order = post(
        ctx,
        norm_order::DOC_TYPE,
        org,
        d(1),
        "",
        order_header,
        written,
    )?;
    let f = WaybillHeader::F;
    let waybill_header = |vehicle: Ref<Vehicle>,
                          (time_out, time_in): (&str, &str),
                          (out, inn): (i64, i64),
                          fuel_in: Qty| {
        row(|h| {
            h.write(f.vehicle, vehicle);
            h.write(f.driver, driver);
            h.write(f.time_out, time_out.to_string());
            h.write(f.time_in, time_in.to_string());
            h.write(f.odometer_out, Odometer::from_int(out));
            h.write(f.odometer_in, Odometer::from_int(inn));
            h.write(f.fuel_in, fuel_in);
            h.write(f.temperature, crate::domain::norms::Celsius::from_int(-7));
        })
    };
    let rt = RouteLine::F;
    let route = |kind, km: i64, tkm: Option<i64>, cargo: Option<&str>, description: &str| {
        row(|r| {
            r.write(rt.kind, kind);
            r.write(rt.km, Km::from_int(km));
            r.write_opt(rt.tkm, tkm.map(Tkm::from_int));
            r.write_opt(rt.cargo, cargo.map(str::to_string));
            r.write(rt.description, description.to_string());
        })
    };
    let refuel = |qty: i64| {
        row(|r| {
            r.write(RefuelLine::F.source, store);
            r.write(RefuelLine::F.qty, Qty::from_int(qty));
        })
    };
    let t = waybill::WaybillTables::F;
    // car: city 120 km + outside 200 km; 0,01 × 8 × 120 × 1,14 + 0,01 × 8 × 200 × 0,89 = 10,944 + 14,24
    let car_wb = post(
        ctx,
        waybill::DOC_TYPE,
        org,
        d(10),
        "",
        waybill_header(
            car,
            ("08:00", "17:30"),
            (45000, 45320),
            Qty::new(dec!(4.82)),
        ),
        tables(vec![
            (
                t.routes.name(),
                vec![
                    route(SegmentKind::City, 120, None, None, "По місту"),
                    route(
                        SegmentKind::Outside,
                        200,
                        None,
                        None,
                        "Траса до філії і назад",
                    ),
                ],
            ),
            (t.refuels.name(), vec![refuel(30)]),
        ]),
    )?;
    let truck_wb = post(
        ctx,
        waybill::DOC_TYPE,
        org,
        d(11),
        "",
        waybill_header(
            truck,
            ("07:00", "19:00"),
            (180000, 180200),
            Qty::from_int(12),
        ),
        tables(vec![
            (
                t.routes.name(),
                vec![
                    route(
                        SegmentKind::City,
                        40,
                        Some(200),
                        Some("Товари 5 т"),
                        "Склад — магазин",
                    ),
                    route(
                        SegmentKind::Outside,
                        160,
                        Some(800),
                        Some("Товари 5 т"),
                        "Траса до покупця і назад",
                    ),
                ],
            ),
            (t.refuels.name(), vec![refuel(80)]),
        ]),
    )?;
    let mut act_header = Row::new();
    ActHeader {
        period_from: Some(d(1)),
        vehicle: None,
        // blank: the head of the organization approves
        approved_by: None,
    }
    .write(&mut act_header);
    let line = |w: Id| row(|r| r.write(ActLine::F.waybill, Link::new(w)));
    // The commission: the employee records of the organization working on the date.
    let commission: Vec<Row> =
        engine::people::working_commission(&ctx.read(), &org, &[], None, d(31), 3)?
            .iter()
            .map(|m| row(|r| m.write(r)))
            .collect();
    let act = post(
        ctx,
        act::DOC_TYPE,
        org,
        d(31),
        "",
        act_header,
        tables(vec![
            (act::LINES, vec![line(car_wb), line(truck_wb)]),
            (ActTables::F.commission.name(), commission),
        ]),
    )?;
    Ok(BTreeMap::from([
        (norm_order::DOC_TYPE.to_string(), order),
        (waybill::DOC_TYPE.to_string(), car_wb),
        (format!("{}#truck", waybill::DOC_TYPE), truck_wb),
        (act::DOC_TYPE.to_string(), act),
    ]))
}
