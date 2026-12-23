//! `vat.correctionPlan.get {org, period, date?}`: what the payer files for a period whose books
//! changed after its return was filed. It is a clarifying calculation (columns 4, 5, 6 of every
//! line, the underpayment, the fine and its relief, the chain of periods or line 16.2, the interest
//! forecast), a «звітна нова» return before the deadline, or nothing.

use engine::access::ProcAction;
use engine::prelude::*;
use engine::usecase::Access;
use engine::usecase::ErrorCode;

use crate::vat_return::documents::vat_correction::{self as correction, Plan};

engine::input! {
    #[derive(Debug)]
    pub struct CorrectionPlanInput {
        org: ["required", "uuid"],
        period: ["required", "period"],
        date: "date",
    }
}

pub struct CorrectionPlanGet;

const LABELS: &[(&str, &str)] = &[
    ("period", "Період, що уточнюється"),
    ("date", "Дата уточнюючого розрахунку"),
];

impl Query for CorrectionPlanGet {
    const NAME: &'static str = "vat.correctionPlan.get";
    /// A screen of the «Декларація з ПДВ» processor writes nothing, so it needs `VIEW`.
    const ACCESS: Access = Access::processor("vat.declaration.get", ProcAction::View);
    const DESCRIPTION: &'static str =
        "План виправлення декларації з ПДВ: уточнюючий розрахунок, звітна нова або нічого";
    const LABELS: &'static [(&'static str, &'static str)] = LABELS;
    /// No such organization (1004).
    const ERRORS: &'static [ErrorCode] = &[ErrorCode::NotFound];
    type Speed = engine::usecase::SlowOnLargeData;
    type Input = CorrectionPlanInput;
    type Output = Plan;

    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(&self, input: CorrectionPlanInput, ctx: &engine::ReadCtx<'_>) -> Result<Plan> {
        super::require_org(ctx, &input.org)?;
        let date = input.date.map(|d| *d).unwrap_or_else(|| ctx.today());
        correction::plan(ctx, &input.org, *input.period, date, None)
    }
}
