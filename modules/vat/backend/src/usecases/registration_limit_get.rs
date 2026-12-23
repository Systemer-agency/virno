//! `vat.registrationLimit.get {org, date}`: the СЕА ПДВ registration limit (ΣНакл, п. 200¹.3 ПКУ)
//! and its components at the end of a day.

use engine::access::ProcAction;
use engine::prelude::*;
use engine::usecase::Access;
use engine::usecase::ErrorCode;

use crate::sea::{self, SeaBalance};

engine::input! {
    #[derive(Debug)]
    pub struct SeaBalanceInput {
        org: ["required", "uuid"],
        date: ["required", "date"],
    }
}

pub struct RegistrationLimitGet;

impl Query for RegistrationLimitGet {
    const NAME: &'static str = "vat.registrationLimit.get";
    /// A method of the processor «СЕА ПДВ»: `VIEW`.
    const ACCESS: Access = Access::processor("vat.sea", ProcAction::View);
    const DESCRIPTION: &'static str = "Сума ліміту реєстрації в СЕА ПДВ (ΣНакл)";
    /// No such organization (1004).
    const ERRORS: &'static [ErrorCode] = &[ErrorCode::NotFound];
    type Speed = engine::usecase::SlowOnLargeData;
    type Input = SeaBalanceInput;
    type Output = SeaBalance;

    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(&self, input: SeaBalanceInput, ctx: &engine::ReadCtx<'_>) -> Result<SeaBalance> {
        super::require_org(ctx, &input.org)?;
        sea::balance(ctx, &input.org, *input.date)
    }
}
