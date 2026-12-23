//! `catalog.version.list {id}` — the version history of a catalog item. An item not changed since
//! the history started has one row: its current state as version `initial`.

use schemars::JsonSchema;
use serde::Serialize;
use serde_json::Value;

use crate::audit::diff::{self, ChangeSummary, UserRef};
use crate::catalog::CatalogItem;
use crate::error::Result;
use crate::usecase::Query;

crate::input! {
    #[derive(Debug)]
    pub struct CatalogIdInput {
        id: ["required", "uuid"],
    }
}

/// A version of a catalog item in its history.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct VersionRow {
    pub version: i64,
    /// What the version did ([`crate::catalog::CatalogVersionAction`]).
    #[schemars(extend("enum" = <crate::catalog::CatalogVersionAction as crate::codes::CodeEnum>::CODES))]
    pub action: String,
    pub action_label: String,
    pub user: UserRef,
    pub changed_at: String,
    /// The version a restore brought back.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub restored_from: Option<i64>,
    /// What changed against the previous version (not for the first one).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub summary: Option<ChangeSummary>,
}

pub struct CatalogVersionList;

pub(crate) fn action_label(action: &str, restored_from: Option<i64>) -> String {
    match (action, restored_from) {
        (_, Some(n)) => format!("Відновлено з версії {n}"),
        ("INITIAL", _) => "Початковий стан".into(),
        ("CREATE", _) => "Створено".into(),
        ("SAVE", _) => "Змінено".into(),
        ("MARK_DELETED", _) => "Позначено на вилучення".into(),
        ("UNMARK_DELETED", _) => "Знято позначку на вилучення".into(),
        (other, _) => other.into(),
    }
}

impl Query for CatalogVersionList {
    const NAME: &'static str = "catalog.version.list";
    /// `READ` of the item's type.
    const ACCESS: crate::usecase::Access = crate::usecase::Access::catalog(
        crate::platform::access::CatAction::Read,
        crate::usecase::Target::Id("id"),
    );
    const DESCRIPTION: &'static str =
        "Історія версій елемента довідника: автор, час, дія і що змінилося";
    const LABELS: &'static [(&'static str, &'static str)] = &[("id", "Елемент довідника")];
    type Speed = crate::usecase::Fast;
    type Input = CatalogIdInput;
    type Output = Vec<VersionRow>;

    fn result_schema() -> Option<Value> {
        crate::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(
        &self,
        input: CatalogIdInput,
        ctx: &dyn crate::InteractiveReads,
    ) -> Result<Vec<VersionRow>> {
        let current = ctx.catalog_item(&input.id)?;
        let versions = diff::catalog_versions(ctx, &input.id)?;
        if versions.is_empty() {
            return Ok(vec![VersionRow {
                version: current.version,
                action: "INITIAL".into(),
                action_label: action_label("INITIAL", None),
                user: diff::user_ref(ctx, current.updated_by.as_ref())?,
                changed_at: current.updated_at,
                restored_from: None,
                summary: None,
            }]);
        }
        let mut out = Vec::new();
        let mut prev: Option<CatalogItem> = None;
        for v in versions {
            let item = diff::load_catalog_version(ctx, &input.id, v.version)?;
            let summary = match &prev {
                Some(p) => Some(diff::catalog_change(ctx, p, &item)?),
                None => None,
            };
            out.push(VersionRow {
                version: v.version,
                action_label: action_label(&v.action, v.restored_from),
                action: v.action,
                user: diff::user_ref(ctx, v.user_id.as_ref())?,
                changed_at: v.changed_at,
                restored_from: v.restored_from,
                summary,
            });
            prev = Some(item);
        }
        Ok(out)
    }
}
