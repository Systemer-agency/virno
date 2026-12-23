//! `doc.version.restore {id, version, expectedVersion}` — creates a new version of a document with
//! the content of an old one. A posted document is reposted; a closed period gives 1002, a stale
//! form 1005, a document marked for deletion 1006.

use serde_json::Value;

use crate::ctx::WriteCtx;
use crate::error::Result;
use crate::usecase::Command;

crate::input! {
    #[derive(Debug)]
    pub struct DocRestoreVersionInput {
        id: ["required", "uuid"],
        version: ["required", "positive_integer"],
        expectedVersion: ["required", "positive_integer"],
    }
}

pub struct DocVersionRestore;

const LABELS: &[(&str, &str)] = &[
    ("id", "Документ"),
    ("version", "Версія"),
    ("expectedVersion", "Версія у формі"),
];

impl Command for DocVersionRestore {
    const EFFECT: crate::usecase::WriteEffect = crate::usecase::WriteEffect::Ledger;
    const DRY_RUN: crate::usecase::DryRun = crate::usecase::DryRun::Person;
    const NAME: &'static str = "doc.version.restore";
    /// `EDIT`, and `POST` too for a posted document: it is reposted (the baseline).
    const ACCESS: crate::usecase::Access = crate::usecase::Access::document(
        crate::platform::access::DocAction::Edit,
        crate::usecase::Target::Id("id"),
    )
    .rule(crate::usecase::Rule::Repost);
    const DESCRIPTION: &'static str =
        "Відновлення вмісту попередньої версії документа як нової версії";
    const WORKFLOW: crate::usecase::Workflow = crate::usecase::Workflow {
        requires: &["doc.version.list"],
        preview: Some("doc.version.diff"),
        ..crate::usecase::Workflow::NONE
    };
    const LABELS: &'static [(&'static str, &'static str)] = LABELS;
    const AUDIT_KIND: Option<crate::audit::AuditKind> = Some(crate::audit::AuditKind::Document);
    const ERRORS: &'static [crate::usecase::ErrorCode] = &[
        crate::usecase::ErrorCode::NotFound,
        crate::usecase::ErrorCode::Conflict,
        crate::usecase::ErrorCode::PeriodLocked,
        crate::usecase::ErrorCode::Business,
    ];
    type Input = DocRestoreVersionInput;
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
        input: DocRestoreVersionInput,
        ctx: &mut WriteCtx<'_>,
    ) -> Result<crate::usecase::DocReceipt> {
        super::ensure_user_editable_doc(ctx, &input.id)?;
        let doc = ctx.restore_document_version(&input.id, input.version, input.expected_version)?;
        // built after the commit
        crate::usecase::DocReceipt::posted(ctx, &doc, Vec::new())
    }
}
