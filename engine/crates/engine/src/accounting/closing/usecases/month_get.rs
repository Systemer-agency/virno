//! `closing.month.get {org, period, diagnosticsOnly?}`: the closing state of one month with its
//! steps: the outcome, entries and diagnostics of each step (for a month not closed yet, the steps
//! it would run, all pending). The months of a year without their steps come from
//! `closing.month.list`. `diagnosticsOnly: true` keeps only the steps that have diagnostics or
//! ended with an error, without their entries; `summary` still counts every step.

use crate::prelude::*;

use super::month_preview::{DIAGNOSTICS_ONLY, DIAGNOSTICS_ONLY_HINT, MonthStepsInput};
use crate::accounting::closing::orchestrator::{MonthState, diagnostics_only, screen_month_state};

pub struct ClosingMonthGet;

impl Query for ClosingMonthGet {
    const NAME: &'static str = "closing.month.get";
    /// Reading the state of a month needs `VIEW` of «Закриття місяця і року» (`closing_view`).
    const ACCESS: crate::usecase::Access = crate::usecase::Access::processor(
        crate::accounting::closing::sections::MONTH_PROCESSOR,
        crate::platform::access::ProcAction::View,
    );
    const DESCRIPTION: &'static str =
        "Стан закриття місяця з кроками: результат, проводки й діагностики кожного кроку";
    const SINCE: &'static str = crate::usecase::API_NEXT;
    const LABELS: &'static [(&'static str, &'static str)] = &[DIAGNOSTICS_ONLY];
    const HINTS: &'static [(&'static str, &'static str)] = &[DIAGNOSTICS_ONLY_HINT];
    type Speed = crate::usecase::FastOrComputes;
    type Input = MonthStepsInput;
    type Output = MonthState;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<Self::Output>()
    }

    fn execute<'c>(
        &self,
        input: MonthStepsInput,
        phase: &'c crate::usecase::Phase<'c>,
    ) -> Result<crate::usecase::FastOrComputesAnswer<MonthState>> {
        let period: Period = *input.period;
        let year = super::check_year(i64::from(period.year()))?;
        // Reads the remembered verdicts of the closed months first; computes only when one of them
        // must be computed again.
        crate::platform::verdict::escalation::fast_or_computes(phase, |ctx| {
            // The month alone: the other closed months of its year are not compared with the
            // ledger.
            let mut month = screen_month_state(ctx, &input.org, year, period)?;
            if input.diagnostics_only {
                month.steps = month.steps.map(diagnostics_only);
            }
            Ok(month)
        })
    }
}
