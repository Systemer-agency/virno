//! `statements.approval.list {org, year?}`: the approved statements (snapshots) with their current
//! status: `APPROVED`, `FILED`, `SUPERSEDED` or `STALE` (the ledger of the period changed or a
//! month was reopened after the approval).

use engine::access::ProcAction;
use engine::prelude::*;
use engine::usecase::Access;
use serde::Serialize;

use crate::queries::package::{RunState, effective_status};
use crate::queries::store;

engine::input! {
    #[derive(Debug)]
    pub struct RunsInput {
        org: ["required", "uuid"],
        year: ["integer"],
    }
}

/// An approved set of statements of the organization.
#[derive(Debug, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "StatementsRun")]
pub struct RunRow {
    pub id: Id,
    pub period_type: u8,
    pub period_month: u32,
    pub period_year: i32,
    pub framework: String,
    /// The status shown: `APPROVED`, `FILED`, `STALE` (the period changed after the approval),
    /// `SUPERSEDED`.
    pub status: RunState,
    /// The status stored with the snapshot.
    pub stored: store::RunStatus,
    pub created_at: String,
    pub reason: String,
    /// The forms of the snapshot.
    pub forms: Option<Vec<Value>>,
}

/// The approved sets of statements.
#[derive(Debug, Serialize, schemars::JsonSchema)]
#[schemars(rename = "StatementsRuns")]
pub struct RunsOutput {
    pub runs: Vec<RunRow>,
}

pub struct ApprovalList;

impl Query for ApprovalList {
    const NAME: &'static str = "statements.approval.list";
    /// A method of the screen «Фінансова звітність: комплект і затвердження». It writes nothing, so
    /// it needs `VIEW` on the processor.
    const ACCESS: Access = Access::processor("statements.packageScreen", ProcAction::View);
    const DESCRIPTION: &'static str = "Затверджена фінансова звітність (знімки) зі станом";
    const LABELS: &'static [(&'static str, &'static str)] = &[("year", "Рік")];
    type Speed = engine::usecase::SlowOnLargeData;
    type Input = RunsInput;
    type Output = RunsOutput;

    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(&self, input: RunsInput, ctx: &engine::ReadCtx<'_>) -> Result<RunsOutput> {
        super::require_org(ctx, &input.org)?;
        let year = match input.year {
            Some(y) => Some(super::check_year(y)?),
            None => None,
        };
        let mut out = Vec::new();
        for r in store::runs(ctx, &input.org, year)? {
            let status = effective_status(ctx, &input.org, &r)?;
            let forms = r.data.get("forms").and_then(Value::as_array).map(|f| {
                f.iter()
                    .filter_map(|x| x.get("form").cloned())
                    .collect::<Vec<_>>()
            });
            out.push(RunRow {
                id: r.id,
                period_type: r.period_type,
                period_month: r.period_month,
                period_year: r.period_year,
                framework: r.framework,
                status,
                stored: r.status,
                created_at: r.created_at,
                reason: r.reason,
                forms,
            });
        }
        Ok(RunsOutput { runs: out })
    }
}
