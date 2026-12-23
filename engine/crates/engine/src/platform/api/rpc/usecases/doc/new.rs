//! `doc.new {type, org, basedOn?, date?}` — a new unsaved draft, filled with defaults or from the
//! source document («ввести на підставі»). Without `date` the draft is dated today, or the first
//! open day if today is in the closed period; on a source it is not earlier than the source's date.
//! A given `date` is kept on a source too: if the date rule «на підставі» rejects it, the bound
//! comes back in `fieldStates.date.hint`, and saving rejects it.
//!
//! With a source, the type's `based_on_check` runs first: if the type cannot currently be entered
//! on it, the call fails with the reason (1006). The field links of the choice parameters then run
//! on the filled draft; what they cleared comes back as `choiceNotices`.

use serde_json::Value;

use crate::error::Result;
use crate::usecase::{Fast, Query};

crate::input! {
    #[derive(Debug)]
    pub struct DocNewInput {
        "type": ["required", "string"],
        org: ["required", "uuid"],
        basedOn: "uuid",
        date: "date",
    }
}

pub struct DocNew;

impl Query for DocNew {
    const NAME: &'static str = "doc.new";
    /// `CREATE` of the type; `READ` of the «на підставі» source `basedOn` follows the rule for
    /// every param that names a document («Посилання в параметрах», `access::check::param_refs`).
    const ACCESS: crate::usecase::Access = crate::usecase::Access::document(
        crate::platform::access::DocAction::Create,
        crate::usecase::Target::Param("type"),
    );
    const DESCRIPTION: &'static str = "Нова незбережена чернетка (типова або на підставі)";
    const WORKFLOW: crate::usecase::Workflow = crate::usecase::Workflow {
        next: &["doc.save"],
        ..crate::usecase::Workflow::NONE
    };
    const LABELS: &'static [(&'static str, &'static str)] = super::LABELS;
    const ERRORS: &'static [crate::usecase::ErrorCode] = &[
        crate::usecase::ErrorCode::NotFound,
        crate::usecase::ErrorCode::Business,
    ];
    type Input = DocNewInput;
    /// Building a form draft is a read: it runs on a reader and never takes the writer.
    type Speed = Fast;
    type Output = Value;

    /// The `Document` envelope of the OpenRPC document.
    fn result_schema() -> Option<serde_json::Value> {
        crate::platform::api::openrpc::result_component("Document")
    }

    fn execute(&self, input: DocNewInput, ctx: &dyn crate::InteractiveReads) -> Result<Value> {
        // An unknown type: 1001 on `type` with the near codes (x-valuesFrom meta.documentTypes).
        crate::usecase::codes::check(
            ctx.app(),
            crate::usecase::codes::CodeKind::DocumentType,
            "type",
            &input.r#type,
        )?;
        let based_on = input
            .based_on
            .map(|v| crate::platform::typed::AnyDocRef(v.into_inner()));
        let draft = ctx.draft_new(
            &input.r#type,
            &input.org,
            based_on,
            input.date.map(|v| v.into_inner()),
        )?;
        let mut v = ctx.draft_response(&draft.doc, &draft.notices)?;
        // What the document took from its base document: the remainder or the whole of it.
        if let Some(take) = draft.take {
            v["basedOnTake"] = serde_json::to_value(take)?;
        }
        Ok(v)
    }
}
