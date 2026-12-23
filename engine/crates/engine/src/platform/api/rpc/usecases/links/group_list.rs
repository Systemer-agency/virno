//! `links.group.list {id, node, kind | settlement, offset}` — the next documents of a group in the
//! tree of related documents. A group shows its first 20, and the rest come here in pages of 20, in
//! the same order, each node with its own subtree; documents the tree of `id` already shows are
//! repeats. It is a separate use case (one result type per method) over the tree of `links.get`.

use schemars::JsonSchema;
use serde::Serialize;
use serde_json::Value;

use super::node::{CallerScope, RelatedNode, node_of};
use crate::ctx::ReadCtx;
use crate::error::{Error, Result};
use crate::platform::links::LinkKind;
use crate::platform::links::graph::{Budget, Group, GroupPage, expand};
use crate::usecase::Query;

crate::input! {
    /// `{id, node, kind | settlement, offset}`.
    #[derive(Debug)]
    pub struct LinksExpandInput {
        id: ["required", "uuid"],
        node: ["required", "uuid"],
        kind: ["trim", {"one_of": LinkKind}],
        settlement: "boolean",
        offset: ["required", "integer", {"min_number": 0}],
    }
}

// A page of one group of a node's children.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct RelatedPage {
    // The next documents of the group, in its order (up to 20).
    pub children: Vec<RelatedNode>,
    // left after them
    pub more: usize,
}

pub struct LinksGroupList;

impl Query for LinksGroupList {
    const NAME: &'static str = "links.group.list";
    /// `READ` of the form's document, as in `links.get`; the page leaves out documents of types
    /// without `READ`.
    const ACCESS: crate::usecase::Access = crate::usecase::Access::document(
        crate::platform::access::DocAction::Read,
        crate::usecase::Target::Id("id"),
    );
    const DESCRIPTION: &'static str = "Решта";
    const DETAILS: &'static str = "До 20 наступних документів групи.";
    const LABELS: &'static [(&'static str, &'static str)] = &[
        ("id", "Документ"),
        ("node", "Вузол"),
        ("kind", "Вид зв'язку"),
        ("settlement", "За розрахунками"),
        ("offset", "Зсув"),
    ];
    type Speed = crate::usecase::SlowOnLargeData;
    type Input = LinksExpandInput;
    type Output = RelatedPage;

    fn result_schema() -> Option<Value> {
        crate::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(&self, input: LinksExpandInput, ctx: &ReadCtx<'_>) -> Result<RelatedPage> {
        let kind = input.kind.map(|k| k.get());
        let group = match (kind, input.settlement) {
            (Some(k), None | Some(false)) => Group::Kind(k),
            (None, Some(true)) => Group::Settlement,
            _ => {
                return Err(Error::field(
                    "kind",
                    "Вкажіть рівно одне: вид зв'язку або «За розрахунками»",
                ));
            }
        };
        let offset = usize::try_from(input.offset)
            .map_err(|_| Error::field("offset", "Зсув має бути невід'ємним цілим числом"))?;
        let scope = CallerScope::of(ctx);
        let page = GroupPage {
            forest: *input.id,
            node: *input.node,
            group,
            offset,
        };
        let (nodes, more) = expand(ctx, &scope, &page, Budget::default())?;
        let mut children = Vec::with_capacity(nodes.len());
        for n in nodes {
            children.push(node_of(ctx, &scope, n)?);
        }
        Ok(RelatedPage { children, more })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codes::CodeEnum;
    use crate::usecase::Validate;

    /// The published `one_of` of `kind` lists every [`LinkKind`] code in enum order and nothing
    /// else, so a new kind needs no change to the input.
    #[test]
    fn the_kinds_of_the_input_are_those_of_link_kind() {
        let schema = LinksExpandInput::schema();
        assert_eq!(
            schema["kind"],
            serde_json::json!(["trim", {"one_of": LinkKind::CODES}])
        );
    }
}
