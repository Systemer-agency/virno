//! `policy.get {org, date?}` returns the accounting policy in force on a date (today by default).

use super::{PolicyOutput, policy_json};
use crate::error::Result;
use crate::usecase::Query;

crate::input! {
    #[derive(Debug)]
    pub struct PolicyGetInput {
        org: ["required", "uuid"],
        date: "date",
    }
}

pub struct PolicyGet;

impl Query for PolicyGet {
    const NAME: &'static str = "policy.get";
    /// The policy is read by everyone.
    const ACCESS: crate::usecase::Access = crate::usecase::Access::Public;
    const DESCRIPTION: &'static str = "Облікова політика організації на дату";
    type Speed = crate::usecase::Fast;
    type Input = PolicyGetInput;
    type Output = PolicyOutput;

    fn result_schema() -> Option<serde_json::Value> {
        PolicyOutput::schema()
    }

    fn execute(
        &self,
        input: PolicyGetInput,
        ctx: &dyn crate::InteractiveReads,
    ) -> Result<PolicyOutput> {
        let date = input.date.map_or_else(|| ctx.today(), |d| d.into_inner());
        policy_json(ctx, &input.org, date)
    }
}
