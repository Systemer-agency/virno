//! `fuel.tankBalance.get`: the fuel in the tank of a vehicle at the end of a day (without the
//! movements of the document being edited) and the last posted waybill up to that day.

use engine::prelude::*;
use schemars::JsonSchema;
use serde::Serialize;

use engine::core_catalogs::Vehicle;
use engine::stock::register::StockRecord;
use engine::typed::{AnyDocRef, Ref, ResourceValue};

use super::waybills::{WaybillRef, vehicle_waybills};
use crate::model::catalogs::load_vehicle;

/// `fuel.tankBalance.get`.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "FuelTankState")]
pub struct TankState {
    /// The tank of the vehicle (a place of the kind «Бак ТЗ»).
    pub tank: Option<Id>,
    /// The fuel of the vehicle.
    pub item: Option<Id>,
    /// Litres in the tank at the end of the day.
    pub qty: Qty,
    /// Their cost.
    pub amount: Amount,
    /// The last posted waybill of the vehicle up to the day.
    pub after_waybill: Option<WaybillRef>,
}

/// The fuel in the tank of a vehicle at the end of `date` (`exclude` is the document being edited).
pub fn tank_state(
    ctx: &engine::ReadCtx<'_>,
    org: &Id,
    vehicle: Ref<Vehicle>,
    date: Date,
    exclude: Option<AnyDocRef>,
) -> Result<TankState> {
    let v = load_vehicle(ctx, org, vehicle)?;
    let at = MomentBound::end_of_day(date);
    let (mut qty, mut amount) = (Qty::ZERO, Amount::ZERO);
    if let (Some(tank), Some(fuel)) = (v.tank, v.fuel) {
        let ex = match exclude {
            Some(id) => Exclude::recorder(id.id()),
            None => Exclude::none(),
        };
        let s = StockRecord::F;
        let row = ctx.balance_total_excluding(
            StockRecord::CODE,
            org,
            at,
            &DimFilter::new().dim(s.warehouse, &tank).dim(s.item, &fuel),
            &ex,
        )?;
        qty = <Qty as ResourceValue>::get(&row, s.qty.name())?;
        amount = <Amount as ResourceValue>::get(&row, s.amount.name())?;
    }
    let after = vehicle_waybills(ctx, org, vehicle, exclude)?
        .into_iter()
        .rev()
        .find(|d| d.date <= date)
        .map(|d| WaybillRef::of(&d));
    Ok(TankState {
        tank: v.tank.map(|t| t.id()),
        item: v.fuel.map(|f| f.id()),
        qty,
        amount,
        after_waybill: after,
    })
}
