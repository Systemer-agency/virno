//! `doc.copy {id, date?}` — a copy of a document as an unsaved draft. `date` is the date of the
//! copy (the client's working date); without it the copy is dated like `doc.new`.

use serde_json::Value;

use super::ensure_user_editable_doc;
use crate::error::Result;
use crate::usecase::{Fast, Query};

crate::input! {
    /// `{id, date?}`.
    #[derive(Debug)]
    pub struct DocCopyInput {
        id: ["required", "uuid"],
        date: "date",
    }
}

pub struct DocCopy;

impl Query for DocCopy {
    const NAME: &'static str = "doc.copy";
    /// `CREATE` of the copied document's type. Reading the source needs no separate rule: the copy
    /// is always of the source's type (`WriteCtx::copy_document_on`:
    /// `Document::new(&src.doc_type, ..)`), and `CREATE` of a type implies `READ` of it in the
    /// closure of every view (the chain of actions; `AccessCatalog`, `platform/access/catalog.rs`).
    /// No per-object rules hide individual documents of a readable type (by organization or owner);
    /// when such rules appear, this method must require `READ` of the stored source explicitly. An
    /// accounting scenario covers both: a role with only `CREATE` reads and copies, and a document
    /// of a type without `CREATE` is not copied.
    const ACCESS: crate::usecase::Access = crate::usecase::Access::document(
        crate::platform::access::DocAction::Create,
        crate::usecase::Target::Id("id"),
    );
    const DESCRIPTION: &'static str = "Копія документа (незбережена чернетка)";
    const WORKFLOW: crate::usecase::Workflow = crate::usecase::Workflow {
        next: &["doc.save"],
        ..crate::usecase::Workflow::NONE
    };
    const LABELS: &'static [(&'static str, &'static str)] = super::LABELS;
    const ERRORS: &'static [crate::usecase::ErrorCode] = &[
        crate::usecase::ErrorCode::NotFound,
        crate::usecase::ErrorCode::Business,
    ];
    type Input = DocCopyInput;
    /// Building a form draft is a read: it runs on a reader and never takes the writer.
    type Speed = Fast;
    type Output = Value;

    /// The `Document` envelope of the OpenRPC document.
    fn result_schema() -> Option<serde_json::Value> {
        crate::platform::api::openrpc::result_component("Document")
    }

    fn execute(&self, input: DocCopyInput, ctx: &dyn crate::InteractiveReads) -> Result<Value> {
        ensure_user_editable_doc(ctx, &input.id)?;
        let d = ctx.draft_copy(&input.id, input.date.map(|v| v.into_inner()))?;
        ctx.draft_response(&d, &[])
    }
}
