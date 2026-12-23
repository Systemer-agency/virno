//! `statements.check {org, from, to}`: the control relations of the financial statements for a
//! period (НП(С)БО 1: the balance sheet balances, the result in form 2 matches the equity
//! movement…).

use engine::access::ProcAction;
use engine::prelude::*;
use engine::usecase::Access;
use serde::Serialize;

use crate::closing::statement_checks::statement_checks;

engine::input! {
    #[derive(Debug)]
    pub struct CheckInput {
        org: ["required", "uuid"],
        from: ["required", "date"],
        to: ["required", "date"],
    }
}

/// The control relations of the period.
#[derive(Debug, Serialize, schemars::JsonSchema)]
#[schemars(rename = "StatementsChecks")]
pub struct CheckOutput {
    /// Diagnostics of the closing (`code`, `severity`, `message`, `cause`, `fix`, `link`).
    #[schemars(with = "Vec<Value>")]
    pub checks: Vec<Diagnostic>,
}

pub struct Check;

impl Query for Check {
    const NAME: &'static str = "statements.check";
    /// A method of the screen «Фінансова звітність: комплект і затвердження». It writes nothing, so
    /// it needs `VIEW` on the processor.
    const ACCESS: Access = Access::processor("statements.packageScreen", ProcAction::View);
    const DESCRIPTION: &'static str = "Контрольні співвідношення фінзвітності за період";
    const WORKFLOW: engine::usecase::Workflow = engine::usecase::Workflow {
        requires: &["statements.package.get"],
        next: &["statements.approve"],
        ..engine::usecase::Workflow::NONE
    };
    type Speed = engine::usecase::SlowOnLargeData;
    type Input = CheckInput;
    type Output = CheckOutput;

    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(&self, input: CheckInput, ctx: &engine::ReadCtx<'_>) -> Result<CheckOutput> {
        if input.from > input.to {
            return Err(Error::field("from", "Початок періоду пізніший за кінець"));
        }
        super::require_org(ctx, &input.org)?;
        Ok(CheckOutput {
            checks: statement_checks(ctx, &input.org, *input.from, *input.to)?,
        })
    }
}
