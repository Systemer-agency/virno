//! `fuel.norm.calculate {org, vehicle, date, routes, equipmentHours?, heaterHours?, heaterPercent?}` —
//! the norm of a trip by the order in force on the date (the panel «Розрахунок норми» of the
//! waybill form).

use crate::documents::waybill::Waybill;
use engine::access::DocAction;
use engine::prelude::*;
use engine::usecase::Access;
use engine::usecase::ErrorCode;

use kernel::{Hours, Percent};

use crate::domain::coefficients::CoefficientCode;
use crate::domain::norms::{Km, SegmentKind, Tkm};
use crate::queries::norm_calc::{self, NormCalcResult, RouteInput};

engine::input! {
    #[derive(Debug)]
    pub struct NormCalcInput {
        org: ["required", "uuid"],
        vehicle: ["required", "uuid"],
        date: ["required", "date"],
        routes: [{"list_of_objects": {
            kind: ["required", {"one_of": SegmentKind}],
            km: ["required", "number"],
            tkm: "number",
            extraCode: "string",
        }}],
        equipmentHours: "number",
        heaterHours: "number",
        heaterPercent: "number",
    }
}

pub struct NormCalculate;

impl Query for NormCalculate {
    const NAME: &'static str = "fuel.norm.calculate";
    /// A calculation for the «Подорожній лист» form: needs `READ` on the type.
    const ACCESS: Access = Access::doc::<Waybill>(DocAction::Read);
    const DESCRIPTION: &'static str =
        "Розрахунок норми витрати палива за наказом, чинним на дату, за ділянками маршруту";
    const LABELS: &'static [(&'static str, &'static str)] = &[
        ("vehicle", "Транспортний засіб"),
        ("routes", "Маршрут"),
        ("routes.kind", "Вид ділянки"),
        ("routes.km", "Пробіг, км"),
        ("routes.tkm", "Ткм"),
        ("routes.extraCode", "Коефіцієнт ділянки"),
        ("equipmentHours", "Робота спецобладнання, год"),
        ("heaterHours", "Робота обігрівача, год"),
        ("heaterPercent", "Потужність обігрівача, %"),
    ];
    /// No such vehicle in the organization (1004).
    const ERRORS: &'static [ErrorCode] = &[ErrorCode::NotFound];
    type Speed = engine::usecase::SlowOnLargeData;
    type Input = NormCalcInput;
    type Output = NormCalcResult;

    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(&self, input: NormCalcInput, ctx: &engine::ReadCtx<'_>) -> Result<NormCalcResult> {
        let routes: Vec<RouteInput> = input
            .routes
            // saturate: a request without routes has none
            .unwrap_or_default()
            .into_iter()
            .map(|r| RouteInput {
                kind: Some(r.kind.get()),
                km: Km::new(*r.km),
                tkm: r.tkm.map(|t| Tkm::new(t.into_inner())),
                extra: r.extra_code.as_deref().and_then(CoefficientCode::parse),
            })
            .collect();
        norm_calc::norm_calc(
            ctx,
            &input.org,
            &norm_calc::NormCalcRequest {
                vehicle: engine::typed::Ref::new(*input.vehicle),
                date: *input.date,
                routes,
                equipment_hours: input.equipment_hours.map(|h| Hours::new(h.into_inner())),
                heater_hours: input.heater_hours.map(|h| Hours::new(h.into_inner())),
                heater_percent: input.heater_percent.map(|p| Percent::new(p.into_inner())),
            },
        )
    }
}
