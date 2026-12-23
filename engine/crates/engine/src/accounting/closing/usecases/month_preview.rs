//! `closing.month.preview {org, period, diagnosticsOnly?}`: runs the closing steps of a month in a
//! dry run, showing what would be accrued and written off, with diagnostics; nothing is saved.
//! `diagnosticsOnly: true` answers «what stands in the way of closing»: only the steps that have
//! something to report (a diagnostic or an error), without their entries, a few KB instead of every
//! step of the month with its postings.

use crate::prelude::*;
use crate::usecase::Trial;

use crate::accounting::closing::orchestrator::{MonthReport, diagnostics_only, preview_month};

crate::input! {
    /// `{org, period}` of the month methods.
    #[derive(Debug)]
    pub struct OrgPeriodInput {
        org: ["required", "uuid"],
        period: ["required", "period"],
    }
}

crate::input! {
    /// `{org, period, diagnosticsOnly?}` of the methods that show the steps of a month.
    #[derive(Debug)]
    pub struct MonthStepsInput {
        org: ["required", "uuid"],
        period: ["required", "period"],
        diagnosticsOnly: [{"default": false}, "boolean"],
    }
}

/// The label and the hint of `diagnosticsOnly` (`closing.month.get`, `closing.month.preview`).
pub(crate) const DIAGNOSTICS_ONLY: (&str, &str) = ("diagnosticsOnly", "Лише кроки з діагностиками");
pub(crate) const DIAGNOSTICS_ONLY_HINT: (&str, &str) = (
    "diagnosticsOnly",
    "true — стисла відповідь: лише кроки, що мають діагностики або завершилися помилкою, без проводок; відповідає на питання «що заважає закрити місяць»",
);

pub struct ClosingMonthPreview;

impl Trial for ClosingMonthPreview {
    /// A preview of one month that the user waits for (`x-holdsWriter`).
    const CLASS: crate::usecase::TrialClass = crate::usecase::TrialClass::Interactive;
    const NAME: &'static str = "closing.month.preview";
    /// A closing preview writes nothing, so it needs `VIEW` of «Закриття місяця і року».
    const ACCESS: crate::usecase::Access = crate::usecase::Access::processor(
        crate::accounting::closing::sections::MONTH_PROCESSOR,
        crate::platform::access::ProcAction::View,
    );
    const DESCRIPTION: &'static str = "Попередній перегляд закриття місяця без збереження";
    /// An unknown organization; the month cannot be closed (an earlier month is open).
    const ERRORS: &'static [crate::usecase::ErrorCode] = &[
        crate::usecase::ErrorCode::NotFound,
        crate::usecase::ErrorCode::Business,
    ];
    const WORKFLOW: crate::usecase::Workflow = crate::usecase::Workflow {
        next: &["closing.month.close"],
        ..crate::usecase::Workflow::NONE
    };
    const LABELS: &'static [(&'static str, &'static str)] = &[DIAGNOSTICS_ONLY];
    const HINTS: &'static [(&'static str, &'static str)] = &[DIAGNOSTICS_ONLY_HINT];
    type Input = MonthStepsInput;
    type Output = MonthReport;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(&self, input: MonthStepsInput, ctx: &mut WriteCtx<'_>) -> Result<MonthReport> {
        let mut report = preview_month(ctx, &input.org, *input.period)?;
        crate::accounting::closing::applicability::mark(
            &ctx.read(),
            &input.org,
            report.period,
            &mut report.steps,
        )?;
        if input.diagnostics_only {
            report.steps = diagnostics_only(report.steps);
        }
        Ok(report)
    }
}
