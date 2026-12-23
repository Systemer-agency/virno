//! `closing.plan.get {org, period, goal?=CLOSE}`: the plan of closing (or reopening) a month: the
//! steps in order (`OPEN`, `RECLOSE`, `CLOSE`), each with whether it can run and why not, the
//! command that names the plan («Відкрити лютий, перезакрити січень і закрити 11 місяців») and the
//! code by which `closing.plan.step` runs it ([`crate::accounting::closing::plan`]). Nothing is
//! written.

use crate::prelude::*;

use crate::accounting::closing::plan::{ClosingPlan, PlanGoal, build};

crate::input! {
    /// `{org, period, goal?}` of `closing.plan.get`.
    #[derive(Debug)]
    pub struct PlanInput {
        org: ["required", "uuid"],
        period: ["required", "period"],
        goal: [{"default": "CLOSE"}, {"one_of": PlanGoal}],
    }
}

pub struct ClosingPlanGet;

impl Query for ClosingPlanGet {
    const NAME: &'static str = "closing.plan.get";
    /// Reading the state of the months needs `VIEW` of «Закриття місяця і року».
    const ACCESS: crate::usecase::Access = crate::usecase::Access::processor(
        crate::accounting::closing::sections::MONTH_PROCESSOR,
        crate::platform::access::ProcAction::View,
    );
    const DESCRIPTION: &'static str = "План закриття";
    /// An unknown organization.
    const ERRORS: &'static [crate::usecase::ErrorCode] = &[crate::usecase::ErrorCode::NotFound];
    const WORKFLOW: crate::usecase::Workflow = crate::usecase::Workflow {
        next: &["closing.plan.step"],
        ..crate::usecase::Workflow::NONE
    };
    const LABELS: &'static [(&'static str, &'static str)] = &[("goal", "Мета плану")];
    type Speed = crate::usecase::SlowOnLargeData;
    type Input = PlanInput;
    type Output = ClosingPlan;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(&self, input: PlanInput, ctx: &crate::ctx::ReadCtx<'_>) -> Result<ClosingPlan> {
        let goal = input.goal.get();
        build(ctx, &input.org, *input.period, goal)
    }
}
