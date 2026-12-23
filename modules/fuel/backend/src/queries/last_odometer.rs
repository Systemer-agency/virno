//! `fuel.odometer.get`: the odometer on return of the last posted waybill of a vehicle up to a
//! day, or the reading at the start of accounting.

use engine::prelude::*;
use schemars::JsonSchema;
use serde::Serialize;

use engine::core_catalogs::Vehicle;
use engine::typed::{AnyDocRef, Ref, TypedRow};

use super::waybills::{WaybillRef, vehicle_waybills};
use crate::documents::waybill::WaybillHeader;
use crate::domain::norms::Odometer;
use crate::model::catalogs::{VehicleFuelData, load_vehicle};

/// Where the reading of [`LastOdometerResult`] comes from.
// The values are `UPPER_SNAKE_CASE`, like every enumeration of the API. The answer is never stored,
// so no database holds the former lower-case texts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
#[schemars(rename = "FuelOdometerSource")]
pub enum OdometerSource {
    /// The odometer on return of the last posted waybill.
    Waybill,
    /// The reading at the start of accounting (the card of the vehicle).
    Start,
    /// Neither.
    #[serde(rename = "NONE")]
    NoReading,
}

/// `fuel.odometer.get`.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "FuelLastOdometer")]
pub struct LastOdometerResult {
    /// Km; `null` without a waybill or a reading at the start of accounting.
    #[schemars(with = "Option<Decimal>")]
    pub odometer: Option<Odometer>,
    /// `WAYBILL` or `START` (the reading at the start of accounting); `NONE` without either.
    pub source: OdometerSource,
    /// The waybill the reading comes from.
    pub waybill: Option<WaybillRef>,
}

/// The last odometer reading of a vehicle up to `date` (`exclude` is the document being edited).
pub fn last_odometer(
    ctx: &engine::ReadCtx<'_>,
    org: &Id,
    vehicle: Ref<Vehicle>,
    date: Date,
    exclude: Option<AnyDocRef>,
) -> Result<LastOdometerResult> {
    let v = load_vehicle(ctx, org, vehicle)?;
    let last = vehicle_waybills(ctx, org, vehicle, exclude)?
        .into_iter()
        .rev()
        .find(|d| d.date <= date);
    if let Some(d) = last
        && let Some(o) = d.header.read(WaybillHeader::F.odometer_in)?
    {
        return Ok(LastOdometerResult {
            odometer: Some(o.normalized()),
            source: OdometerSource::Waybill,
            waybill: Some(WaybillRef::of(&d)),
        });
    }
    let start = v.item.data.read(VehicleFuelData::F.odometer_start)?;
    Ok(LastOdometerResult {
        odometer: start.map(|d| d.normalized()),
        source: if start.is_some() {
            OdometerSource::Start
        } else {
            OdometerSource::NoReading
        },
        waybill: None,
    })
}
