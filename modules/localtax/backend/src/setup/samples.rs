//! The module's sample documents for print samples (`ledgerd print-samples`, the server test of
//! every print form on the demo year). The demo year has no local taxes, so the builder adds a
//! community, an emission source and a water source (suffix «(зразок)») and posts the IV quarter
//! calculations. The server runs the builder in a savepoint that it rolls back; every call goes
//! through the RPC methods that clients use.

use std::collections::BTreeMap;

use chrono::NaiveDate;
use engine::acc;
use engine::analytics::{Analytics, CostAddress};
use engine::core_catalogs::OrganizationData;
use engine::kinds::Organization;
use engine::prelude::*;
use engine::typed::{Body, FieldSet, Kind, Ref};
use kernel::{Exact, Katottg, Year};
use rust_decimal_macros::dec;
use serde::Serialize;

use crate::documents::eco_tax_calc::{EcoTaxCalc, EcoTaxHeader, EcoTaxTables, EmissionLine};
use crate::documents::water_rent_calc::{WaterRentCalc, WaterRentHeader};
use crate::domain::units::{CubicMeters, Tonnes};
use crate::model::catalogs::common::CardTable;
use crate::model::catalogs::water_source::{LIMITS, LimitRow, PermitKind, WaterKind, WaterRegion};
use crate::model::catalogs::{
    CommunityData, EmissionSource, EmissionSourceData, Pollutant, TerritorialCommunity,
    WaterSource, WaterSourceData,
};

fn id_of(v: &Value) -> Result<Id> {
    v["id"]
        .as_str()
        // saturate(own_value): demo database: the id in the server's own answer; a missing id is
        // reported just below (ok_or_else)
        .and_then(|s| Id::parse(s).ok())
        .ok_or_else(|| Error::internal("зразок місцевих податків: немає id"))
}

/// A structure written as JSON over an empty row.
fn row_of<S: FieldSet>(s: &S) -> Row {
    let mut row = Row::new();
    s.write(&mut row);
    row
}

/// Puts a card table's rows into `data`.
fn rows_of<R: FieldSet>(table: CardTable<R>, rows: &[R], data: &mut Row) {
    data.insert(
        table.name().to_string(),
        Value::Array(rows.iter().map(|r| Value::Object(row_of(r))).collect()),
    );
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
    date: NaiveDate,
    header: Row,
    tables: Row,
}

/// The parameters of `doc.save`.
#[derive(Serialize)]
struct DocSave<'a> {
    doc: NewDoc<'a>,
    post: bool,
}

/// Saves a card through `catalog.save` (the RPC method of the clients).
fn item<K: Kind>(ctx: &mut WriteCtx<'_>, name: &str, data: Row) -> Result<Ref<K>> {
    let params = CatalogSave {
        catalog_type: K::CODE,
        item: NewItem { name, data },
    };
    Ok(Ref::new(id_of(&ctx.call_method(
        "catalog.save",
        serde_json::to_value(params)?,
    )?)?))
}

/// Saves and posts a document through `doc.save`.
fn post<K: Kind>(
    ctx: &mut WriteCtx<'_>,
    org: Id,
    date: NaiveDate,
    header: Row,
    tables: Row,
) -> Result<Id> {
    let doc = NewDoc {
        doc_type: K::CODE,
        org,
        date,
        header,
        tables,
    };
    let params = serde_json::to_value(DocSave { doc, post: true })?;
    id_of(&ctx.call_method("doc.save", params)?)
}

fn pollutant(ctx: &mut WriteCtx<'_>, code: &str) -> Result<Ref<Pollutant>> {
    Ok(Ref::new(
        ctx.read()
            .require_catalog_by_code(Pollutant::CODE, code)?
            .id,
    ))
}

/// The card `data` of an org-scoped catalog: its structure, then the organization (`org`).
fn with_org<S: FieldSet>(org: Id, data: &S) -> Row {
    Body::of(data).org(org).into_row()
}

