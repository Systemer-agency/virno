//! `doc.unpost {id}` — cancels the posting of a document.

use crate::usecase::Consent;
use serde_json::Value;

use super::{DocIdInput, ensure_user_editable_doc};
use crate::ctx::WriteCtx;
use crate::error::Result;
use crate::usecase::Command;

pub struct DocUnpost;

impl Command for DocUnpost {
    const EFFECT: crate::usecase::WriteEffect = crate::usecase::WriteEffect::Ledger;
    const DRY_RUN: crate::usecase::DryRun = crate::usecase::DryRun::Person;
    const NAME: &'static str = "doc.unpost";
    /// `UNPOST` of the document's type.
    const ACCESS: crate::usecase::Access = crate::usecase::Access::document(
        crate::platform::access::DocAction::Unpost,
        crate::usecase::Target::Id("id"),
    );
    const DESCRIPTION: &'static str = "Скасування проведення";
    const WORKFLOW: crate::usecase::Workflow = crate::usecase::Workflow {
        requires: &["doc.post"],
        inverse: Some("doc.post"),
        ..crate::usecase::Workflow::NONE
    };
    const LABELS: &'static [(&'static str, &'static str)] = super::LABELS;
    const ERRORS: &'static [crate::usecase::ErrorCode] = &[
        crate::usecase::ErrorCode::NotFound,
        crate::usecase::ErrorCode::PeriodLocked,
        crate::usecase::ErrorCode::InsufficientStock,
        crate::usecase::ErrorCode::Business,
    ];
    const CONSENT: Consent = Consent::Ask(
        "Скасувати проведення документа: його проводки й рухи регістрів буде видалено",
    );
    type Input = DocIdInput;
    type Output = crate::usecase::DocReceipt;

    /// The `Document` envelope of the OpenRPC document.
    fn result_schema() -> Option<serde_json::Value> {
        crate::platform::api::openrpc::result_component("Document")
    }

    fn respond(
        &self,
        done: &crate::usecase::DocReceipt,
        ctx: &dyn crate::InteractiveReads,
    ) -> Result<Value> {
        done.respond(ctx)
    }

    fn execute(
        &self,
        input: DocIdInput,
        ctx: &mut WriteCtx<'_>,
    ) -> Result<crate::usecase::DocReceipt> {
        ensure_user_editable_doc(&ctx.read(), &input.id)?;
        let d = ctx.unpost_document(&input.id)?;
        // built after the commit
        Ok(crate::usecase::DocReceipt::of(&d, Vec::new()))
    }
}
