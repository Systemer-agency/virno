//! `fuel.tankBalance.get {org, vehicle, date, excludeDoc?}` — the fuel in the tank of a vehicle at the
//! end of a day (without the movements of the document being edited) and the last posted
//! waybill up to that day.

use crate::documents::waybill::Waybill;
use engine::access::DocAction;
use engine::prelude::*;
use engine::usecase::Access;
use engine::usecase::ErrorCode;

use crate::queries::tank_state::{self, TankState};

engine::input! {
    #[derive(Debug)]
    pub struct TankBalanceInput {
        org: ["required", "uuid"],
        vehicle: ["required", "uuid"],
        date: ["required", "date"],
        excludeDoc: "uuid",
    }
}

pub struct TankBalanceGet;

impl Query for TankBalanceGet {
    const NAME: &'static str = "fuel.tankBalance.get";
    /// A value for the «Подорожній лист» form: needs `READ` on the type.
    const ACCESS: Access = Access::doc::<Waybill>(DocAction::Read);
    const DESCRIPTION: &'static str =
        "Залишок пального в баку ТЗ на кінець дня і останній проведений подорожній лист";
    const LABELS: &'static [(&'static str, &'static str)] = &[
        ("vehicle", "Транспортний засіб"),
        ("excludeDoc", "Документ, який не враховувати"),
    ];
    /// No such vehicle in the organization (1004).
    const ERRORS: &'static [ErrorCode] = &[ErrorCode::NotFound];
    type Speed = engine::usecase::SlowOnLargeData;
    type Input = TankBalanceInput;
    type Output = TankState;

    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(&self, input: TankBalanceInput, ctx: &engine::ReadCtx<'_>) -> Result<TankState> {
        tank_state::tank_state(
            ctx,
            &input.org,
            engine::typed::Ref::new(*input.vehicle),
            *input.date,
            input
                .exclude_doc
                .map(|d| engine::typed::AnyDocRef(Valid::into_inner(d))),
        )
    }
}
