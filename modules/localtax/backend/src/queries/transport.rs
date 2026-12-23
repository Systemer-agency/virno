//! The transport tax on an organization's passenger cars from the database: the year's rate for the
//! arithmetic of [`crate::domain::transport`].

use engine::notice::Notice;
use engine::prelude::*;
use engine::typed::Ref;
use kernel::Year;

use crate::domain::transport::{self, CarYear};
use crate::model::catalogs::TerritorialCommunity;
use crate::model::norms::{self, TransportObjectRule};
use crate::model::objects::{self, Car};
use crate::rules::notices::LocaltaxNotice;

/// What the object of the transport tax is in `year` (пп. 267.2.1 ПКУ; the norm
/// `localtax.transport_object_rule` on 1 January). `None` if there is no transport tax in the year
/// (before 01.01.2015, [`norms::TRANSPORT_BEFORE_2015`]).
pub fn object_of(ctx: &dyn PostingReads, year: Year) -> Result<Option<transport::Object>> {
    let jan1 = year.first_day();
    Ok(match norms::TRANSPORT_OBJECT_RULE.on(ctx, jan1)? {
        None => None,
        Some(TransportObjectRule::EngineVolume) => {
            // The volume is the criterion of this rule (2015): a year of the rule without it is a
            // hole in the data, named by the error of the norm.
            let Some(cc) = norms::TRANSPORT_ENGINE_CC_MIN.on(ctx, jan1)? else {
                return Err(Error::business(format!(
                    "Норму «{}» на {} не задано: додайте її версію в «Нормах законодавства»",
                    norms::TRANSPORT_ENGINE_CC_MIN.code(),
                    kernel::format_date_ua(jan1)
                )));
            };
            Some(transport::Object::EngineOver { cc })
        }
        Some(TransportObjectRule::MarketValueList) => Some(transport::Object::MarketValueList),
    })
}

/// Whether the transport tax exists in `year` (from 01.01.2015, ст. 267 ПКУ у ред. Закону
/// № 71-VIII).
pub fn in_force(ctx: &dyn PostingReads, year: Year) -> Result<bool> {
    Ok(norms::TRANSPORT_OBJECT_RULE
        .on(ctx, year.first_day())?
        .is_some())
}

/// The car for `year`: `None` if it is not an object of the tax in the year (by its engine volume,
/// or because it is not marked as on the Ministry of Economy's list) or is not taxed in any month.
pub fn car_year(ctx: &dyn PostingReads, car: &Car, year: Year) -> Result<Option<CarYear>> {
    let jan1 = year.first_day();
    // Before 01.01.2015 there was no transport tax: no object, no amount.
    let (Some(age), Some(object), Some(rate)) = (
        norms::TRANSPORT_CAR_AGE_YEARS.on(ctx, jan1)?,
        object_of(ctx, year)?,
        norms::TRANSPORT_RATE.on(ctx, jan1)?,
    ) else {
        return Ok(None);
    };
    let owned = match transport::taxed_months(car, year, age, object) {
        Ok(Some(owned)) => owned,
        Ok(None) => return Ok(None),
        Err(transport::NoEngineVolume) => {
            return Err(Error::business(format!(
                "{}: для транспортного податку за {} рік потрібен об'єм двигуна (пп. 267.2.1 ПКУ в ред. до 01.01.2016 — об'єкт за об'ємом понад {} куб. см)",
                car.name,
                year.get(),
                match object {
                    transport::Object::EngineOver { cc } => cc,
                    transport::Object::MarketValueList => 0,
                }
            )));
        }
    };
    Ok(Some(transport::car_year(car, year, owned, rate)))
}

/// The transport tax by car for a year, limited to one community if given, with the notices. A year
/// before 2015 has no rows; if the organization has a car then, it has the notice
/// [`norms::TRANSPORT_BEFORE_2015`].
pub fn transport_rows(
    ctx: &ReadCtx<'_>,
    org: &Id,
    year: Year,
    community: Option<Ref<TerritorialCommunity>>,
) -> Result<(Vec<CarYear>, Vec<Notice>)> {
    let mut out = Vec::new();
    let mut notices = Vec::new();
    let in_force = in_force(ctx, year)?;
    for car in objects::cars(ctx, org)? {
        if community.is_some_and(|c| c != car.community) {
            continue;
        }
        if !in_force {
            if notices.is_empty() {
                notices.push(Notice::new(
                    LocaltaxNotice::TransportNotComputed,
                    norms::TRANSPORT_BEFORE_2015,
                ));
            }
            continue;
        }
        if let Some(y) = car_year(ctx, &car, year)? {
            out.push(y);
        }
    }
    Ok((out, notices))
}