/// Builds the samples for `org` in December of `year`.
pub fn build(ctx: &mut WriteCtx<'_>, org: Id, year: i32) -> Result<BTreeMap<&'static str, Id>> {
    let card = ctx
        .read()
        .catalog_item_of(Organization::CODE, &org)?
        .data_draft::<OrganizationData>()
        .strict()?;
    // The card's code is already a `Katottg` (`#[field(xml_tag = "HKATOTTG")]`).
    // saturate: the demo database: the generator's own value, not an accounting fact
    let katottg = card.katottg.unwrap_or(
        Katottg::parse("UA80000000000093317").map_err(|e| Error::internal(e.to_string()))?,
    );
    let community = item::<TerritorialCommunity>(
        ctx,
        "Територіальна громада (зразок)",
        row_of(&CommunityData {
            katottg,
            tax_office: card.tax_office,
            budget_payee: None,
            budget_payee_code: None,
            budget_iban: None,
        }),
    )?;
    let source = item::<EmissionSource>(
        ctx,
        "Котельня складу (зразок)",
        with_org(
            org,
            &EmissionSourceData {
                community,
                katottg: Some(katottg),
                permit: Some("Дозвіл на викиди № 0001 (зразок)".into()),
                pond_or_lake: false,
                within_settlement: false,
                dump_without_full_protection: false,
            },
        ),
    )?;
    let mut well_data = with_org(
        org,
        &WaterSourceData {
            kind: WaterKind::Underground,
            region: Some(WaterRegion::KyivCity),
            region_part: None,
            river_basin_district: None,
            river_basin_legacy: None,
            water_body_code: Some("1.1.3".into()),
            katottg: Some(katottg),
            permit_kind: Some(PermitKind::SpecialWaterUse),
            permit_issuer: Some("Орган, що видав дозвіл (зразок)".into()),
            permit_number: Some("ДСВ-0001".into()),
            permit_date: NaiveDate::from_ymd_opt(year - 1, 1, 15),
            permit_years: Some(5),
            meter: true,
            meter_installable: true,
        },
    );
    rows_of(
        LIMITS,
        &[LimitRow {
            year: Year::new(year).map_err(|e| Error::internal(e.to_string()))?,
            limit_m3: CubicMeters::new(Exact::new(dec!(3000))),
        }],
        &mut well_data,
    );
    let well = item::<WaterSource>(ctx, "Свердловина № 1 (зразок)", well_data)?;
    let date = NaiveDate::from_ymd_opt(year, 12, 31)
        .ok_or_else(|| Error::internal("зразок місцевих податків: дата"))?;
    let nox = pollutant(ctx, "243.1.001")?;
    let co = pollutant(ctx, "243.1.009")?;
    let line = |pollutant, volume| EmissionLine {
        pollutant,
        volume: Tonnes::new(Exact::new(volume)),
        rate: None,
        amount: None,
    };
    let tables = Body::new()
        .rows(
            EcoTaxTables::F.emissions,
            &[line(nox, dec!(0.85)), line(co, dec!(0.4))],
        )
        .into_row();
    let eco = post::<EcoTaxCalc>(
        ctx,
        org,
        date,
        row_of(&EcoTaxHeader {
            source,
            expense: Some(CostAddress::new(
                acc::ADMINISTRATIVE_EXPENSES.account(),
                Analytics::default(),
            )),
        }),
        tables,
    )?;
    let water = post::<WaterRentCalc>(
        ctx,
        org,
        date,
        row_of(&WaterRentHeader {
            water_source: well,
            volume: CubicMeters::new(Exact::new(dec!(3400))),
            expense: Some(CostAddress::new(
                acc::ADMINISTRATIVE_EXPENSES.account(),
                Analytics::default(),
            )),
            over_limit_account: Some(acc::OTHER_OPERATING_EXPENSE_ITEMS.account()),
            rate: None,
            rate_divisor: None,
            coefficient: None,
            cumulative_volume: None,
            within_limit: None,
            over_limit: None,
            cumulative_amount: None,
            previous_amount: None,
            amount: None,
        }),
        Row::new(),
    )?;
    Ok(BTreeMap::from([
        (EcoTaxCalc::CODE, eco),
        (WaterRentCalc::CODE, water),
    ]))
}
