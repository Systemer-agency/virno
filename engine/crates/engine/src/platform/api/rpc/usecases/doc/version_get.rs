//! `doc.version.get {id, version}` — the snapshot of a document at a version (read-only view) with
//! who saved it and when.

use schemars::JsonSchema;
use serde::Serialize;
use serde_json::{Map, Value};

use crate::audit::diff::{self, UserRef};
use crate::error::Result;
use crate::usecase::Query;
use crate::usecase::refs;

crate::input! {
    #[derive(Debug)]
    pub struct DocVersionInput {
        id: ["required", "uuid"],
        version: ["required", "integer"],
    }
}

/// Who saved a version of a document and how.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DocVersionInfo {
    pub version: i64,
    pub user: UserRef,
    pub changed_at: String,
    pub action: String,
    /// The version a restore brought back.
    pub restored_from: Option<i64>,
}

/// The fields a version adds to the document.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DocVersionExtra {
    /// `None` if the document has no stored version with that number.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version_info: Option<DocVersionInfo>,
}

/// A document at a version: the document (`Document`) and `versionInfo`.
#[derive(Debug, Clone, Serialize)]
pub struct DocVersionOutput {
    #[serde(flatten)]
    pub doc: Map<String, Value>,
    #[serde(flatten)]
    pub extra: DocVersionExtra,
}

pub struct DocVersionGet;

impl Query for DocVersionGet {
    const NAME: &'static str = "doc.version.get";
    /// `READ` of the document's type.
    const ACCESS: crate::usecase::Access = crate::usecase::Access::document(
        crate::platform::access::DocAction::Read,
        crate::usecase::Target::Id("id"),
    );
    const DESCRIPTION: &'static str = "Знімок документа певної версії з автором";
    const LABELS: &'static [(&'static str, &'static str)] = super::LABELS;
    type Speed = crate::usecase::Fast;
    type Input = DocVersionInput;
    type Output = DocVersionOutput;

    fn result_schema() -> Option<Value> {
        crate::usecase::result_schema_of::<refs::AllOf<refs::Document, DocVersionExtra>>()
    }

    fn execute(
        &self,
        input: DocVersionInput,
        ctx: &dyn crate::InteractiveReads,
    ) -> Result<DocVersionOutput> {
        let id = *input.id;
        let doc = diff::load_doc_version(ctx, &id, input.version)?;
        let info = diff::doc_version_info(ctx, &id, input.version)?;
        let Value::Object(doc_json) = ctx.document_json(&doc)? else {
            unreachable!("a document is an object")
        };
        let version_info = match info {
            Some(info) => Some(DocVersionInfo {
                version: info.version,
                user: diff::user_ref(ctx, info.user_id.as_ref())?,
                changed_at: info.changed_at,
                action: info.action,
                restored_from: info.restored_from,
            }),
            None => None,
        };
        Ok(DocVersionOutput {
            doc: doc_json,
            extra: DocVersionExtra { version_info },
        })
    }
}
