//! Everything a waybill computes from the database state before it (its own movements excluded),
//! shared by `fill`, the checks, the posting, the closing check and the recalculation of waybills:
//!
//! * the fuel in the tank on departure (`fuelOut`) — the book quantity in the tank after the
//!   previous posted waybill of the vehicle, or at the start of the day for the first one;
//! * «Заправлено» (`refuelQty`) — everything received into the tank after the previous waybill plus
//!   the refuel rows of the waybill;
//! * the norm by the formulas of the МР, segment by segment ([`crate::domain::norms`]), from the
//!   order in force on the date of departure ([`crate::model::norms_in_force`]);
//! * the consumption and the part above the norm or the saving ([`crate::domain::consumption`]).

use engine::kinds::{Item, Warehouse};
use engine::prelude::*;
use engine::registers::RegKey;
use engine::stock::register::StockRecord;
use engine::typed::{AnyDocRef, DimValue, FieldSet, Ref, ResourceValue, TypedRow};
use kernel::Percent;

use super::meta::{NormCalcLine, T, WaybillHeader};
use crate::domain::consumption;
use crate::domain::norms::{self, Km, NormInput, NormResult, Odometer, PerHundredKm, Segment, Tkm};
use crate::model::catalogs::{FuelVehicle, VehicleFuelData};
use crate::model::norms_in_force::{NormsInForce, norms_on};
use crate::model::policy::{FuelPolicy, WriteoffMethod};
use crate::queries::waybills::vehicle_waybills;

/// The moment a waybill looks at the chain: its own once saved, the end of its day for a new one
/// (the core's `engine::stock::stock_moment`).
pub use engine::stock::stock_moment as doc_moment;

/// Everything a waybill computes, shared by `fill`, the checks, the posting, the closing check
/// and the recalculation of waybills.
#[derive(Debug, Clone)]
pub struct Calc {
    pub vehicle: Option<FuelVehicle>,
    pub tank: Option<Ref<Warehouse>>,
    pub fuel: Option<Ref<Item>>,
    pub prev: Option<Document>,
    pub next: Option<Document>,
    /// Book quantity in the tank right before the waybill.
    pub before: Qty,
    pub fuel_out: Qty,
    pub refuel_rows: Qty,
    pub refuel_qty: Qty,
    pub mileage: Option<Km>,
    pub km: Km,
    pub tkm: Tkm,
    pub norms: Option<NormsInForce>,
    pub result: Option<NormResult>,
    pub norm_qty: Qty,
    pub fuel_in: Option<Qty>,
    pub actual: Option<Qty>,
    pub over: Qty,
    pub economy: Qty,
    pub policy: FuelPolicy,
    /// Odometer on return of the previous waybill (or at the start of accounting) and where it
    /// comes from.
    pub odometer_prev: Option<(Odometer, Option<Document>)>,
}

/// Segments of the route with a known kind and a positive distance.
fn segments(doc: &Document) -> Result<Vec<Segment>> {
    Ok(doc
        .table_draft(T.routes)
        .strict()?
        .into_iter()
        .filter_map(|r| {
            let km = r.km.filter(|k| k.is_positive())?;
            Some(Segment {
                kind: r.kind?,
                km,
                // saturate: blank transport work of a route counts as none
                tkm: r.tkm.unwrap_or_default(),
                extra: r.extra_code,
            })
        })
        .collect())
}

/// The fuel in the tank as the core stock holds it: the quantity of a balance row.
fn stock_qty(row: &RegRow) -> Result<Qty> {
    <Qty as ResourceValue>::get(row, StockRecord::F.qty.name())
}

