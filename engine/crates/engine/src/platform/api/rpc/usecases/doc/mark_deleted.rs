//! `doc.markDeleted {id, mark}` — sets or clears the deletion mark; a posted document is unposted
//! first.

use crate::usecase::Consent;
use serde_json::Value;

use super::ensure_user_editable_doc;
use crate::ctx::WriteCtx;
use crate::error::Result;
use crate::usecase::Command;

crate::input! {
    #[derive(Debug)]
    pub struct DocMarkDeletedInput {
        id: ["required", "uuid"],
        mark: ["required", "boolean"],
    }
}

pub struct DocMarkDeleted;

impl Command for DocMarkDeleted {
    const EFFECT: crate::usecase::WriteEffect = crate::usecase::WriteEffect::Ledger;
    const DRY_RUN: crate::usecase::DryRun = crate::usecase::DryRun::Person;
    const NAME: &'static str = "doc.markDeleted";
    /// `MARK_DELETION`, and `UNPOST` too for a posted document (the baseline).
    const ACCESS: crate::usecase::Access = crate::usecase::Access::document(
        crate::platform::access::DocAction::MarkDeletion,
        crate::usecase::Target::Id("id"),
    )
    .rule(crate::usecase::Rule::MarkPosted);
    const DESCRIPTION: &'static str = "Позначка на вилучення документа";
    const LABELS: &'static [(&'static str, &'static str)] = super::LABELS;
    const ERRORS: &'static [crate::usecase::ErrorCode] = &[
        crate::usecase::ErrorCode::NotFound,
        crate::usecase::ErrorCode::PeriodLocked,
        crate::usecase::ErrorCode::InsufficientStock,
        crate::usecase::ErrorCode::Business,
    ];
    const CONSENT: Consent = Consent::Ask(
        "Позначити документ на вилучення (у проведеного документа спершу скасовується проведення)",
    );
    type Input = DocMarkDeletedInput;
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
        input: DocMarkDeletedInput,
        ctx: &mut WriteCtx<'_>,
    ) -> Result<crate::usecase::DocReceipt> {
        ensure_user_editable_doc(&ctx.read(), &input.id)?;
        let d = ctx.mark_document_deleted(&input.id, input.mark)?;
        // built after the commit
        Ok(crate::usecase::DocReceipt::of(&d, Vec::new()))
    }
}
