//! `localtax.calendar.get {org, year}`: the tax calendar of a legal entity's local taxes, with the
//! deadlines of returns and payments and the amounts accrued, paid and owed.

use engine::access::ProcAction;
use engine::prelude::*;
use engine::usecase::Access;
use engine::usecase::ErrorCode;

use crate::queries::calendar::{self, Obligation};

engine::input! {
    #[derive(Debug)]
    pub struct CalendarInput {
        org: ["required", "uuid"],
        year: ["required", "positive_integer"],
    }
}

pub struct CalendarGet;

impl Query for CalendarGet {
    const NAME: &'static str = "localtax.calendar.get";
    /// The method of the processor «Податковий календар місцевих податків»: `VIEW`.
    const ACCESS: Access = Access::processor("localtax.calendarScreen", ProcAction::View);
    const DESCRIPTION: &'static str = "Податковий календар місцевих податків юридичної особи: строки декларацій і сплати, нараховано, сплачено, борг";
    const LABELS: &'static [(&'static str, &'static str)] = &[("year", "Рік")];
    /// An unknown organization or community; a norm of the legislation not set on the date.
    const ERRORS: &'static [ErrorCode] = &[ErrorCode::NotFound, ErrorCode::Business];
    type Speed = engine::usecase::SlowOnLargeData;
    type Input = CalendarInput;
    type Output = Vec<Obligation>;

    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(&self, input: CalendarInput, ctx: &engine::ReadCtx<'_>) -> Result<Vec<Obligation>> {
        super::require_org(ctx, &input.org)?;
        calendar::calendar(ctx, &input.org, super::year(input.year)?)
    }
}
