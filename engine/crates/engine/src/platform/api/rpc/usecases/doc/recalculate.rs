//! `doc.recalculate {doc, changed?}` — recalculates a document's amounts without saving it.
//!
//! `changed` lists the paths the user changed since the last response the client applied
//! (`counterparty`, `goods[2].item`). The engine first applies the field links of the choice
//! parameters (clears a contract of another counterparty, fills in the only matching one), then the
//! type recalculates. What the links did comes back as `choiceNotices: [{field, message}]`;
//! `doc.save` ignores that field. Without `changed` nothing is cleared or filled.

use serde_json::{Value, json};

use crate::error::Result;
use crate::usecase::{DocInput, Fast, InputCtx, Query, Validate};

/// `{doc, changed?}`.
#[derive(Debug, Clone)]
pub struct DocRecalcInput {
    pub doc: DocInput,
    pub changed: Vec<String>,
}

fn extra() -> Value {
    json!({"changed": {"list_of": "string"}})
}

impl Validate for DocRecalcInput {
    fn validate(data: Value, ctx: &InputCtx<'_>) -> Result<Self> {
        let doc = DocInput::validate_with(data, ctx, &extra())?;
        let changed = doc
            .params
            .get("changed")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
                    .collect()
            })
            // saturate: a document type without tables recalculates none
            .unwrap_or_default();
        Ok(DocRecalcInput { doc, changed })
    }

    fn schema() -> Value {
        let mut schema = DocInput::schema();
        if let (Some(m), Value::Object(extra)) = (schema.as_object_mut(), extra()) {
            m.extend(extra);
        }
        schema
    }
}

pub struct DocRecalculate;

impl Query for DocRecalculate {
    const NAME: &'static str = "doc.recalculate";
    /// `EDIT` of the type (`CREATE` for a document not saved yet), plus `READ` of the documents the
    /// body newly refers to.
    const ACCESS: crate::usecase::Access = crate::usecase::Access::document(
        crate::platform::access::DocAction::Edit,
        crate::usecase::Target::Body("doc"),
    )
    .rule(crate::usecase::Rule::New("doc"));
    const DESCRIPTION: &'static str =
        "Перерахунок сум документа без збереження (зі зв'язками змінених полів)";
    const WORKFLOW: crate::usecase::Workflow = crate::usecase::Workflow {
        next: &["doc.save"],
        ..crate::usecase::Workflow::NONE
    };
    const LABELS: &'static [(&'static str, &'static str)] = super::LABELS;
    const ERRORS: &'static [crate::usecase::ErrorCode] = &[
        crate::usecase::ErrorCode::NotFound,
        crate::usecase::ErrorCode::Business,
    ];
    type Input = DocRecalcInput;
    /// Building a form draft is a read: it runs on a reader and never takes the writer.
    type Speed = Fast;
    type Output = Value;

    /// The `Document` envelope of the OpenRPC document.
    fn result_schema() -> Option<serde_json::Value> {
        crate::platform::api::openrpc::result_component("Document")
    }

    fn execute(&self, input: DocRecalcInput, ctx: &dyn crate::InteractiveReads) -> Result<Value> {
        let changed = input.changed;
        input.doc.run_read(|doc| {
            let (d, notices) = ctx.draft_recalc(doc, &changed)?;
            ctx.draft_response(&d, &notices)
        })
    }
}
