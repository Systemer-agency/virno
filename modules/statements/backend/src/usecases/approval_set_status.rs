//! `statements.approval.setStatus {id, status}` — marks approved statements as filed (`FILED`)
//! after the XML was submitted with the profit tax return or through «Єдине вікно», or back to
//! `APPROVED`.

use engine::access::ProcAction;
use engine::prelude::*;
use engine::usecase::Access;
use serde::Serialize;

use crate::queries::package::{RunState, effective_status};
use crate::queries::store;

engine::input! {
    #[derive(Debug)]
    pub struct SetRunStatusInput {
        id: ["required", "uuid"],
        status: ["required", {"one_of": SettableStatus}],
    }
}

/// The statuses a snapshot can be set to (`status`): approved again or filed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, engine::CodeEnum)]
pub enum SettableStatus {
    #[value(code = store::RunStatus::Approved.code())]
    Approved,
    #[value(code = store::RunStatus::Filed.code())]
    Filed,
}

impl SettableStatus {
    /// The status of the stored snapshot.
    fn status(self) -> store::RunStatus {
        match self {
            SettableStatus::Approved => store::RunStatus::Approved,
            SettableStatus::Filed => store::RunStatus::Filed,
        }
    }
}

/// The new status of a snapshot.
#[derive(Debug, Serialize, schemars::JsonSchema)]
#[schemars(rename = "StatementsRunStatus")]
pub struct RunStatus {
    pub id: Id,
    /// `APPROVED` or `FILED`.
    pub status: store::RunStatus,
}

pub struct ApprovalSetStatus;

impl Command for ApprovalSetStatus {
    const NAME: &'static str = "statements.approval.setStatus";
    /// A method of the screen «Фінансова звітність: комплект і затвердження» that writes, so it
    /// needs `RUN` on the processor.
    const ACCESS: Access = Access::processor("statements.packageScreen", ProcAction::Run);
    const DESCRIPTION: &'static str =
        "Позначити затверджену фінзвітність поданою (FILED) або повернути стан APPROVED";
    /// No such approved statements; the status cannot change so.
    const ERRORS: &'static [engine::usecase::ErrorCode] = &[
        engine::usecase::ErrorCode::NotFound,
        engine::usecase::ErrorCode::Business,
    ];
    const LABELS: &'static [(&'static str, &'static str)] =
        &[("id", "Знімок звітності"), ("status", "Стан")];
    /// The journal group: the status of an approval of the statements.
    const AUDIT_KIND: Option<engine::audit::AuditKind> = Some(engine::audit::AuditKind::Reporting);
    /// It changes the status of an approved snapshot.
    const EFFECT: WriteEffect = WriteEffect::Reporting;
    type Input = SetRunStatusInput;
    /// The snapshot; the answer is its status read again.
    type Output = Id;

    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<RunStatus>()
    }

    fn respond(&self, id: &Id, ctx: &dyn InteractiveReads) -> Result<Value> {
        let run = super::approve::stored_run(ctx, id)?;
        Ok(serde_json::to_value(RunStatus {
            id: *id,
            status: run.status,
        })?)
    }

    fn execute(&self, input: SetRunStatusInput, ctx: &mut WriteCtx<'_>) -> Result<Id> {
        let Some((org, run)) = store::run(&ctx.read(), &input.id)? else {
            return Err(Error::not_found(
                "statementRun",
                *input.id,
                "Затверджену звітність не знайдено",
            ));
        };
        if run.status == store::RunStatus::Superseded {
            return Err(Error::business(
                "Цей знімок замінено пізнішим затвердженням: змініть стан останнього знімка періоду",
            ));
        }
        let status = input.status.status();
        if status == store::RunStatus::Filed
            && effective_status(&ctx.read(), &org, &run)? == RunState::Stale
        {
            return Err(Error::business(
                "Дані періоду змінилися після затвердження: затвердьте звітність повторно, потім позначте її поданою",
            ));
        }
        store::set_run_status(ctx, &input.id, status.code())?;
        ctx.notify(crate::StatementsEntity::Statements, org, "CHANGED");
        Ok(*input.id)
    }
}
