//! `statements.approve {org, to, reason?}`: approves the statements of the period. It rejects the
//! call (1006) while any form has an error (control relations, negative assets, unbalanced balance
//! sheet, comparatives to split); otherwise it stores a snapshot with the exact and presented
//! values and the ledger fingerprint. A later approval of the same period supersedes the earlier
//! one.

use engine::access::ProcAction;
use engine::prelude::*;
use engine::usecase::Access;
use engine::usecase::Consent;

use crate::queries::package::approve;
use crate::queries::store::{self, StoredRun};

engine::input! {
    #[derive(Debug)]
    pub struct ApproveInput {
        org: ["required", "uuid"],
        to: ["required", "date"],
        reason: ["trim", "string"],
    }
}

pub struct Approve;

impl Command for Approve {
    const NAME: &'static str = "statements.approve";
    /// A method of the screen «Фінансова звітність: комплект і затвердження» that writes, so it
    /// needs `RUN` on the processor.
    const ACCESS: Access = Access::processor("statements.packageScreen", ProcAction::Run);
    const DESCRIPTION: &'static str = "Затвердити фінансову звітність періоду і зберегти знімок";
    /// An unknown organization; the statements have errors.
    const ERRORS: &'static [engine::usecase::ErrorCode] = &[
        engine::usecase::ErrorCode::NotFound,
        engine::usecase::ErrorCode::Business,
    ];
    const WORKFLOW: engine::usecase::Workflow = engine::usecase::Workflow {
        requires: &["statements.check"],
        next: &["statements.approval.list"],
        ..engine::usecase::Workflow::NONE
    };
    const LABELS: &'static [(&'static str, &'static str)] = &[
        ("to", "Кінець звітного періоду"),
        ("reason", "Причина (для повторного затвердження)"),
    ];
    const CONSENT: Consent =
        Consent::Ask("Затвердити фінансову звітність: після цього її не змінюють");
    /// It stores the snapshot of the approved statements.
    const EFFECT: WriteEffect = WriteEffect::Reporting;
    type Input = ApproveInput;
    /// The stored snapshot; the answer is the snapshot read again.
    type Output = Id;

    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<StoredRun>()
    }

    fn respond(&self, id: &Id, ctx: &dyn InteractiveReads) -> Result<Value> {
        Ok(serde_json::to_value(stored_run(ctx, id)?)?)
    }

    fn execute(&self, input: ApproveInput, ctx: &mut WriteCtx<'_>) -> Result<Id> {
        super::require_legal_org(ctx, &input.org)?;
        Ok(approve(
            ctx,
            &input.org,
            *input.to,
            // saturate: a missing reason becomes an empty one
            input.reason.as_deref().unwrap_or(""),
        )?
        .id)
    }
}

/// The snapshot `id` as stored in the database (the response of a command that wrote it).
pub(crate) fn stored_run(ctx: &dyn InteractiveReads, id: &Id) -> Result<StoredRun> {
    store::run(ctx, id)?
        .map(|(_, run)| run)
        .ok_or_else(|| Error::not_found("statementRun", *id, "Затверджену звітність не знайдено"))
}
