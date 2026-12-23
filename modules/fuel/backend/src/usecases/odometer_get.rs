//! `fuel.odometer.get {org, vehicle, date, excludeDoc?}` — the odometer reading on return of the
//! last posted waybill of a vehicle up to a day, or the reading at the start of accounting.

use crate::documents::waybill::Waybill;
use engine::access::DocAction;
use engine::prelude::*;
use engine::usecase::Access;
use engine::usecase::ErrorCode;

use crate::queries::last_odometer::{self, LastOdometerResult};

engine::input! {
    #[derive(Debug)]
    pub struct LastOdometerInput {
        org: ["required", "uuid"],
        vehicle: ["required", "uuid"],
        date: ["required", "date"],
        excludeDoc: "uuid",
    }
}

pub struct OdometerGet;

impl Query for OdometerGet {
    const NAME: &'static str = "fuel.odometer.get";
    /// A value for the «Подорожній лист» form: needs `READ` on the type.
    const ACCESS: Access = Access::doc::<Waybill>(DocAction::Read);
    const DESCRIPTION: &'static str = "Показник одометра при поверненні в останньому проведеному подорожньому листі ТЗ (або на початок обліку)";
    const LABELS: &'static [(&'static str, &'static str)] = &[
        ("vehicle", "Транспортний засіб"),
        ("excludeDoc", "Документ, який не враховувати"),
    ];
    /// No such vehicle in the organization (1004).
    const ERRORS: &'static [ErrorCode] = &[ErrorCode::NotFound];
    type Speed = engine::usecase::SlowOnLargeData;
    type Input = LastOdometerInput;
    type Output = LastOdometerResult;

    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(
        &self,
        input: LastOdometerInput,
        ctx: &engine::ReadCtx<'_>,
    ) -> Result<LastOdometerResult> {
        last_odometer::last_odometer(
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
