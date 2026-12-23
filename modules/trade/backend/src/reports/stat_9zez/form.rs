//! The figures of the form № 9-ЗЕЗ as data, independent of how they are shown: [`build`] gives the
//! rows of the form (КЗЕП × country × currency × permit × resolution → the values of the columns)
//! with their documents and the problems of the data. The report `trade.stat_9zez` renders them
//! (`super`), and the XML of the electronic form takes the same rows.

use std::collections::BTreeMap;

use chrono::NaiveDate;
use engine::core_catalogs::{CountryData, CurrencyData};
use engine::prelude::*;
use engine::typed::TypedRow;
use rust_decimal::RoundingStrategy;

use super::collect::{self, Entry, Flow};
use super::edition::{Edition, deadline, edition_for, quarter_range};

/// The part of the form a row belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Part {
    /// 1 (I): export of services except travel.
    ExportServices,
    /// 2 (II): import of services except travel.
    ImportServices,
    /// 3 (III): export of travel, the tables 3.2.1 / 3.2.2.
    ExportTravel,
    /// 4 (IV): import of travel, the tables 4.2.1 / 4.2.2.
    ImportTravel,
}

impl Part {
    pub fn title(self, e: &Edition) -> &'static str {
        match (self, e.roman) {
            (Part::ExportServices, false) => {
                "1. Експорт послуг (крім послуг, пов'язаних з подорожами)"
            }
            (Part::ImportServices, false) => {
                "2. Імпорт послуг (крім послуг, пов'язаних з подорожами)"
            }
            (Part::ExportTravel, false) => "3. Експорт послуг, пов'язаних з подорожами",
            (Part::ImportTravel, false) => "4. Імпорт послуг, пов'язаних з подорожами",
            (Part::ExportServices, true) => {
                "I. ЕКСПОРТ ПОСЛУГ (КРІМ ПОСЛУГ, ПОВ'ЯЗАНИХ З ПОДОРОЖАМИ)"
            }
            (Part::ImportServices, true) => {
                "II. ІМПОРТ ПОСЛУГ (КРІМ ПОСЛУГ, ПОВ'ЯЗАНИХ З ПОДОРОЖАМИ)"
            }
            (Part::ExportTravel, true) => "III. ЕКСПОРТ ПОСЛУГ, ПОВ'ЯЗАНИХ З ПОДОРОЖАМИ",
            (Part::ImportTravel, true) => "IV. ІМПОРТ ПОСЛУГ, ПОВ'ЯЗАНИХ З ПОДОРОЖАМИ",
        }
    }

    pub fn number(self, e: &Edition) -> &'static str {
        let (arabic, n) = match self {
            Part::ExportServices => ("1", 1),
            Part::ImportServices => ("2", 2),
            Part::ExportTravel => ("3", 3),
            Part::ImportTravel => ("4", 4),
        };
        match engine::format::roman(n) {
            Some(numeral) if e.roman => numeral,
            _ => arabic,
        }
    }
}

/// The purpose of a travel (КЗЕП 04.01–04.07, `engine::catalogs::kzep::TRAVEL_PURPOSES`): the
/// columns of the tables 3.2.x / 4.2.x.
#[derive(Debug, Clone, Copy, PartialEq, Eq, engine::CodeEnum)]
#[code_enum(closed)]
pub enum TravelPurpose {
    #[value(code = "GOV_TRIP")]
    GovTrip,
    #[value(code = "SEASONAL")]
    Seasonal,
    #[value(code = "BUSINESS")]
    Business,
    #[value(code = "EDUCATION")]
    Education,
    #[value(code = "HEALTH")]
    Health,
    #[value(code = "TOURISM")]
    Tourism,
    #[value(code = "PERSONAL")]
    Personal,
}

impl TravelPurpose {
    /// The table of a purpose, 3.2.1 / 4.2.1 (`true`: відрядження, сезонні робітники, інші ділові)
    /// or 3.2.2 / 4.2.2 (освітні, оздоровчі, туристичні, інші особисті), and its index among the
    /// purposes of the table. A code outside the classifier counts as «інші особисті».
    pub fn slot(code: &str) -> (bool, u32) {
        match TravelPurpose::parse(code) {
            Some(TravelPurpose::GovTrip) => (true, 0),
            Some(TravelPurpose::Seasonal) => (true, 1),
            Some(TravelPurpose::Business) => (true, 2),
            Some(TravelPurpose::Education) => (false, 0),
            Some(TravelPurpose::Health) => (false, 1),
            Some(TravelPurpose::Tourism) => (false, 2),
            Some(TravelPurpose::Personal) | None => (false, 3),
        }
    }
}

