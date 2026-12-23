//! `catalog.version.diff {id, from, to? | item?}` — what changed between two versions of a catalog item
//! or between a version and the unsaved card.

use schemars::{Schema, SchemaGenerator, json_schema};
use serde_json::Value;

use crate::audit::diff::{self, CatalogDiff, VersionRef};
use crate::error::{Error, Result};
use crate::fields::Row;
use crate::platform::api::openrpc::extensions::Ext;
use crate::usecase::Query;

crate::input! {
    #[derive(Debug)]
    pub struct CatalogDiffInput {
        id: ["required", "uuid"],
        from: ["required", "positive_integer"],
        to: "positive_integer",
        item: "object",
    }
    objects { item: CatalogItemDraft }
}

/// A catalog item being edited, as `catalog.version.diff {item}` compares it with the saved one.
/// This type is the single source for the param schema, the input check and the reading here. The
/// metadata of the catalog kind describes its `data` (`x-bodyRef`).
#[derive(Debug, Clone, Default, serde::Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(
    title = "Елемент довідника у формі",
    description = "Незбережений стан елемента: поля, яких немає, беруться зі збереженого"
)]
pub struct CatalogItemDraft {
    /// Код елемента
    #[serde(default)]
    pub code: Option<String>,
    /// Найменування
    #[serde(default)]
    pub name: Option<String>,
    /// Група (батьківський елемент); null — без групи
    #[serde(default, deserialize_with = "present")]
    pub parent: Option<Option<kernel::Id>>,
    #[serde(default)]
    #[schemars(schema_with = "data_schema")]
    pub data: Option<Row>,
}

impl crate::usecase::ParsedObject for CatalogItemDraft {}

/// A key that is present, even with `null` (with `parent: null` the item leaves its group).
fn present<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<Option<kernel::Id>>, D::Error> {
    <Option<kernel::Id> as serde::Deserialize>::deserialize(d).map(Some)
}

fn data_schema(_: &mut SchemaGenerator) -> Schema {
    json_schema!({
        "type": "object",
        "description": "Поля елемента за видом довідника",
        (Ext::BodyRef.key()): "catalog:{type}",
    })
}

pub struct CatalogVersionDiff;

impl Query for CatalogVersionDiff {
    const NAME: &'static str = "catalog.version.diff";
    /// `READ` of the item's type.
    const ACCESS: crate::usecase::Access = crate::usecase::Access::catalog(
        crate::platform::access::CatAction::Read,
        crate::usecase::Target::Id("id"),
    );
    const DESCRIPTION: &'static str =
        "Порівняння двох версій елемента довідника або версії з незаписаною карткою";
    const WORKFLOW: crate::usecase::Workflow = crate::usecase::Workflow {
        requires: &["catalog.version.list"],
        next: &["catalog.version.restore"],
        ..crate::usecase::Workflow::NONE
    };
    const LABELS: &'static [(&'static str, &'static str)] = &[
        ("id", "Елемент довідника"),
        ("from", "Версія «було»"),
        ("to", "Версія «стало»"),
        ("item", "Незаписана картка"),
    ];
    type Speed = crate::usecase::Fast;
    type Input = CatalogDiffInput;
    type Output = CatalogDiff;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(
        &self,
        input: CatalogDiffInput,
        ctx: &dyn crate::InteractiveReads,
    ) -> Result<CatalogDiff> {
        let id = *input.id;
        if input.to.is_some() && input.item.is_some() {
            return Err(Error::field(
                "item",
                "Вкажіть або версію «стало», або незаписану картку, але не обидві",
            ));
        }
        let current = ctx.catalog_item(&id)?;
        let old = diff::load_catalog_version(ctx, &id, input.from)?;
        let from = match diff::catalog_version_info(ctx, &id, input.from)? {
            Some(v) => v.version_ref(ctx)?,
            None => VersionRef {
                version: Some(input.from),
                ..VersionRef::default()
            },
        };
        let (new, to) = match input.item {
            Some(form) => {
                let form =
                    crate::usecase::read_object::<CatalogItemDraft>(&Value::Object(form), "item")?;
                let mut item = current.clone();
                if let Some(c) = form.code {
                    item.code = c;
                }
                if let Some(n) = form.name {
                    item.name = n;
                }
                if let Some(p) = form.parent {
                    item.parent = p;
                }
                if let Some(d) = form.data {
                    item.data = d;
                }
                (item, VersionRef::default())
            }
            None => {
                // saturate: an optional parameter: the difference up to the current version
                let to = input.to.unwrap_or(current.version);
                let item = diff::load_catalog_version(ctx, &id, to)?;
                let r = match diff::catalog_version_info(ctx, &id, to)? {
                    Some(v) => v.version_ref(ctx)?,
                    None => VersionRef {
                        version: Some(to),
                        ..VersionRef::default()
                    },
                };
                (item, r)
            }
        };
        diff::diff_catalog_items(ctx, &old, &new, from, to)
    }
}
