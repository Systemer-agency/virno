//! `links.get {id}` — «Пов'язані документи» (структура підпорядкованості), the forest of documents
//! that refer to one another, from the highest ancestors of the document down. They are linked by
//! fields of their headers and table parts (each link has a kind: «оплачує», «коригує», «зведена
//! з»…), by their base document «на підставі» and, in the group «За розрахунками», by the order of
//! settlement within the contract. The core builds the tree (`platform::links::graph`): repeats,
//! groups by kind, limits of 20 documents per group and 300 nodes, and the same access rules for
//! every kind. A node shows what the journal shows for its document and, for an invoice for
//! payment, how much of it is paid.

use schemars::JsonSchema;
use serde::Serialize;
use serde_json::Value;

use super::node::{CallerScope, RelatedNode, node_of};
use crate::ctx::ReadCtx;
use crate::error::{Error, Result};
use crate::platform::links::graph::{Budget, graph};
use crate::usecase::Query;

// The related documents of a document.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct RelatedForest {
    // The highest ancestors with their trees (no `tree`: the client and the server are one release
    // of epoch 9).
    pub roots: Vec<RelatedNode>,
}

crate::input! {
    /// `{id}` of a document.
    #[derive(Debug)]
    pub struct LinksGetInput {
        id: ["required", "uuid"],
    }
}

pub struct LinksGet;

impl Query for LinksGet {
    const NAME: &'static str = "links.get";
    /// `READ` of the document; the tree leaves out documents of types without `READ`.
    const ACCESS: crate::usecase::Access = crate::usecase::Access::document(
        crate::platform::access::DocAction::Read,
        crate::usecase::Target::Id("id"),
    );
    const DESCRIPTION: &'static str = "Дерево";
    const DETAILS: &'static str =
        "roots — предки з деревами; more — решта групи (links.group.list).";
    const LABELS: &'static [(&'static str, &'static str)] = &[("id", "Документ")];
    type Speed = crate::usecase::SlowOnLargeData;
    type Input = LinksGetInput;
    type Output = RelatedForest;

    fn result_schema() -> Option<Value> {
        crate::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(&self, input: LinksGetInput, ctx: &ReadCtx<'_>) -> Result<RelatedForest> {
        let scope = CallerScope::of(ctx);
        let forest = graph(ctx, &scope, &input.id, Budget::default())?;
        let mut roots = Vec::with_capacity(forest.roots.len());
        for r in forest.roots {
            roots.push(node_of(ctx, &scope, r)?);
        }
        if roots.is_empty() {
            return Err(Error::internal("дерево пов'язаних документів без кореня"));
        }
        Ok(RelatedForest { roots })
    }
}
