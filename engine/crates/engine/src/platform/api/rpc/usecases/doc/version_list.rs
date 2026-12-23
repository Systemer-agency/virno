//! `doc.version.list {id}` — the version history of a document: who, when and what changed.

use schemars::JsonSchema;
use serde::Serialize;
use serde_json::Value;

use super::DocIdInput;
use crate::audit::diff::{self, ChangeSummary, ModuleRef, UserRef, VersionInfo};
use crate::codes::CodeEnum;
use crate::document::{DocVersionAction, Document};
use crate::error::Result;
use crate::usecase::Query;

/// A version of a document in its history.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DocVersionRow {
    pub version: i64,
    /// `SAVE`, `POST`, `UNPOST`, `MARK_DELETED`, `UNMARK_DELETED`, …
    #[schemars(extend("enum" = <DocVersionAction as CodeEnum>::CODES))]
    pub action: String,
    pub action_label: String,
    /// The document status this version left (`DRAFT`, `POSTED`, …).
    pub status: Option<String>,
    pub changed_at: String,
    pub user: UserRef,
    /// The content differs from the previous version (`false` for a repost without changes).
    pub content_changed: bool,
    /// The version a restore brought back.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub restored_from: Option<i64>,
    /// What changed against the previous version (not for the first one).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub summary: Option<ChangeSummary>,
    /// The module, with its version, that wrote this version («хто записав»: the author of a write
    /// is the module of the document's type).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub module: Option<ModuleRef>,
}

pub struct DocVersionList;

/// The Ukrainian label of a version in the history.
#[expect(
    clippy::fn_params_excessive_bools,
    reason = "two facts of the one caller about its row (the first version, a changed content), named at the call"
)]
pub(crate) fn version_label(
    v: &VersionInfo,
    first: bool,
    prev: Option<&Document>,
    content_changed: bool,
) -> String {
    if let Some(n) = v.restored_from {
        return format!("Відновлено з версії {n}");
    }
    // An action code from a newer version of the program is shown as stored.
    let Some(action) = DocVersionAction::parse(&v.action) else {
        return v.action.clone();
    };
    match action {
        DocVersionAction::Save if first => "Створено".into(),
        DocVersionAction::Save => "Змінено".into(),
        DocVersionAction::Post if prev.is_some_and(Document::is_posted) => {
            if content_changed {
                "Перепроведено".into()
            } else {
                "Перепроведено (без змін)".into()
            }
        }
        DocVersionAction::Post => "Проведено".into(),
        DocVersionAction::Unpost => "Скасовано проведення".into(),
        DocVersionAction::MarkDeleted => "Позначено на вилучення".into(),
        DocVersionAction::UnmarkDeleted => "Знято позначку на вилучення".into(),
    }
}

impl Query for DocVersionList {
    const NAME: &'static str = "doc.version.list";
    /// `READ` of the document's type.
    const ACCESS: crate::usecase::Access = crate::usecase::Access::document(
        crate::platform::access::DocAction::Read,
        crate::usecase::Target::Id("id"),
    );
    const DESCRIPTION: &'static str = "Історія версій документа: автор, час, дія і що змінилося";
    const LABELS: &'static [(&'static str, &'static str)] = super::LABELS;
    type Speed = crate::usecase::Fast;
    type Input = DocIdInput;
    type Output = Vec<DocVersionRow>;

    fn result_schema() -> Option<Value> {
        crate::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(
        &self,
        input: DocIdInput,
        ctx: &dyn crate::InteractiveReads,
    ) -> Result<Vec<DocVersionRow>> {
        ctx.document(&input.id)?;
        let mut out = Vec::new();
        let mut prev: Option<Document> = None;
        for (i, v) in diff::doc_versions(ctx, &input.id)?.into_iter().enumerate() {
            let doc = diff::load_doc_version(ctx, &input.id, v.version)?;
            let (changed, summary) = match &prev {
                Some(p) => {
                    let d =
                        diff::diff_documents(ctx, p, &doc, Default::default(), Default::default())?;
                    let changed =
                        !(d.fields.is_empty() && d.tables.is_empty() && d.totals.is_empty());
                    (changed, Some(diff::ChangeSummary::of(&d)))
                }
                None => (true, None),
            };
            let label = version_label(&v, i == 0, prev.as_ref(), changed);
            out.push(DocVersionRow {
                version: v.version,
                user: diff::user_ref(ctx, v.user_id.as_ref())?,
                content_changed: changed && v.same_as.is_none(),
                action: v.action,
                action_label: label,
                status: v.status,
                changed_at: v.changed_at,
                restored_from: v.restored_from,
                summary,
                module: v.module,
            });
            prev = Some(doc);
        }
        Ok(out)
    }
}
