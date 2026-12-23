//! What a method declares about itself besides its name, input and output: who it is for, how
//! stable it is, since which version it has had its name, which methods come before and after it in
//! a workflow and how it pages a long result. An OpenRPC document publishes these as `x-audience`,
//! `x-stability`, `x-since`, `x-workflow` and `x-paging`.

use serde_json::{Map, Value, json};

/// Who a method is for (`x-audience`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Audience {
    /// The work the service is for, its administration and its discovery: what an agent may call.
    Public,
    /// Plumbing of a client interface (presence, interface settings, drafts of a wizard): the
    /// overviews of the description do not count or list it, a search ranks it last.
    Client,
}

impl Audience {
    /// `UPPER_SNAKE_CASE` code.
    pub fn code(self) -> &'static str {
        match self {
            Audience::Public => "PUBLIC",
            Audience::Client => "CLIENT",
        }
    }
}

/// How settled the contract of a method is (`x-stability`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Stability {
    /// The contract is stable.
    Stable,
    /// Works, but stands in for something not yet built (a simulator of an external system).
    Beta,
    /// May change or go away in the next version.
    Experimental,
}

impl Stability {
    /// `UPPER_SNAKE_CASE` code.
    pub fn code(self) -> &'static str {
        match self {
            Stability::Stable => "STABLE",
            Stability::Beta => "BETA",
            Stability::Experimental => "EXPERIMENTAL",
        }
    }
}

/// A method's place in a workflow (`x-workflow`): what must be done before it, what usually
/// follows, which method undoes it and which one shows its result without writing. The generator of
/// the description checks that every named method exists.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Workflow {
    /// Methods whose result this one needs (`order.submit` needs a saved order: `order.save`).
    pub requires: &'static [&'static str],
    /// What usually follows (`order.save` → `order.submit`).
    pub next: &'static [&'static str],
    /// The method that undoes this one (`order.submit` ↔ `order.withdraw`).
    pub inverse: Option<&'static str>,
    /// The method that shows the result without writing (`order.preview`).
    pub preview: Option<&'static str>,
}

impl Workflow {
    /// No place in a flow.
    pub const NONE: Workflow = Workflow {
        requires: &[],
        next: &[],
        inverse: None,
        preview: None,
    };

    /// Whether nothing is declared.
    pub fn is_empty(&self) -> bool {
        *self == Workflow::NONE
    }

    /// Every method the workflow names.
    pub fn methods(&self) -> impl Iterator<Item = &'static str> {
        self.requires
            .iter()
            .chain(self.next.iter())
            .copied()
            .chain(self.inverse)
            .chain(self.preview)
    }

    /// `x-workflow` without the recipes.
    pub fn to_json(&self) -> Map<String, Value> {
        let mut m = Map::new();
        if !self.requires.is_empty() {
            m.insert("requires".into(), json!(self.requires));
        }
        if !self.next.is_empty() {
            m.insert("next".into(), json!(self.next));
        }
        if let Some(inverse) = self.inverse {
            m.insert("inverse".into(), json!(inverse));
        }
        if let Some(preview) = self.preview {
            m.insert("preview".into(), json!(preview));
        }
        m
    }
}

/// How a method returns a long list in pages (`x-paging`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Paging {
    /// `limit` + `offset`; the result has `total`.
    Offset {
        /// The largest `limit`; `None` if there is no limit.
        limit_max: Option<u32>,
    },
    /// `limit` + a cursor param; the result returns the cursor of the next page (`null` on the last
    /// page).
    Cursor {
        /// The cursor param (`cursor`, `fromId`).
        param: &'static str,
        /// The result field that holds the cursor of the next page (`nextCursor`).
        next: &'static str,
        limit_max: Option<u32>,
    },
}

impl Paging {
    /// The params a call of the page uses.
    pub fn params(&self) -> [&'static str; 2] {
        match self {
            Paging::Offset { .. } => ["limit", "offset"],
            Paging::Cursor { param, .. } => ["limit", param],
        }
    }

    /// The result field that tells how to continue (`total`, `nextCursor`).
    pub fn result_field(&self) -> &'static str {
        match self {
            Paging::Offset { .. } => "total",
            Paging::Cursor { next, .. } => next,
        }
    }

    /// `x-paging`.
    pub fn to_json(&self) -> Value {
        let mut m = Map::new();
        match self {
            Paging::Offset { limit_max } => {
                m.insert("style".into(), json!("OFFSET"));
                m.insert("total".into(), json!("total"));
                if let Some(max) = limit_max {
                    m.insert("limitMax".into(), json!(max));
                }
            }
            Paging::Cursor {
                param,
                next,
                limit_max,
            } => {
                m.insert("style".into(), json!("CURSOR"));
                m.insert("cursor".into(), json!(param));
                m.insert("next".into(), json!(next));
                if let Some(max) = limit_max {
                    m.insert("limitMax".into(), json!(max));
                }
            }
        }
        Value::Object(m)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paging_and_workflow_json() {
        assert_eq!(
            Paging::Cursor {
                param: "cursor",
                next: "nextCursor",
                limit_max: Some(500)
            }
            .to_json(),
            json!({"style": "CURSOR", "cursor": "cursor", "next": "nextCursor", "limitMax": 500})
        );
        assert_eq!(
            Paging::Offset { limit_max: None }.to_json(),
            json!({"style": "OFFSET", "total": "total"})
        );
        let w = Workflow {
            requires: &["order.save"],
            inverse: Some("order.withdraw"),
            ..Workflow::NONE
        };
        assert_eq!(
            Value::Object(w.to_json()),
            json!({"requires": ["order.save"], "inverse": "order.withdraw"})
        );
        assert_eq!(
            w.methods().collect::<Vec<_>>(),
            vec!["order.save", "order.withdraw"]
        );
        assert!(Workflow::NONE.is_empty() && !w.is_empty());
    }
}
