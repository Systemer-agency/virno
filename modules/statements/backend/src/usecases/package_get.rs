//! `statements.package.get {org, to, framework?}`: the enterprise's set of statements for the
//! period ending `to` (per the reporting framework: 1-мс/2-мс, 1-м/2-м or forms 1–5), the control
//! relations between the forms, whether it can be approved and the period's snapshot, if approved.

use engine::access::ProcAction;
use engine::prelude::*;
use engine::usecase::Access;
use serde::Serialize;

use crate::model::edition::Framework;
use crate::queries::package::CrossControl;
use crate::queries::package::{RunState, effective_status, package};
use crate::queries::run::StatementPeriod;
use crate::queries::run::tax_period_of;
use crate::queries::store;
use crate::queries::view::{FormView, form_json};

engine::input! {
    #[derive(Debug)]
    pub struct PackageInput {
        org: ["required", "uuid"],
        to: ["required", "date"],
        framework: [{"one_of": Framework}],
    }
}

/// The approved snapshot of the period.
#[derive(Debug, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "StatementsSnapshotRef")]
pub struct SnapshotRef {
    pub id: Id,
    /// `APPROVED`, `FILED`, `STALE` or `SUPERSEDED`.
    pub status: RunState,
    pub created_at: String,
    pub reason: String,
}

/// The period's set of statements with the controls between its forms.
#[derive(Debug, Serialize, schemars::JsonSchema)]
#[schemars(rename = "StatementsPackage")]
pub struct PackageOutput {
    pub org: Id,
    pub period: StatementPeriod,
    pub framework: Framework,
    pub forms: Vec<FormView>,
    pub controls: Vec<CrossControl>,
    #[schemars(with = "Vec<Value>")]
    pub diagnostics: Vec<Diagnostic>,
    /// No error blocks the approval.
    pub approvable: bool,
    /// The errors that block the approval.
    pub blocking: Vec<String>,
    /// The approved snapshot of the period (`null` if not approved).
    pub snapshot: Option<SnapshotRef>,
}

pub struct PackageGet;

impl Query for PackageGet {
    const NAME: &'static str = "statements.package.get";
    /// A method of the screen «Фінансова звітність: комплект і затвердження». It writes nothing, so
    /// it needs `VIEW` on the processor.
    const ACCESS: Access = Access::processor("statements.packageScreen", ProcAction::View);
    const DESCRIPTION: &'static str = "Комплект фінансової звітності за період: форми за складом звітності, міжформні контролі, стан затвердження";
    /// An unknown organization; the statements cannot be built.
    const ERRORS: &'static [engine::usecase::ErrorCode] = &[
        engine::usecase::ErrorCode::NotFound,
        engine::usecase::ErrorCode::Business,
    ];
    const LABELS: &'static [(&'static str, &'static str)] = &[
        ("to", "Кінець звітного періоду"),
        ("framework", "Склад звітності"),
    ];
    type Speed = engine::usecase::SlowOnLargeData;
    type Input = PackageInput;
    type Output = PackageOutput;

    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(&self, input: PackageInput, ctx: &engine::ReadCtx<'_>) -> Result<PackageOutput> {
        super::require_legal_org(ctx, &input.org)?;
        let framework = input.framework.map(|f| f.get());
        let to = *input.to;
        let p = package(ctx, &input.org, to, framework)?;
        let blocking = p.blocking();
        let snapshot = match store::current_run(ctx, &input.org, tax_period_of(to))? {
            Some(r) => Some(SnapshotRef {
                status: effective_status(ctx, &input.org, &r)?,
                id: r.id,
                created_at: r.created_at,
                reason: r.reason,
            }),
            None => None,
        };
        Ok(PackageOutput {
            org: *input.org,
            period: p.period,
            framework: p.framework,
            forms: p.forms.iter().map(|f| form_json(f)).collect(),
            controls: p.controls,
            diagnostics: p.diagnostics,
            approvable: blocking.is_empty(),
            blocking,
            snapshot,
        })
    }
}
