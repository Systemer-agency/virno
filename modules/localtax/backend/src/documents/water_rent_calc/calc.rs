//! The calculation of a quarter of `localtax.water_rent_calc` from the database: the rate of the
//! source by the code of its water body (додаток 16: the region or the basin for the abstraction;
//! the use for beverages, fishery and mine water), the coefficient of р. 10.1–10.3, the multiplier
//! above the limit, the calculations of the year before the document and the limit of the permit;
//! the arithmetic is [`crate::domain::water`].

use chrono::{Datelike, NaiveDate};
use engine::prelude::*;
use engine::typed::FieldSet;

use super::{WaterRentCalc, WaterRentHeader};
use crate::documents::common::earlier_in_year;
use crate::domain::units::{CubicMeters, WaterRate};
pub use crate::domain::water::WaterCalc;
use crate::domain::water::{self, WaterCoefficient, WaterPricing};
use crate::domain::water_code::{CodeKind, WaterBodyCode, WaterUse};
use crate::model::catalogs::WaterSourceData;
use crate::model::catalogs::water_source::{PermitKind, WaterKind, limit_of};
use crate::model::norms;
use crate::model::water_rates::{
    HOUSING_COEFFICIENT, INTEGRATED_PERMIT, NO_METER_MULTIPLIER, SCHEME_BASIN, SCHEME_DISTRICT,
    SURFACE_RATES, THERMAL_COEFFICIENT, UNDERGROUND_RATES, USE_RATES, WHOLE_REGION,
};

/// Why a source has no rate on a date: the text of the error of the document (the field
/// «Водний об'єкт»), naming the source, the norm and the date.
pub type NoRate = String;

/// The rate of the source on a date: `Err` holds the text of what the card lacks or what the norm
/// does not have.
pub fn water_pricing(
    ctx: &dyn engine::BoundedReads,
    source: &CatalogItem,
    date: NaiveDate,
) -> Result<std::result::Result<WaterPricing, NoRate>> {
    let card = source.data_draft::<WaterSourceData>().strict()?;
    let name = source.name.trim();
    let code = card
        .water_body_code
        .as_deref()
        .map(str::trim)
        .filter(|c| !c.is_empty());
    let code = match code {
        // A card without a code means abstraction of its kind of water (the declaration asks for
        // the code separately).
        None => None,
        Some(text) => match WaterBodyCode::parse(text) {
            Some(c) => Some(c),
            None => {
                return Ok(Err(format!(
                    "{name}: код водного об'єкта «{text}» — не код додатка 16 до декларації з рентної плати"
                )));
            }
        },
    };
    let kind = match code.and_then(WaterBodyCode::kind) {
        Some(CodeKind::Surface) => Some(WaterKind::Surface),
        Some(CodeKind::Underground) => Some(WaterKind::Underground),
        None => card.kind,
    };
    let water_use = match code {
        Some(c) => c.water_use(),
        // A card without a code means abstraction of its kind of water (the declaration asks for
        // the code separately, `missing_codes` of J0800108).
        None => WaterUse::Abstraction,
    };
    let pricing = match water_use {
        WaterUse::Abstraction | WaterUse::Thermal | WaterUse::Housing => {
            let rate = match kind {
                Some(WaterKind::Underground) => underground_rate(ctx, &card, name, date)?,
                Some(WaterKind::Surface) => surface_rate(ctx, &card, name, date)?,
                None => Err(format!("{name}: оберіть вид води")),
            };
            let (rate, divisor) = match rate {
                Ok(r) => r,
                Err(e) => return Ok(Err(e)),
            };
            let coefficient = match water_use {
                // п. 255.6 ПКУ, р. 10.1
                WaterUse::Thermal => Some((
                    WaterCoefficient::Thermal,
                    THERMAL_COEFFICIENT.get(ctx, date)?,
                )),
                // п. 255.7 ПКУ, р. 10.2
                WaterUse::Housing => Some((
                    WaterCoefficient::Housing,
                    HOUSING_COEFFICIENT.get(ctx, date)?,
                )),
                WaterUse::Abstraction
                | WaterUse::Beverages
                | WaterUse::Fishery
                | WaterUse::MineWater
                | WaterUse::Hydro
                | WaterUse::Transport => None,
            };
            WaterPricing {
                rate,
                divisor,
                coefficient,
            }
        }
        WaterUse::Beverages | WaterUse::Fishery | WaterUse::MineWater => {
            match use_rate(ctx, water_use, kind, name, date)? {
                Ok(p) => p,
                Err(e) => return Ok(Err(e)),
            }
        }
        WaterUse::Hydro | WaterUse::Transport => {
            return Ok(Err(format!(
                "{name}: рентна плата за воду для гідроенергетики й водного транспорту (додатки 6 і 7 до декларації) у програмі не ведеться"
            )));
        }
    };
    // пп. 255.11.10 абз. 2 ПКУ: without measuring instruments, when they can be installed, the rent
    // is doubled (р. 10.3); this does not combine with р. 10.1 and 10.2.
    let no_meter = card.meter == Some(false) && card.meter_installable != Some(false);
    if !no_meter {
        return Ok(Ok(pricing));
    }
    if pricing.coefficient.is_some() {
        return Ok(Err(format!(
            "{name}: до одного розрахунку застосовується лише один коефіцієнт р. 10.1, 10.2 або 10.3 додатка 5 (0,005, 0,3 або 2) — уточніть код водного об'єкта або облік приладами"
        )));
    }
    Ok(Ok(WaterPricing {
        coefficient: Some((
            WaterCoefficient::NoMeter,
            NO_METER_MULTIPLIER.get(ctx, date)?,
        )),
        ..pricing
    }))
}

