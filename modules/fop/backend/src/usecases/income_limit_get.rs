//! `fop.incomeLimit.get {org, date?}` — use of the income limit of the group from 1 January to a date
//! (п. 291.4 ПКУ): limit, income, remaining, share, date of the excess and of the
//! mandatory transition.

use engine::prelude::*;
use engine::usecase::Access;
use engine::usecase::ErrorCode;

use crate::model::rates::YearRates;
use crate::model::status::Timeline;
use crate::queries::limit::{self, LimitState};

engine::input! {
    #[derive(Debug)]
    pub struct LimitInput {
        org: ["required", "uuid"],
        date: ["date"],
    }
}

pub struct IncomeLimitGet;

impl Query for IncomeLimitGet {
    const NAME: &'static str = "fop.incomeLimit.get";
    /// The data of the report «Ліміт доходу платника єдиного податку» (the baseline of the access
    /// plan).
    const ACCESS: Access = Access::report_of("fop.limit_monitor");
    const DESCRIPTION: &'static str =
        "Ліміт доходу платника єдиного податку: дохід з початку року, залишок, дата перевищення";
    /// No such organization (1004).
    const ERRORS: &'static [ErrorCode] = &[ErrorCode::NotFound];
    type Speed = engine::usecase::SlowOnLargeData;
    type Input = LimitInput;
    type Output = LimitState;

    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(&self, input: LimitInput, ctx: &engine::ReadCtx<'_>) -> Result<LimitState> {
        super::require_org(ctx, &input.org)?;
        let date = input
            .date
            .map(Valid::into_inner)
            .unwrap_or_else(|| ctx.today());
        let t = Timeline::load(ctx, &input.org)?;
        let rates = YearRates::load(ctx, kernel::Year::of(date))?;
        limit::limit_state(ctx, &input.org, &t, &rates, kernel::Year::of(date), date)
    }
}