/// Computes a waybill from the database state before it (its own movements excluded).
pub fn compute(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<Calc> {
    let f = WaybillHeader::F;
    let mut c = Calc {
        vehicle: None,
        tank: None,
        fuel: None,
        prev: None,
        next: None,
        before: Qty::ZERO,
        fuel_out: Qty::ZERO,
        refuel_rows: Qty::ZERO,
        refuel_qty: Qty::ZERO,
        mileage: None,
        km: Km::default(),
        tkm: Tkm::default(),
        norms: None,
        result: None,
        norm_qty: Qty::ZERO,
        fuel_in: None,
        actual: None,
        over: Qty::ZERO,
        economy: Qty::ZERO,
        policy: FuelPolicy::of(ctx, &doc.org, doc.date)?,
        odometer_prev: None,
    };
    let Some(vehicle_ref) = doc.header.read(f.vehicle)? else {
        return Ok(c);
    };
    let Some(vehicle) = FuelVehicle::load(ctx, &vehicle_ref.id())? else {
        return Ok(c);
    };
    c.tank = vehicle.tank;
    c.fuel = vehicle.fuel;
    let moment = doc_moment(doc);
    let chain = vehicle_waybills(ctx, &doc.org, vehicle_ref, Some(AnyDocRef(doc.id)))?;
    c.prev = chain.iter().rev().find(|d| d.moment() < moment).cloned();
    c.next = chain.iter().find(|d| d.moment() > moment).cloned();
    let exclude = Exclude::recorder(doc.id);
    if let (Some(tank), Some(fuel)) = (c.tank, c.fuel) {
        // The tank is the warehouse, the first dimension of the stock, so this is one key.
        let s = StockRecord::F;
        let key = RegKey::of(tank.dim_text()).eq(s.item.name(), fuel.dim_text());
        let at_out = match &c.prev {
            Some(p) => MomentBound::Through(p.moment()),
            None => MomentBound::start_of_day(doc.date),
        };
        c.fuel_out = stock_qty(&ctx.key_balance_total_excluding(
            StockRecord::CODE,
            &doc.org,
            at_out,
            &key,
            &exclude,
        )?)?;
        c.before = stock_qty(&ctx.key_balance_total_excluding(
            StockRecord::CODE,
            &doc.org,
            MomentBound::Before(moment),
            &key,
            &exclude,
        )?)?;
    }
    c.refuel_rows = doc
        .table_draft(T.refuels)
        .strict()?
        .iter()
        // saturate: a blank field of a draft counts as zero, as in the form and in the
        // recalculation
        .map(|r| r.qty.unwrap_or(Qty::ZERO))
        .filter(|q| q.is_positive())
        .sum();
    c.refuel_qty = c.before - c.fuel_out + c.refuel_rows;
    c.odometer_prev = match &c.prev {
        Some(p) => p.header.read(f.odometer_in)?.map(|o| (o, Some(p.clone()))),
        None => vehicle
            .item
            .data
            .read(VehicleFuelData::F.odometer_start)?
            .map(|o| (o, None)),
    };
    if let (Some(out), Some(inn)) = (
        doc.header.read(f.odometer_out)?,
        doc.header.read(f.odometer_in)?,
    ) {
        c.mileage = Some(out.distance_to(inn));
    }
    let segs = segments(doc)?;
    c.km = segs.iter().map(|s| s.km).sum();
    c.tkm = segs.iter().map(|s| s.tkm).sum();
    c.norms = norms_on(ctx, &doc.org, vehicle_ref, doc.date)?;
    if let Some(n) = &c.norms {
        let input = NormInput {
            formula: vehicle.formula,
            norm: n.norm.clone(),
            coefficients: n.on(doc.date),
            segments: segs,
            // saturate: blank equipment hours count as none
            equipment_hours: doc.header.read(f.equipment_hours)?.unwrap_or_default(),
            // saturate: blank heater hours count as none
            heater_hours: doc.header.read(f.heater_hours)?.unwrap_or_default(),
            // saturate: a blank heater percent counts as none
            heater_percent: doc.header.read(f.heater_percent)?.unwrap_or_default(),
        };
        let r = norms::compute(&input, c.policy.norm_decimals);
        c.norm_qty = r.total;
        c.result = Some(r);
    }
    // The fuel left on return is read only when the driver enters it.
    let entered = match c.policy.writeoff_method {
        WriteoffMethod::Actual => doc.header.read(f.fuel_in)?,
        WriteoffMethod::Basis => None,
    };
    let k = consumption::of(
        c.policy.writeoff_method,
        c.fuel_out + c.refuel_qty,
        c.norm_qty,
        c.result.is_some(),
        entered,
    );
    c.fuel_in = k.fuel_in;
    c.actual = k.actual;
    c.over = k.over;
    c.economy = k.economy;
    c.vehicle = Some(vehicle);
    Ok(c)
}

/// Writes the computed fields into the document.
pub fn apply(doc: &mut Document, c: &Calc) {
    let f = WaybillHeader::F;
    let h = &mut doc.header;
    h.write_opt(f.fuel_item, c.fuel);
    h.write_opt(f.tank, c.tank);
    h.write_opt(f.mileage, c.mileage.map(Km::normalized));
    h.write(f.tkm, c.tkm.normalized());
    h.write(f.fuel_out, c.fuel_out);
    h.write(f.refuel_qty, c.refuel_qty);
    match c.policy.writeoff_method {
        WriteoffMethod::Basis => h.write_opt(f.fuel_in, c.fuel_in),
        // the driver enters it
        WriteoffMethod::Actual => {}
    }
    h.write_opt(
        f.base_norm,
        c.norms.as_ref().map(|n| n.norm.base.normalized()),
    );
    h.write(f.norm_qty, c.norm_qty);
    h.write_opt(f.actual_qty, c.actual);
    h.write(f.over_norm_qty, c.over);
    h.write(f.economy_qty, c.economy);
    let rows = doc.rows_mut(T.norm_calc.name());
    rows.clear();
    if let Some(r) = &c.result {
        for row in &r.rows {
            let mut out = Row::new();
            NormCalcLine {
                part: Some(row.part),
                kind: row.kind,
                km: (!row.km.is_zero()).then(|| row.km.normalized()),
                tkm: (!row.tkm.is_zero()).then(|| row.tkm.normalized()),
                percent: row.percent.map(|p| Percent::new(p.value().normalize())),
                formula: Some(row.formula.clone()),
                qty: Some(row.qty),
            }
            .write(&mut out);
            rows.push(out);
        }
    }
    // The litres are header fields; the form totals are not repeated.
    doc.totals.clear();
}

/// The values a recalculation may change: compared by the closing check and
/// `fuel.waybill.repost`.
#[derive(Debug, Clone, PartialEq)]
pub struct Snapshot {
    pub fuel_out: Option<Qty>,
    pub refuel_qty: Option<Qty>,
    pub fuel_in: Option<Qty>,
    pub norm_qty: Option<Qty>,
    pub actual: Option<Qty>,
    pub base_norm: Option<PerHundredKm>,
    pub calc: Vec<Option<Qty>>,
}

impl Snapshot {
    pub fn of(doc: &Document) -> Result<Snapshot> {
        let h = WaybillHeader::read_draft(&doc.header).strict()?;
        Ok(Snapshot {
            fuel_out: h.fuel_out,
            refuel_qty: h.refuel_qty,
            fuel_in: h.fuel_in,
            norm_qty: h.norm_qty,
            actual: h.actual_qty,
            base_norm: h.base_norm.map(PerHundredKm::normalized),
            calc: doc
                .table_draft(T.norm_calc)
                .strict()?
                .into_iter()
                .map(|r| r.qty)
                .collect(),
        })
    }

    /// Whether the norm (not the tank) differs.
    pub fn norm_differs(&self, other: &Snapshot) -> bool {
        self.norm_qty != other.norm_qty
            || self.base_norm != other.base_norm
            || self.calc != other.calc
    }
}
