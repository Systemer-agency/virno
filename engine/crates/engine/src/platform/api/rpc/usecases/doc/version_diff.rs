//! `doc.version.diff {id, from, to? | doc?}` — what changed between two versions of a document, or
//! between a version and the unsaved form.

use chrono::NaiveDate;
use indexmap::IndexMap;
use schemars::{Schema, SchemaGenerator, json_schema};
use serde_json::Value;

use crate::audit::diff::{self, DocDiff, VersionRef};
use crate::error::{Error, Result};
use crate::fields::Row;
use crate::platform::api::openrpc::extensions::Ext;
use crate::usecase::Query;

crate::input! {
    #[derive(Debug)]
    pub struct DocDiffInput {
        id: ["required", "uuid"],
        from: ["required", "positive_integer"],
        to: "positive_integer",
        doc: "object",
    }
    objects { doc: DocumentDraft }
}

/// A document being edited, as `doc.version.diff {doc}` compares it with the saved one. This type
/// is the single source for the param schema, the input check and the reading here. The document
/// type's metadata describes the header, tables and totals (`x-bodyRef`).
#[derive(Debug, Clone, Default, serde::Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(
    title = "Документ у формі",
    description = "Незбережений стан документа: поля, яких немає, беруться зі збереженого"
)]
pub struct DocumentDraft {
    /// Номер документа
    #[serde(default)]
    pub number: Option<String>,
    /// Дата документа
    #[serde(default)]
    #[schemars(with = "Option<crate::usecase::refs::Date>")]
    pub date: Option<NaiveDate>,
    /// Коментар
    #[serde(default)]
    pub comment: Option<String>,
    #[serde(default)]
    #[schemars(schema_with = "header_schema")]
    pub header: Option<Row>,
    #[serde(default)]
    #[schemars(schema_with = "tables_schema")]
    pub tables: Option<IndexMap<String, Vec<Row>>>,
    #[serde(default)]
    #[schemars(schema_with = "totals_schema")]
    pub totals: Option<Row>,
}

impl crate::usecase::ParsedObject for DocumentDraft {}

/// A part of a document by the metadata of its type (`x-bodyRef`: `doc:{type}`).
fn doc_body(description: &str, items: Option<Value>) -> Schema {
    let mut s = json_schema!({
        "type": "object",
        "description": description,
        (Ext::BodyRef.key()): "doc:{type}",
    });
    if let Some(items) = items {
        s.insert("additionalProperties".into(), items);
    }
    s
}

fn header_schema(_: &mut SchemaGenerator) -> Schema {
    doc_body("Поля шапки за видом документа", None)
}

fn tables_schema(_: &mut SchemaGenerator) -> Schema {
    doc_body(
        "Табличні частини: код таблиці → список рядків",
        Some(
            serde_json::json!({"type": "array", "items": {"type": "object", "description": "Рядок таблиці: код поля → значення", "additionalProperties": {"description": "значення поля рядка"}}}),
        ),
    )
}

fn totals_schema(_: &mut SchemaGenerator) -> Schema {
    doc_body("Підсумки документа", None)
}

pub struct DocVersionDiff;

const LABELS: &[(&str, &str)] = &[
    ("id", "Документ"),
    ("from", "Версія «було»"),
    ("to", "Версія «стало»"),
    ("doc", "Незаписана форма"),
];

impl Query for DocVersionDiff {
    const NAME: &'static str = "doc.version.diff";
    /// `READ` of the document's type.
    const ACCESS: crate::usecase::Access = crate::usecase::Access::document(
        crate::platform::access::DocAction::Read,
        crate::usecase::Target::Id("id"),
    );
    const DESCRIPTION: &'static str =
        "Порівняння двох версій документа або версії з незаписаною формою";
    const WORKFLOW: crate::usecase::Workflow = crate::usecase::Workflow {
        requires: &["doc.version.list"],
        next: &["doc.version.restore"],
        ..crate::usecase::Workflow::NONE
    };
    const LABELS: &'static [(&'static str, &'static str)] = LABELS;
    type Speed = crate::usecase::Fast;
    type Input = DocDiffInput;
    type Output = DocDiff;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(&self, input: DocDiffInput, ctx: &dyn crate::InteractiveReads) -> Result<DocDiff> {
        let id = *input.id;
        if input.to.is_some() && input.doc.is_some() {
            return Err(Error::field(
                "doc",
                "Вкажіть або версію «стало», або незаписану форму, але не обидві",
            ));
        }
        let current = ctx.document(&id)?;
        let old = diff::load_doc_version(ctx, &id, input.from)?;
        let from = match diff::doc_version_info(ctx, &id, input.from)? {
            Some(v) => v.version_ref(ctx)?,
            None => VersionRef::default(),
        };
        let (new, to) = match input.doc {
            Some(form) => {
                let form =
                    crate::usecase::read_object::<DocumentDraft>(&Value::Object(form), "doc")?;
                let mut doc = current.clone();
                if let Some(n) = form.number {
                    doc.number = n;
                }
                if let Some(d) = form.date {
                    doc.date = d;
                }
                if let Some(c) = form.comment {
                    doc.comment = c;
                }
                if let Some(h) = form.header {
                    doc.header = h;
                }
                if let Some(t) = form.tables {
                    doc.tables = t;
                }
                if let Some(t) = form.totals {
                    doc.totals = t;
                }
                (doc, VersionRef::default())
            }
            None => {
                // saturate: an optional parameter: the difference up to the current version
                let to = input.to.unwrap_or(current.version);
                let doc = diff::load_doc_version(ctx, &id, to)?;
                let info = diff::doc_version_info(ctx, &id, to)?;
                let r = match info {
                    Some(v) => v.version_ref(ctx)?,
                    None => VersionRef::default(),
                };
                (doc, r)
            }
        };
        diff::diff_documents(ctx, &old, &new, from, to)
    }
}