fn rate_of(amount: Amount) -> WaterRate {
    WaterRate::new(amount.exact())
}

/// A rate of a row with its unit V (a row without one would divide by zero: at least 1).
type RowRate = (WaterRate, u32);

/// пп. 255.5.2 ПКУ: the row of the region (and of its part before 2022) in the redaction on the
/// date.
fn underground_rate(
    ctx: &dyn engine::BoundedReads,
    card: &<WaterSourceData as FieldSet>::Draft,
    name: &str,
    date: NaiveDate,
) -> Result<std::result::Result<RowRate, NoRate>> {
    let norm = UNDERGROUND_RATES.code();
    let Some(region) = card.region else {
        return Ok(Err(format!(
            "{name}: для підземних вод оберіть регіон (пп. 255.5.2 ПКУ)"
        )));
    };
    let Some((rows, _)) = UNDERGROUND_RATES.version(ctx, date)? else {
        return Ok(Err(no_version(name, norm, date)));
    };
    let of_region: Vec<_> = rows.iter().filter(|r| r.region == region.code()).collect();
    if let Some(row) = of_region.iter().find(|r| r.part == WHOLE_REGION) {
        return Ok(Ok((rate_of(row.rate), row.divisor.max(1))));
    }
    if of_region.is_empty() {
        return Ok(Err(format!(
            "{name}: у нормі «{norm}» на {} немає ставки для регіону «{}» (пп. 255.5.2 ПКУ)",
            kernel::format_date_ua(date),
            region.label()
        )));
    }
    let Some(part) = card.region_part else {
        return Ok(Err(format!(
            "{name}: для періодів до 31.12.2021 ставка підземних вод регіону «{}» залежить від району (пп. 255.5.2 ПКУ в ред. до Закону № 1914-IX): оберіть у картці «Частина області для ставок до 2022 року»",
            region.label()
        )));
    };
    Ok(match of_region.iter().find(|r| r.part == part.code()) {
        Some(row) => Ok((rate_of(row.rate), row.divisor.max(1))),
        None => Err(format!(
            "{name}: у нормі «{norm}» на {} немає ставки для частини «{}» регіону «{}»",
            kernel::format_date_ua(date),
            part.label(),
            region.label()
        )),
    })
}

/// пп. 255.5.1 ПКУ: the row of the basin (before 2022) or of the district of river basins (from
/// 2022) in the version in force on the date.
fn surface_rate(
    ctx: &dyn engine::BoundedReads,
    card: &<WaterSourceData as FieldSet>::Draft,
    name: &str,
    date: NaiveDate,
) -> Result<std::result::Result<RowRate, NoRate>> {
    let norm = SURFACE_RATES.code();
    let Some((rows, _)) = SURFACE_RATES.version(ctx, date)? else {
        return Ok(Err(no_version(name, norm, date)));
    };
    let basin_scheme = rows.iter().any(|r| r.scheme == SCHEME_BASIN);
    let (scheme, basin) = if basin_scheme {
        let Some(b) = card.river_basin_legacy else {
            return Ok(Err(format!(
                "{name}: для розрахунку до 31.12.2021 оберіть басейн річки за пп. 255.5.1 ПКУ в редакції до 2022 року («Басейн річки (до 2022 року)»)"
            )));
        };
        (SCHEME_BASIN, b.code())
    } else {
        let Some(d) = card.river_basin_district else {
            return Ok(Err(format!(
                "{name}: для поверхневих вод оберіть район річкового басейну (пп. 255.5.1 ПКУ)"
            )));
        };
        (SCHEME_DISTRICT, d.code())
    };
    Ok(
        match rows.iter().find(|r| r.scheme == scheme && r.basin == basin) {
            Some(row) => Ok((rate_of(row.rate), row.divisor.max(1))),
            None => Err(format!(
                "{name}: у нормі «{norm}» на {} немає ставки для басейну «{basin}» (пп. 255.5.1 ПКУ)",
                kernel::format_date_ua(date)
            )),
        },
    )
}

