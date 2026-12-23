//! `meta.catalogTypes` — catalog types with their fields and the LIVR rules of an item
//! (`livr: {item, group}`, see `usecase::meta_schema`).

use schemars::JsonSchema;
use serde::Serialize;
use serde_json::{Map, Value};

use crate::app::App;
use crate::error::Result;
use crate::meta::CatalogTypeMeta;
use crate::platform::artifacts::{Artifact, OfBuild};
use crate::usecase::NoInput;
use crate::usecase::meta_schema::catalog_rules;

/// The LIVR rules of a catalog item: of an element and of a group.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct CatalogLivr {
    #[schemars(with = "crate::usecase::refs::LivrSchema")]
    pub item: Map<String, Value>,
    #[schemars(with = "crate::usecase::refs::LivrSchema")]
    pub group: Map<String, Value>,
}

/// A catalog type of `meta.catalogTypes`: its metadata and its LIVR rules.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct CatalogTypeInfo {
    #[serde(flatten)]
    pub meta: CatalogTypeMeta,
    pub livr: CatalogLivr,
}

impl CatalogTypeInfo {
    pub fn of(meta: &CatalogTypeMeta) -> Self {
        let mut rules = catalog_rules(meta);
        let mut take = |k: &str| match rules.get_mut(k).map(Value::take) {
            Some(Value::Object(m)) => m,
            _ => Map::new(),
        };
        CatalogTypeInfo {
            livr: CatalogLivr {
                item: take("item"),
                group: take("group"),
            },
            meta: meta.clone(),
        }
    }
}

pub struct MetaCatalogTypes;

impl Artifact for MetaCatalogTypes {
    const NAME: &'static str = "meta.catalogTypes";
    const ACCESS: crate::usecase::Access = crate::usecase::Access::Anonymous;
    const DESCRIPTION: &'static str = "Типи довідників з правилами LIVR (livr.item, livr.group)";
    type Input = NoInput;
    type Output = Vec<CatalogTypeInfo>;
    type Scope = OfBuild;
    type Speed = crate::usecase::Fast;

    fn result_schema() -> Option<Value> {
        crate::usecase::result_schema_of::<Self::Output>()
    }

    fn build(&self, _input: NoInput, app: &App) -> Result<Vec<CatalogTypeInfo>> {
        Ok(app.catalog_metas().map(CatalogTypeInfo::of).collect())
    }
}
