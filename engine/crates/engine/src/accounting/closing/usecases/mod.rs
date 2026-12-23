//! The JSON-RPC methods of the closing orchestrator (`closing.*`). The methods of the profit tax
//! belong to mod-closing and those of the financial statements to mod-statements.

mod after_update_step;
pub(crate) mod done;
mod impact_progress_get;
mod impact_start;
mod month_close;
mod month_get;
mod month_list;
mod month_preview;
mod month_reopen;
mod plan_get;
mod plan_step;
mod trial_step;
mod year_close;

pub use after_update_step::{
    AfterUpdateDid, AfterUpdateInput, AfterUpdateStep, ClosingAfterUpdateStep,
};
pub use done::{MonthCloseDone, MonthClosed, YearCloseDone, YearClosed};
pub use impact_progress_get::{ClosingImpactProgressGet, ImpactProgress, ImpactProgressInput};
pub use impact_start::{ClosingImpactStart, ImpactCursor, ImpactInput};
pub use month_close::{CloseMonthInput, ClosingMonthClose};
pub use month_get::ClosingMonthGet;
pub use month_list::{ClosingMonthList, ClosingStatusInput, OrgYearInput};
pub use month_preview::{ClosingMonthPreview, MonthStepsInput, OrgPeriodInput};
pub use month_reopen::ClosingMonthReopen;
pub use plan_get::{ClosingPlanGet, PlanInput};
pub use plan_step::{ClosingPlanStep, PlanStepInput};
pub use trial_step::{ClosingTrialStep, TrialDid, TrialInput, TrialStep};
pub use year_close::{CloseYearInput, ClosingYearClose};

use crate::accounting::format::period_title;
use crate::app::CoreBuilder;
use crate::prelude::*;
use kernel::Year;

/// The record of a closing of a period in the journal of changes:
/// entity `period`, id `<org>:<YYYY-MM>`, the closing document and the status of each step.
pub(crate) fn period_entry(
    ctx: &mut WriteCtx<'_>,
    action: &str,
    org: &Id,
    period: Period,
    doc_id: Option<crate::typed::Ref<crate::accounting::closing::document::MonthClosing>>,
    steps: &[super::orchestrator::StepResult],
) -> Result<()> {
    period_entry_with(ctx, action, org, period, doc_id, steps, None)
}

/// A step's status in a closing record.
#[derive(serde::Serialize)]
struct StepEntry<'a> {
    code: &'a str,
    status: super::orchestrator::StepStatus,
}

/// The reason for reopening a month: for a year with filed statements (with the year), or given by
/// the caller (the chain after an upgrade, without the year).
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct FiledReopen<'a> {
    pub(crate) reason: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) filed_year: Option<i32>,
}

/// The details of a period closing record.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct PeriodDetails<'a> {
    org: &'a Id,
    period: Period,
    document_id: Option<Id>,
    steps: Vec<StepEntry<'a>>,
    #[serde(flatten, skip_serializing_if = "Option::is_none")]
    filed: Option<FiledReopen<'a>>,
}

/// [`period_entry`] with more details (`{reason, filedYear}` of a reopened month of a filed
/// year).
pub(crate) fn period_entry_with(
    ctx: &mut WriteCtx<'_>,
    action: &str,
    org: &Id,
    period: Period,
    doc_id: Option<crate::typed::Ref<crate::accounting::closing::document::MonthClosing>>,
    steps: &[super::orchestrator::StepResult],
    filed: Option<FiledReopen<'_>>,
) -> Result<()> {
    let steps: Vec<StepEntry<'_>> = steps
        .iter()
        .map(|s| StepEntry {
            code: &s.code,
            status: s.status,
        })
        .collect();
    let org_name = ctx
        .catalog_item_opt(org)?
        .map(|o| o.name)
        // saturate: a closing without a message has none
        .unwrap_or_default();
    ctx.audit_entry(crate::AuditEntry {
        action,
        entity: crate::audit::AuditEntity::Period.into(),
        entity_id: format!("{org}:{period}"),
        object_type: "month".into(),
        label: format!("{} ({org_name})", period_title(period)),
        org: Some(*org),
        version: None,
        details: crate::accounting::invariants::links::value(&PeriodDetails {
            org,
            period,
            document_id: doc_id.map(|d| d.id()),
            steps,
            filed,
        }),
    })
}

/// The year accepted by the closing methods: 2000–2100.
pub fn check_year(year: i64) -> Result<Year> {
    let out_of_range = || {
        Error::field(
            "year",
            format!("Рік {year} поза допустимим діапазоном 2000–2100"),
        )
    };
    match i32::try_from(year) {
        Ok(y) if (2000..=2100).contains(&y) => Year::new(y).map_err(|_| out_of_range()),
        _ => Err(out_of_range()),
    }
}

/// Registers the methods of the orchestrator, in their historic order.
pub(crate) fn register(app: &mut CoreBuilder<'_>) {
    app.usecase(ClosingMonthList)
        .usecase(ClosingMonthPreview)
        .usecase(ClosingMonthClose)
        .usecase(ClosingMonthReopen)
        .job(ClosingYearClose)
        .computation(ClosingImpactStart)
        .usecase(ClosingImpactProgressGet)
        .usecase(ClosingMonthGet)
        .usecase(ClosingAfterUpdateStep)
        .usecase(ClosingTrialStep)
        .usecase(ClosingPlanGet)
        .usecase(ClosingPlanStep);
}