/// пп. 255.5.5–255.5.7 ПКУ: the row of the use (and of the kind of water) with its divisor V.
fn use_rate(
    ctx: &dyn engine::BoundedReads,
    water_use: WaterUse,
    kind: Option<WaterKind>,
    name: &str,
    date: NaiveDate,
) -> Result<std::result::Result<WaterPricing, NoRate>> {
    let norm = USE_RATES.code();
    let Some((rows, _)) = USE_RATES.version(ctx, date)? else {
        return Ok(Err(no_version(name, norm, date)));
    };
    let use_code = match water_use {
        WaterUse::Beverages => "BEVERAGES",
        WaterUse::Fishery => "FISHERY",
        WaterUse::MineWater => "MINE_WATER",
        WaterUse::Abstraction
        | WaterUse::Thermal
        | WaterUse::Housing
        | WaterUse::Hydro
        | WaterUse::Transport => {
            return Err(Error::internal(
                "ставка напряму — лише для напоїв, рибництва й шахтної води",
            ));
        }
    };
    let kind_code = kind.map(|k| k.code());
    let row = rows.iter().find(|r| {
        r.water_use == use_code && (r.kind == "ANY" || Some(r.kind.as_str()) == kind_code)
    });
    Ok(match row {
        Some(r) => Ok(WaterPricing {
            rate: rate_of(r.rate),
            divisor: r.divisor.max(1),
            coefficient: None,
        }),
        None => Err(format!(
            "{name}: у нормі «{norm}» на {} немає ставки для напряму {use_code} (пп. 255.5.5–255.5.7 ПКУ)",
            kernel::format_date_ua(date)
        )),
    })
}

fn no_version(name: &str, norm: &str, date: NaiveDate) -> NoRate {
    format!(
        "{name}: норму «{norm}» на {} не задано: додайте її версію в «Нормах законодавства»",
        kernel::format_date_ua(date)
    )
}

/// Whether the card has a document with the limits on the date (пп. 255.11.15 ПКУ): the number of
/// the permit, and an integrated environmental permit only from the day it is such a document
/// (`localtax.water_rent_integrated_permit`, from 08.08.2025).
pub fn has_permit_on(
    ctx: &dyn engine::BoundedReads,
    card: &<WaterSourceData as FieldSet>::Draft,
    date: NaiveDate,
) -> Result<bool> {
    if card
        .permit_number
        .as_deref()
        .is_none_or(|n| n.trim().is_empty())
    {
        return Ok(false);
    }
    Ok(match card.permit_kind {
        Some(PermitKind::IntegratedEnvironmental) => INTEGRATED_PERMIT.in_force(ctx, date)?,
        Some(PermitKind::SpecialWaterUse) | None => true,
    })
}

/// The calculation of the quarter of `doc`: `None` if there is no source or no rate on the date.
pub fn water_calc(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<Option<WaterCalc>> {
    let h = WaterRentHeader::read_draft(&doc.header).strict()?;
    let Some(sid) = h.water_source else {
        return Ok(None);
    };
    let Some(source) = ctx.catalog_item_opt(&sid.id())? else {
        return Ok(None);
    };
    let Ok(pricing) = water_pricing(ctx, &source, doc.date)? else {
        return Ok(None);
    };
    let multiplier = norms::WATER_OVERLIMIT_MULT.get(ctx, doc.date)?;
    let mut earlier: Vec<Document> = Vec::new();
    for d in earlier_in_year::<WaterRentCalc>(ctx, doc)? {
        if WaterRentHeader::read_draft(&d.header)
            .strict()?
            .water_source
            == Some(sid)
        {
            earlier.push(d);
        }
    }
    let mut before = CubicMeters::ZERO;
    for d in &earlier {
        before += WaterRentHeader::read_draft(&d.header)
            .strict()?
            .volume
            // saturate: a blank field of a draft counts as zero, as in the form and in the
            // recalculation
            .unwrap_or_default();
    }
    let previous_amount = match earlier.last() {
        Some(d) => WaterRentHeader::read_draft(&d.header)
            .strict()?
            .cumulative_amount
            // saturate: a blank field of a draft counts as zero, as in the form and in the
            // recalculation
            .unwrap_or_default(),
        None => Amount::ZERO,
    };
    // saturate: a blank field of a draft counts as zero, as in the form and in the
    // recalculation
    let volume = h.volume.unwrap_or_default();
    let card = source.data_draft::<WaterSourceData>().strict()?;
    // пп. 255.11.15 ПКУ: without a permit (a limit), the whole volume counts as above the limit.
    let limit = if has_permit_on(ctx, &card, doc.date)? {
        limit_of(&source, doc.date.year())?
    } else {
        Some(CubicMeters::ZERO)
    };
    Ok(Some(water::calc(
        pricing,
        multiplier,
        before,
        previous_amount,
        volume,
        limit,
    )))
}
