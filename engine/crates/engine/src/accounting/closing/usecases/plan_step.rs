//! `closing.plan.step {org, period, code, goal?=CLOSE, lock?=true, reason?}`: runs the next step of
//! the plan of a month (`closing.plan.get`), one reopening or one closing per call, so a call holds
//! the database for one month. The step runs only when `code` is the plan the server builds now: a
//! plan that changed meanwhile (another closing, a document of a closed month) is rejected with the
//! reason, and the screen asks for the plan again. While the plan goes on, the response gives the
//! next step and its code; stopping between steps leaves the closed months closed
//! ([`crate::accounting::closing::plan`]).

use crate::prelude::*;
use crate::usecase::Consent;

use crate::accounting::closing::plan::{PlanGoal, PlanStepDone, StepReport, build, step};

crate::input! {
    /// `{org, period, code, goal?, lock?, reason?}` of `closing.plan.step`.
    #[derive(Debug)]
    pub struct PlanStepInput {
        org: ["required", "uuid"],
        period: ["required", "period"],
        code: ["required", "trim", "string", {"max_length": 4000}],
        goal: [{"default": "CLOSE"}, {"one_of": PlanGoal}],
        lock: [{"default": true}, "boolean"],
        reason: ["trim", "string", {"max_length": 1000}],
    }
}

pub struct ClosingPlanStep;

impl Command for ClosingPlanStep {
    const EFFECT: crate::usecase::WriteEffect = crate::usecase::WriteEffect::Ledger;
    const DRY_RUN: crate::usecase::DryRun = crate::usecase::DryRun::Person;
    const NAME: &'static str = "closing.plan.step";
    /// One month of the closing is one accounting operation.
    const HOLD: crate::usecase::Hold =
        crate::usecase::Hold::Long(crate::usecase::LongHold::MONTH_CLOSING);
    /// `RUN` of «Закриття місяця і року», as the reopening and the closing it runs.
    const ACCESS: crate::usecase::Access = crate::usecase::Access::processor(
        crate::accounting::closing::sections::MONTH_PROCESSOR,
        crate::platform::access::ProcAction::Run,
    );
    const DESCRIPTION: &'static str = "Наступний крок плану закриття місяця";
    /// An unknown organization; the plan changed since it was shown; a reopening in a year with
    /// filed statements without a reason.
    const ERRORS: &'static [crate::usecase::ErrorCode] = &[
        crate::usecase::ErrorCode::NotFound,
        crate::usecase::ErrorCode::PeriodLocked,
        crate::usecase::ErrorCode::Business,
    ];
    const TITLE: Option<&'static str> = Some("Крок плану закриття[ {period:month}]");
    const WORKFLOW: crate::usecase::Workflow = crate::usecase::Workflow {
        requires: &["closing.plan.get"],
        next: &["closing.month.list"],
        ..crate::usecase::Workflow::NONE
    };
    const CONSENT: Consent = Consent::Ask(
        "Виконати крок плану закриття: відкриття чи закриття місяця з датою заборони змін",
    );
    const LABELS: &'static [(&'static str, &'static str)] = &[
        ("code", "План"),
        ("goal", "Мета плану"),
        (
            "reason",
            "Причина відкриття місяця року з поданою фінзвітністю",
        ),
    ];
    type Input = PlanStepInput;
    type Output = PlanStepDone;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<StepReport>()
    }

    /// The step done, the month it closed (its steps come from `closing.month.get`) and the next
    /// step.
    fn respond(
        &self,
        done: &PlanStepDone,
        _ctx: &dyn crate::InteractiveReads,
    ) -> Result<serde_json::Value> {
        Ok(serde_json::to_value(StepReport::of(done)?)?)
    }

    fn execute(&self, input: PlanStepInput, ctx: &mut WriteCtx<'_>) -> Result<PlanStepDone> {
        let goal = input.goal.get();
        let plan = build(&ctx.read(), &input.org, *input.period, goal)?;
        if input.code.as_deref() != Some(plan.code()) {
            // Another run of the plan (a second tab) or a change of the books went first, so the
            // step is not run twice. An empty plan says why there is nothing left to do.
            let now = match plan.refusal() {
                None => format!("тепер — «{}». Перегляньте план ще раз", plan.label()),
                Some(why) => format!("виконувати більше нічого. {why}"),
            };
            return Err(Error::business(format!(
                "План змінився, поки його показували: {now}"
            )));
        }
        step(ctx, &plan, input.lock, input.reason.as_deref())
    }
}
