//! `fop.calendar.get {org, year}` — the tax calendar of a single tax payer: ЄП, ВЗ, ЄСВ, ПДФО and
//! declarations with deadlines, the amounts accrued and paid, and the balance.

use engine::prelude::*;
use engine::usecase::Access;
use engine::usecase::ErrorCode;

use crate::queries::obligations::Obligation;

engine::input! {
    #[derive(Debug)]
    pub struct CalendarInput {
        org: ["required", "uuid"],
        year: ["required", "positive_integer"],
    }
}

pub struct CalendarGet;

impl Query for CalendarGet {
    const NAME: &'static str = "fop.calendar.get";
    /// The data of the report «Податковий календар платника єдиного податку» (its panel calls it).
    const ACCESS: Access = Access::report_of("fop.tax_calendar");
    const DESCRIPTION: &'static str =
        "Податковий календар платника єдиного податку: строки, нараховано, сплачено";
    const LABELS: &'static [(&'static str, &'static str)] = &[("year", "Рік")];
    /// No such organization (1004); a year before 01.01.2016, for which the program does not
    /// calculate the contribution (1006).
    const ERRORS: &'static [ErrorCode] = &[ErrorCode::NotFound, ErrorCode::Business];
    /// The answer remembered (M3 Memo, [`super::kept`]); a computation only when it must be
    /// computed again.
    type Speed = engine::usecase::FastOrComputes;
    type Input = CalendarInput;
    /// The obligations ([`Obligation`]) as kept.
    type Output = Value;

    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<Vec<Obligation>>()
    }

    fn execute<'c>(
        &self,
        input: CalendarInput,
        phase: &'c engine::usecase::Phase<'c>,
    ) -> Result<engine::usecase::FastOrComputesAnswer<Value>> {
        engine::verdict::escalation::fast_or_computes(phase, |ctx| {
            super::require_org(ctx, &input.org)?;
            let year = crate::domain::calendar::year_field(input.year, "year", "Некоректний рік")?;
            super::kept::calendar(ctx, &input.org, year)
        })
    }
}