/// Where a travel row goes in tables 3.2.x / 4.2.x: the table and the columns of its purpose
/// («найменування, код, вартість» in № 132; «… , код способу, частка» in № 203).
pub fn travel_place(part: Part, purpose: &str, e: &Edition) -> String {
    let (business, index) = TravelPurpose::slot(purpose);
    let table = if business { 1 } else { 2 };
    let width = if e.supply_mode { 5 } else { 3 };
    let first = index * width + 1;
    let sec = if part == Part::ExportTravel { 3 } else { 4 };
    format!("{sec}.2.{table}, гр. {first}–{}", first + width - 1)
}

/// What is known of a code of КЗЕП in the catalog.
struct Service {
    name: String,
    travel: bool,
    purpose: String,
}

fn service(ctx: &ReadCtx<'_>, code: &str) -> Result<Option<Service>> {
    let Some(i) = ctx.catalog_by_code(engine::core_catalogs::KZEP, code)? else {
        return Ok(None);
    };
    Ok(Some(Service {
        travel: i.data.text_of("formUse", "Розділи форми № 9-ЗЕЗ")? == "TRAVEL",
        purpose: i.data.text_of("travelPurpose", "Мета подорожі")?,
        name: i.name,
    }))
}

/// The short name and the numeric code of a country by ПК КС (blank — empty).
fn country(ctx: &ReadCtx<'_>, code: &str) -> Result<Option<(String, String)>> {
    let Some(i) = ctx.catalog_by_code(engine::core_catalogs::COUNTRY_CATALOG, code)? else {
        return Ok(None);
    };
    // saturate: a country card without the numeric code gives a blank code
    let numeric = i.data.read(CountryData::F.numeric)?.unwrap_or_default();
    Ok(Some((i.name, numeric)))
}

/// The note on a row when ПКВ is not loaded.
pub const PKV_NOT_LOADED: &str =
    "ПКВ не завантажено: назву валюти взято з довідника валют — звірте з ПКВ";

/// The name (ПКВ) and numeric code of a contract's currency, looked up in `pkv`, the ПКВ currencies
/// of the database.
fn currency(
    ctx: &ReadCtx<'_>,
    pkv: &[super::pkv::PkvCurrency],
    alpha: &str,
) -> Result<(String, String)> {
    let card = ctx.catalog_by_code("currency", alpha)?;
    // Without a card or a numeric code, the letter code is looked up.
    let numeric = match &card {
        Some(c) => {
            let code = c.data.read(CurrencyData::F.numeric_code)?;
            // saturate: with a blank numeric code, the letter code is looked up below
            code.unwrap_or_default()
        }
        None => String::new(),
    };
    let pkv = super::pkv::pkv_currency(pkv, if numeric.is_empty() { alpha } else { &numeric });
    let name = match (&pkv, &card) {
        (Some(p), _) => p.name.clone(),
        (None, Some(c)) => c.name.clone(),
        (None, None) => alpha.to_string(),
    };
    let numeric = match (numeric.is_empty(), pkv) {
        (false, _) => numeric,
        (true, Some(p)) => p.numeric,
        (true, None) => String::new(),
    };
    Ok((name, numeric))
}

/// The value of гр. 1: the sum in thousands of units, rounded half up, with
/// exactly the decimal places of the edition («5,00», «5,0»).
pub fn thousands(sum: Amount, decimals: u32) -> Decimal {
    fixed(sum.decimal() / Decimal::ONE_THOUSAND, decimals)
}

/// Rounded half up to `decimals` places and written with all of them.
pub fn fixed(value: Decimal, decimals: u32) -> Decimal {
    let mut d = value.round_dp_with_strategy(decimals, RoundingStrategy::MidpointAwayFromZero);
    d.rescale(decimals);
    d
}

/// Гр. 2–3 of № 203: the mode that accounts for the largest part of the row's value (a tie goes to
/// the lower code) and its share in %, to one decimal («Якщо послуга надана/одержана декількома
/// способами, необхідно вказати код основного способу постачання, який переважає»).
fn main_mode(entries: &[Entry], total: Amount) -> (&'static str, kernel::Percent) {
    let mut by_mode: BTreeMap<&'static str, Amount> = BTreeMap::new();
    for e in entries {
        *by_mode.entry(e.mode).or_default() += e.amount;
    }
    let (mode, part) = by_mode.iter().fold(("1", Amount::ZERO), |best, (m, a)| {
        if *a > best.1 { (*m, *a) } else { best }
    });
    let share = if total.is_zero() {
        Decimal::ZERO
    } else {
        fixed(part.decimal() * Decimal::from(100) / total.decimal(), 1)
    };
    let share = kernel::Percent::new(share);
    (mode, share)
}

