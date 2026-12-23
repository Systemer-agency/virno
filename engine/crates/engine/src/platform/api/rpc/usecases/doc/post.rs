//! `doc.post {id}` — posts (or reposts) a document.

use serde_json::Value;

use super::{DocIdInput, ensure_user_editable_doc};
use crate::ctx::WriteCtx;
use crate::error::Result;
use crate::usecase::Command;

pub struct DocPost;

impl Command for DocPost {
    const EFFECT: crate::usecase::WriteEffect = crate::usecase::WriteEffect::Ledger;
    /// The assistant tries out the document before the user saves or posts it, so a dry run is open
    /// to a read-only agent token.
    const DRY_RUN: crate::usecase::DryRun = crate::usecase::DryRun::ReadToken;
    const NAME: &'static str = "doc.post";
    /// `POST` of the document's type.
    const ACCESS: crate::usecase::Access = crate::usecase::Access::document(
        crate::platform::access::DocAction::Post,
        crate::usecase::Target::Id("id"),
    );
    const DESCRIPTION: &'static str = "Проведення (перепроведення) документа";
    const WORKFLOW: crate::usecase::Workflow = crate::usecase::Workflow {
        requires: &["doc.save"],
        next: &["doc.movements.get"],
        inverse: Some("doc.unpost"),
        ..crate::usecase::Workflow::NONE
    };
    const LABELS: &'static [(&'static str, &'static str)] = super::LABELS;
    const ERRORS: &'static [crate::usecase::ErrorCode] = &[
        crate::usecase::ErrorCode::NotFound,
        crate::usecase::ErrorCode::PeriodLocked,
        crate::usecase::ErrorCode::InsufficientStock,
        crate::usecase::ErrorCode::Business,
    ];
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
        let (d, notices) = ctx.post_document_noticed(&input.id)?;
        // Posting filled a blank contract of a draft with the «Основний договір», reported as on
        // saving; the representation is built after the commit.
        crate::usecase::DocReceipt::posted(ctx, &d, notices)
    }
}
