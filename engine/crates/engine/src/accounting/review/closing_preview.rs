//! `engine.closing_preview`: the diagnostics of the steps of an open month, from a dry run of its
//! closing, in the heavy review only. It is the same run as `closing.month.preview`: every step
//! runs and nothing is kept. The form and keys are the same as in `engine.closing` (`closing.rs`);
//! its remarks are not markable.

use serde_json::json;

use crate::accounting::closing::orchestrator::{MonthStatus, preview_month, status_of};
use crate::accounting::closing::sections::MONTH_PROCESSOR;
use crate::ctx::WriteCtx;
use crate::error::{Error, Result};
use crate::platform::access::ProcAction;
use crate::platform::api::target::Target;
use crate::platform::closing::Severity;
use crate::platform::review::{
    Identity, MarkRule, Remark, Review, ReviewCtx, ReviewMeta, ReviewScope, SINCE, Source,
};

use super::closing::{months, remarks_of_steps};

/// Adapter code.
pub(crate) const CODE: &str = "engine.closing_preview";

/// The adapter `engine.closing_preview` (heavy).
pub(crate) struct ClosingPreview;

impl Review for ClosingPreview {
    fn meta(&self) -> ReviewMeta {
        ReviewMeta::new(
            CODE,
            "Перевірка закриття відкритого місяця",
            "Попередження й помилки кроків закриття відкритого місяця за пробним закриттям без запису",
            Identity::PerPeriod,
            MarkRule::Same,
            // The source is `closing.month.preview` (`processor:closing.month:VIEW`).
            Source::processor(MONTH_PROCESSOR, ProcAction::View),
        )
        .recalculation()
        .area("Закриття періоду")
        .norm(crate::platform::integrity::Basis::new("НП(С)БО 1", "розд. III"))
        .since(SINCE)
    }

    fn run(&self, ctx: &ReviewCtx<'_>, scope: &ReviewScope, out: &mut Vec<Remark>) -> Result<()> {
        let read = ctx.read();
        let wanted = months(scope.from, scope.to);
        let mut open = Vec::new();
        for year in chrono::Datelike::year(&scope.from)..=chrono::Datelike::year(&scope.to) {
            let y = crate::accounting::closing::usecases::check_year(i64::from(year))?;
            for m in status_of(&read, &scope.org, y, false)?.months {
                if m.status == MonthStatus::Open && m.can_close && wanted.contains(&m.period) {
                    open.push(m.period);
                }
            }
        }
        for period in open {
            // Runs the dry run of the closing inside the read of the heavy review; no method is
            // called.
            let mut tx = WriteCtx::with_actor(read.app(), read.conn(), read.actor());
            match preview_month(&mut tx, &scope.org, period) {
                Ok(mut report) => {
                    crate::accounting::closing::applicability::mark(
                        &read,
                        &scope.org,
                        report.period,
                        &mut report.steps,
                    )?;
                    let mut remarks = Vec::new();
                    remarks_of_steps(period, &report.steps, &mut remarks);
                    out.extend(remarks);
                }
                Err(e @ Error::Busy { .. }) => return Err(e),
                // What `closing.month.preview` rejects (an earlier month is open, or the month
                // precedes the start of accounting) is reported as a remark of the month.
                Err(
                    e @ (Error::Business(_)
                    | Error::Refused { .. }
                    | Error::Validation { .. }
                    | Error::PeriodLocked { .. }),
                ) => {
                    out.push(
                        Remark::of(
                            Severity::Warning,
                            "engine.closing_preview_refused",
                            format!("Пробне закриття місяця {period} не виконано: {e}"),
                        )
                        .key(json!({"period": period.to_string(), "refused": true}))
                        .at(period.last_day())
                        .target_of(Target::Closing {
                            period: Some(period),
                            year: None,
                        }),
                    );
                }
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }
}