pub fn quarter_label(q: u32) -> &'static str {
    match q {
        1 => "I квартал",
        2 => "II квартал",
        3 => "III квартал",
        _ => "IV квартал",
    }
}

/// One row of the form.
#[derive(Debug, Clone)]
pub struct FormRow {
    pub part: Part,
    /// The table and columns of a travel row («4.2.1, гр. 7–9»), `None` in the sections 1–2.
    pub travel_place: Option<String>,
    /// The purpose of a travel row (`BUSINESS` …).
    pub travel_purpose: Option<String>,
    /// Гр. А1 (№ 203, the report for the IV quarter): the quarter of the row.
    pub a1: Option<u32>,
    /// Гр. А, Б: blank when the item has no code of КЗЕП.
    pub service_name: String,
    pub service_code: String,
    /// Гр. В, Г (ПК КС): blank when the nonresident has no country.
    pub country_name: String,
    pub country_code: String,
    /// Гр. Д, Е (ПКВ).
    pub currency_name: String,
    pub currency_code: String,
    /// The letter code of the currency (`USD`).
    pub currency: String,
    /// Гр. Ж, К («0» without a permit); `None` in the tables of travel.
    pub permit: Option<String>,
    pub resolution: Option<String>,
    /// Гр. 1: thousands of units of the currency with the decimals of the edition.
    pub value: kernel::Exact,
    /// Гр. 2–3 of № 203: the main mode of supply and its share, %.
    pub mode: Option<&'static str>,
    pub share: Option<kernel::Percent>,
    /// The total of the row in the currency of the contract, before rounding.
    pub amount: Amount,
    /// What is missing in the data of the row.
    pub notes: Vec<String>,
    /// The document lines of the sum.
    pub entries: Vec<Entry>,
}

/// The form of a quarter.
#[derive(Debug, Clone)]
pub struct Form {
    pub edition: &'static Edition,
    pub year: i32,
    pub quarter: u32,
    pub deadline: Option<NaiveDate>,
    /// The rows in the order of the form (by part, then by code, country, currency).
    pub rows: Vec<FormRow>,
    /// Row 1000 (№ 203, the report for the IV quarter): the quarters the data are given for.
    pub row_1000: Option<[bool; 4]>,
    /// Nonresidents without a country, with the country «Україна», items without a code of
    /// КЗЕП; rows whose sum is not positive (not reported).
    pub missing_country: Vec<String>,
    pub ukraine: Vec<String>,
    pub missing_kzep: Vec<String>,
    pub not_positive: Vec<String>,
}

impl Form {
    /// Whether there is nothing to report (the block «Інформація щодо відсутності даних»).
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    pub fn has_part(&self, part: Part) -> bool {
        self.rows.iter().any(|r| r.part == part)
    }
}

/// The key of a row of the form.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Key {
    part: Part,
    place: String,
    kzep: String,
    country: String,
    currency: String,
    permit: String,
    resolution: String,
}

#[derive(Debug, Default)]
struct Group {
    entries: Vec<Entry>,
    notes: Vec<String>,
    purpose: String,
}

fn push_once(list: &mut Vec<String>, name: &str) {
    if !list.iter().any(|n| n == name) {
        list.push(name.to_string());
    }
}

