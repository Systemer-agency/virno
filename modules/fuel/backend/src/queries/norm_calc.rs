//! `fuel.norm.calculate`: the norm of a trip by the order in force on the date (the panel «Розрахунок
//! норми» of the waybill form), by the formulas of the МР ([`crate::domain::norms`]).

use engine::notice::{Notice, Notices};
use engine::prelude::*;
use schemars::JsonSchema;
use serde::Serialize;

use kernel::{Hours, Percent};

use crate::domain::coefficients::CoefficientCode;
use crate::domain::norms::{self, Km, NormInput, PerHundredKm, Segment, SegmentKind, Tkm};
use crate::model::catalogs::load_vehicle;
use crate::model::norms_in_force::norms_on;
use crate::model::policy::FuelPolicy;
use crate::rules::notices::FuelNotice;

/// A segment of `fuel.norm.calculate`.
#[derive(Debug, Clone)]
pub struct RouteInput {
    /// The kind of the segment (`None` if it is not a kind of the module; the segment is then
    /// skipped).
    pub kind: Option<SegmentKind>,
    pub km: Km,
    pub tkm: Option<Tkm>,
    /// The coefficient of the segment (`None` if there is none or the module does not know the
    /// code).
    pub extra: Option<CoefficientCode>,
}

/// A row of `fuel.norm.calculate`.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "FuelNormCalcRow")]
pub struct NormCalcRow {
    /// `ROUTE`, `EQUIPMENT` or `HEATER`.
    pub part: &'static str,
    /// The kind of the segment of a route row: `CITY`, `OUTSIDE` or `OFFROAD`.
    pub kind: Option<&'static str>,
    #[schemars(with = "Decimal")]
    pub km: Km,
    #[schemars(with = "Decimal")]
    pub tkm: Tkm,
    /// The total correction K (Kс of the equipment), %; `null` for the heater.
    #[schemars(with = "Option<Decimal>")]
    pub percent: Option<Percent>,
    /// The formula with the numbers: «0,01 × 8,0 × 120 × (1 + 0,01 × 15) = 11,04».
    pub formula: String,
    /// Litres to 0,001.
    pub qty: Qty,
}

/// `fuel.norm.calculate`.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "FuelNormCalc")]
pub struct NormCalcResult {
    /// Hs of the order, l / 100 km; `null` without an order in force.
    #[schemars(with = "Option<Decimal>")]
    pub base_norm: Option<PerHundredKm>,
    pub rows: Vec<NormCalcRow>,
    /// The norm of the trip rounded to the decimals of the policy.
    pub norm_qty: Qty,
    /// The norm order in force.
    pub order_id: Option<Id>,
    /// The notices of the catalogue `fuel`: no norm order in force, a segment without mileage.
    pub warnings: Notices,
}

/// A trip whose norm `fuel.norm.calculate` computes: the vehicle, the date of the order in force,
/// the segments and the hours of the equipment and of the heater.
#[derive(Debug, Clone)]
pub struct NormCalcRequest {
    pub vehicle: engine::typed::Ref<engine::core_catalogs::Vehicle>,
    pub date: Date,
    pub routes: Vec<RouteInput>,
    pub equipment_hours: Option<Hours>,
    pub heater_hours: Option<Hours>,
    pub heater_percent: Option<Percent>,
}

/// The norm of a trip of the organization `org` by the order in force on its date.
pub fn norm_calc(
    ctx: &engine::ReadCtx<'_>,
    org: &Id,
    req: &NormCalcRequest,
) -> Result<NormCalcResult> {
    let (vehicle, date, routes) = (req.vehicle, req.date, &req.routes);
    let v = load_vehicle(ctx, org, vehicle)?;
    let policy = FuelPolicy::of(ctx, org, date)?;
    let Some(n) = norms_on(ctx, org, vehicle, date)? else {
        return Ok(NormCalcResult {
            base_norm: None,
            rows: Vec::new(),
            norm_qty: Qty::ZERO,
            order_id: None,
            warnings: Notice::new(
                FuelNotice::NormOrderMissing,
                format!(
                    "Немає норми витрати палива для «{}» на {}: проведіть наказ про норми витрат палива",
                    v.item.name,
                    kernel::format_date_ua(date)
                ),
            )
            .at("vehicle")
            .into(),
        });
    };
    let mut warnings = Notices::default();
    let segments: Vec<Segment> = routes
        .iter()
        .enumerate()
        .filter_map(|(i, r)| {
            let kind = r.kind?;
            if !r.km.is_positive() {
                warnings.put(
                    Notice::new(
                        FuelNotice::RouteMileageNotPositive,
                        format!("Маршрут, рядок {}: пробіг має бути більшим за нуль", i + 1),
                    )
                    .at(format!("routes[{i}].km")),
                );
                return None;
            }
            Some(Segment {
                kind,
                km: r.km,
                // saturate: blank transport work of a route counts as none
                tkm: r.tkm.unwrap_or_default(),
                extra: r.extra,
            })
        })
        .collect();
    let input = NormInput {
        formula: v.formula,
        norm: n.norm.clone(),
        coefficients: n.on(date),
        segments,
        // Missing hours count as none (the equipment and the heater did not work).
        // saturate: blank equipment hours count as none
        equipment_hours: req.equipment_hours.unwrap_or_default(),
        // saturate: blank heater hours count as none
        heater_hours: req.heater_hours.unwrap_or_default(),
        // saturate: a blank heater percent counts as none
        heater_percent: req.heater_percent.unwrap_or_default(),
    };
    let r = norms::compute(&input, policy.norm_decimals);
    Ok(NormCalcResult {
        base_norm: Some(n.norm.base.normalized()),
        rows: r
            .rows
            .iter()
            .map(|row| NormCalcRow {
                part: row.part.code(),
                kind: row.kind.map(SegmentKind::code),
                km: row.km.normalized(),
                tkm: row.tkm.normalized(),
                percent: row.percent.map(|p| Percent::new(p.value().normalize())),
                formula: row.formula.clone(),
                qty: row.qty,
            })
            .collect(),
        norm_qty: r.total,
        order_id: n.order,
        warnings,
    })
}
