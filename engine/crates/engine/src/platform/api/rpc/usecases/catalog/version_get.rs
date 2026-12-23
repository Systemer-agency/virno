//! `catalog.version.get {id, version}` — a catalog item as of a given version (read-only view).

use schemars::JsonSchema;
use serde::Serialize;
use serde_json::{Map, Value};

use crate::audit::diff::{self, UserRef};
use crate::error::Result;
use crate::usecase::Query;
use crate::usecase::refs;

crate::input! {
    #[derive(Debug)]
    pub struct CatalogVersionInput {
        id: ["required", "uuid"],
        version: ["required", "positive_integer"],
    }
}

/// Who made a version and how.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct VersionInfoOut {
    pub version: i64,
    pub user: UserRef,
    pub changed_at: String,
    pub action: String,
    pub action_label: String,
}

/// The fields a version adds to the object.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct VersionExtra {
    /// `None` if the object has no stored version with that number (its state before the history).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version_info: Option<VersionInfoOut>,
}

/// A catalog item at a version: the item (`CatalogItem`) and `versionInfo`.
#[derive(Debug, Clone, Serialize)]
pub struct CatalogVersionOutput {
    #[serde(flatten)]
    pub item: Map<String, Value>,
    #[serde(flatten)]
    pub extra: VersionExtra,
}

pub struct CatalogVersionGet;

impl Query for CatalogVersionGet {
    const NAME: &'static str = "catalog.version.get";
    /// `READ` of the item's type.
    const ACCESS: crate::usecase::Access = crate::usecase::Access::catalog(
        crate::platform::access::CatAction::Read,
        crate::usecase::Target::Id("id"),
    );
    const DESCRIPTION: &'static str = "Елемент довідника певної версії з автором";
    const LABELS: &'static [(&'static str, &'static str)] =
        &[("id", "Елемент довідника"), ("version", "Версія")];
    type Speed = crate::usecase::Fast;
    type Input = CatalogVersionInput;
    type Output = CatalogVersionOutput;

    fn result_schema() -> Option<Value> {
        crate::usecase::result_schema_of::<refs::AllOf<refs::CatalogItem, VersionExtra>>()
    }

    fn execute(
        &self,
        input: CatalogVersionInput,
        ctx: &dyn crate::InteractiveReads,
    ) -> Result<CatalogVersionOutput> {
        let item = diff::load_catalog_version(ctx, &input.id, input.version)?;
        let Value::Object(item_json) = ctx.catalog_item_stored_json(&item)? else {
            unreachable!("a catalog item is an object")
        };
        let version_info = match diff::catalog_version_info(ctx, &input.id, input.version)? {
            Some(info) => Some(VersionInfoOut {
                version: info.version,
                user: diff::user_ref(ctx, info.user_id.as_ref())?,
                changed_at: info.changed_at,
                action_label: super::version_list::action_label(&info.action, info.restored_from),
                action: info.action,
            }),
            None => None,
        };
        Ok(CatalogVersionOutput {
            item: item_json,
            extra: VersionExtra { version_info },
        })
    }
}