/// Builds form № 9-ЗЕЗ of `org` for a quarter; a quarter before the I quarter of 2025 is an error
/// (the form of наказ № 106 is not built).
pub fn build(ctx: &ReadCtx<'_>, org: Id, year: i32, quarter: u32) -> Result<Form> {
    let e = edition_for(year, quarter)
        .ok_or_else(|| Error::field("year", crate::model::norms::STAT_9ZEZ_BEFORE_2025))?;
    let (from, to) = quarter_range(year, quarter)
        .ok_or_else(|| Error::field("quarter", "Некоректний квартал"))?;
    let mut form = Form {
        edition: e,
        year,
        quarter,
        deadline: deadline(ctx, year, quarter)?,
        rows: Vec::new(),
        row_1000: None,
        missing_country: Vec::new(),
        ukraine: Vec::new(),
        missing_kzep: Vec::new(),
        not_positive: Vec::new(),
    };
    let mut groups: BTreeMap<Key, Group> = BTreeMap::new();
    // Reads the ПКВ of the database (`trade.pkv` of the reference data pack) once for the whole
    // form.
    let pkv = super::pkv::pkv_currencies(ctx)?;
    for entry in collect::entries(ctx, org, from, to)? {
        let mut notes = Vec::new();
        let svc = match &entry.kzep {
            Some(code) => service(ctx, code)?,
            None => None,
        };
        if svc.is_none() {
            notes.push(format!(
                "Не заповнено код КЗЕП у картці «{}»",
                entry.item_name
            ));
            push_once(&mut form.missing_kzep, &entry.item_name);
        }
        match entry.country.as_deref() {
            None => {
                notes.push(format!(
                    "Не заповнено країну реєстрації в картці «{}»",
                    entry.counterparty_name
                ));
                push_once(&mut form.missing_country, &entry.counterparty_name);
            }
            Some(engine::core_catalogs::UKRAINE) => {
                notes.push(format!(
                    "Країна «Україна» (804) у звіті не допускається: перевірте картку «{}»",
                    entry.counterparty_name
                ));
                push_once(&mut form.ukraine, &entry.counterparty_name);
            }
            Some(_) => {}
        }
        let travel = svc.as_ref().is_some_and(|s| s.travel);
        let part = match (entry.flow, travel) {
            (Flow::Export, false) => Part::ExportServices,
            (Flow::Import, false) => Part::ImportServices,
            (Flow::Export, true) => Part::ExportTravel,
            (Flow::Import, true) => Part::ImportTravel,
        };
        // saturate: a row without a service has no purpose of the trip
        let purpose = svc.as_ref().map(|s| s.purpose.clone()).unwrap_or_default();
        let key = Key {
            part,
            place: if travel {
                travel_place(part, &purpose, e)
            } else {
                String::new()
            },
            // saturate: a row without a service has no КЗЕП
            kzep: svc.as_ref().and(entry.kzep.clone()).unwrap_or_default(),
            // saturate: a row without a country prints blank, to be filled in by hand
            country: entry.country.clone().unwrap_or_default(),
            currency: entry.currency.clone(),
            // The tables of travel have no permit (гр. А–Г and the purposes).
            permit: if travel {
                String::new()
            } else {
                entry.permit.clone()
            },
            resolution: if travel {
                String::new()
            } else {
                entry.resolution.clone()
            },
        };
        let g = groups.entry(key).or_default();
        g.purpose = purpose;
        for n in notes {
            push_once(&mut g.notes, &n);
        }
        g.entries.push(entry);
    }
    for (key, group) in groups {
        let total: Amount = group.entries.iter().map(|x| x.amount).sum();
        if !total.is_positive() {
            form.not_positive.push(format!(
                "{} / {} / {}: {}",
                if key.kzep.is_empty() {
                    "без КЗЕП"
                } else {
                    &key.kzep
                },
                if key.country.is_empty() {
                    "без країни"
                } else {
                    &key.country
                },
                key.currency,
                engine::format::amount(total)
            ));
            continue;
        }
        // saturate: a КЗЕП not in the classifier prints no name
        let service_name = service(ctx, &key.kzep)?.map(|s| s.name).unwrap_or_default();
        let travel = !key.place.is_empty();
        let (country_name, country_code) = if key.country.is_empty() {
            (String::new(), String::new())
        } else {
            // saturate: a country not in the classifier prints no name
            country(ctx, &key.country)?.unwrap_or_default()
        };
        let (currency_name, currency_code) = currency(ctx, &pkv, &key.currency)?;
        let mut notes = group.notes;
        if pkv.is_empty() {
            notes.push(PKV_NOT_LOADED.to_string());
        }
        let (mode, share) = if !e.supply_mode {
            (None, None)
        } else if travel {
            // travel: 2 «споживання за кордоном»
            (
                Some("2"),
                Some(kernel::Percent::new(fixed(Decimal::from(100), 1))),
            )
        } else {
            let (m, s) = main_mode(&group.entries, total);
            (Some(m), Some(s))
        };
        form.rows.push(FormRow {
            part: key.part,
            travel_place: travel.then(|| key.place.clone()),
            travel_purpose: travel.then(|| group.purpose.clone()),
            // The report for the IV quarter gives the quarter of every row (гр. А1).
            a1: (e.supply_mode && quarter == 4).then_some(quarter),
            service_name,
            service_code: key.kzep.clone(),
            country_name,
            country_code,
            currency_name,
            currency_code,
            currency: key.currency.clone(),
            permit: (!travel).then(|| key.permit.clone()),
            resolution: (!travel).then(|| key.resolution.clone()),
            value: kernel::Exact::new(thousands(total, e.decimals)),
            mode,
            share,
            amount: total,
            notes,
            entries: group.entries,
        });
    }
    if e.supply_mode && quarter == 4 && !form.rows.is_empty() {
        form.row_1000 = Some([false, false, false, true]);
    }
    Ok(form)
}
