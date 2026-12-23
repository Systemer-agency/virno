//! `closing.month.close {org, period, lock?=true}`: closes a month (the steps in order, the closing
//! document) and sets the lock date to its last day. A failed closing returns a report with
//! `closed: false` and the reason, not an RPC error.

use crate::prelude::*;
use crate::usecase::Consent;

use super::done::{MonthCloseDone, MonthClosed};
use crate::accounting::closing::orchestrator::close_month;

crate::input! {
    #[derive(Debug)]
    pub struct CloseMonthInput {
        org: ["required", "uuid"],
        period: ["required", "period"],
        lock: [{"default": true}, "boolean"],
    }
}

pub struct ClosingMonthClose;

impl Command for ClosingMonthClose {
    const EFFECT: crate::usecase::WriteEffect = crate::usecase::WriteEffect::Ledger;
    const DRY_RUN: crate::usecase::DryRun = crate::usecase::DryRun::Person;
    const NAME: &'static str = "closing.month.close";
    /// One month of the closing is one accounting operation.
    const HOLD: crate::usecase::Hold =
        crate::usecase::Hold::Long(crate::usecase::LongHold::MONTH_CLOSING);
    /// `RUN` of «Закриття місяця і року»: only the brick `period_closing` grants it
    /// (`restricted_run`).
    const ACCESS: crate::usecase::Access = crate::usecase::Access::processor(
        crate::accounting::closing::sections::MONTH_PROCESSOR,
        crate::platform::access::ProcAction::Run,
    );
    /// Why there is no screen for it (`x-apiOnly`).
    const API_ONLY: Option<&'static str> = Some(
        "Інтерфейс закриває місяць планом закриття сервера (closing.plan.get, closing.plan.step); метод — для агентів та інтеграцій",
    );
    const DESCRIPTION: &'static str = "Закриття місяця з установленням дати заборони";
    /// An unknown organization; the books forbid the closing (an earlier month is open or changed).
    const ERRORS: &'static [crate::usecase::ErrorCode] = &[
        crate::usecase::ErrorCode::NotFound,
        crate::usecase::ErrorCode::PeriodLocked,
        crate::usecase::ErrorCode::Business,
    ];
    const TITLE: Option<&'static str> = Some("Закриття місяця[ {period:month}]");
    const WORKFLOW: crate::usecase::Workflow = crate::usecase::Workflow {
        next: &["closing.month.get"],
        inverse: Some("closing.month.reopen"),
        preview: Some("closing.month.preview"),
        ..crate::usecase::Workflow::NONE
    };
    const CONSENT: Consent =
        Consent::Ask("Закрити місяць: буде проведено закриття і встановлено дату заборони змін");
    type Input = CloseMonthInput;
    type Output = MonthCloseDone;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<MonthClosed>()
    }

    /// The month after the call; its steps with their entries and diagnostics come from
    /// `closing.month.get`.
    fn respond(
        &self,
        done: &MonthCloseDone,
        _ctx: &dyn crate::InteractiveReads,
    ) -> Result<serde_json::Value> {
        Ok(serde_json::to_value(MonthClosed::of(done)?)?)
    }

    fn execute(&self, input: CloseMonthInput, ctx: &mut WriteCtx<'_>) -> Result<MonthCloseDone> {
        let report = close_month(ctx, &input.org, *input.period, input.lock)?;
        if report.closed {
            super::period_entry(
                ctx,
                "CLOSE_MONTH",
                &report.org,
                report.period,
                report.doc_id.map(crate::typed::Ref::new),
                &report.steps,
            )?;
        }
        MonthCloseDone::of(&report)
    }
}
