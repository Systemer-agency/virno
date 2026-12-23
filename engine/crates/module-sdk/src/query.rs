//! Reading the books: the input and the answer of `ledger.query.run`, a public contract of the
//! core. A module, the report builder and an external system send the same input to the same
//! executor and read the same rows. A value of an analytic type is addressed by the code of its
//! type ([`Target::Analytic`]); the cost object of a side is the column `co`. The internal key of a
//! dimension set is not part of the contract, so a module cannot take one apart.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{Id, NaiveDate, code::ObjectCode};

/// What is read: the sides of the entries (one row a side) or the entries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Relation {
    Sides,
    Entries,
}

/// Which side of an entry a value is of.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Side {
    /// The row's own side (of [`Relation::Sides`]).
    Own,
    /// The corresponding side.
    Corr,
    Dr,
    Cr,
    /// The side the analytics of the entry came from.
    Origin,
}

/// A column of the read model (`account`, `co`, `amount`, …), or the value of an analytic type by
/// its code.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum Target {
    Col(String),
    /// The code of an analytic type: of the core (`cost_item`) or of a module
    /// (`projects.project`).
    Analytic(String),
}

impl Target {
    /// The value of the module's analytic type.
    pub fn analytic(code: &ObjectCode) -> Self {
        Target::Analytic(code.to_string())
    }
}

/// The comparison operator of a filter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Op {
    Eq,
    Ne,
    In,
    NotIn,
    Null,
    NotNull,
}

/// A condition on the rows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Filter {
    #[serde(flatten)]
    pub target: Target,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub side: Option<Side>,
    pub op: Op,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub values: Vec<String>,
}

/// A grouping key.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Group {
    #[serde(flatten)]
    pub target: Target,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub side: Option<Side>,
}

/// A measure: the sum of a column or the count of the rows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum Measure {
    Sum(String),
    /// Always `true` on the wire (`{"count": true}`).
    Count(bool),
}

impl Measure {
    /// The sum of `column`.
    pub fn sum(column: &str) -> Self {
        Measure::Sum(column.to_string())
    }

    /// The number of rows.
    pub fn count() -> Self {
        Measure::Count(true)
    }
}

/// The input of `ledger.query.run`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct LedgerQuery {
    pub relation: Relation,
    pub org: Id,
    pub from: NaiveDate,
    pub to: NaiveDate,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub filter: Vec<Filter>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub group_by: Vec<Group>,
    pub measures: Vec<Measure>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
}

/// The answer of `ledger.query.run`: the column names (keys, then measures) and the rows. A
/// reference is `{id, name}` (the name only if the user may read its catalog), a sum of money is a
/// decimal amount as text, a count is an integer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct LedgerRows {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<Value>>,
}

impl LedgerRows {
    /// The position of a column, found by name.
    pub fn column(&self, name: &str) -> Option<usize> {
        self.columns.iter().position(|c| c == name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// The input matches the JSON-RPC method field for field (the same executor reads it).
    #[test]
    fn the_input_is_the_one_of_the_public_method() {
        let q = LedgerQuery {
            relation: Relation::Sides,
            org: Id::parse("0193b6d2-0000-7000-8000-000000000001").unwrap(),
            from: NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(),
            to: NaiveDate::from_ymd_opt(2026, 1, 31).unwrap(),
            filter: vec![Filter {
                target: Target::Col("account".into()),
                side: None,
                op: Op::In,
                values: vec!["23".into()],
            }],
            group_by: vec![Group {
                target: Target::Analytic("projects.project".into()),
                side: Some(Side::Own),
            }],
            measures: vec![Measure::sum("dr"), Measure::count()],
            limit: None,
        };
        assert_eq!(
            serde_json::to_value(&q).unwrap(),
            json!({
                "relation": "SIDES",
                "org": "0193b6d2-0000-7000-8000-000000000001",
                "from": "2026-01-01",
                "to": "2026-01-31",
                "filter": [{"col": "account", "op": "IN", "values": ["23"]}],
                "groupBy": [{"analytic": "projects.project", "side": "OWN"}],
                "measures": [{"sum": "dr"}, {"count": true}],
            })
        );
        let back: LedgerQuery = serde_json::from_value(serde_json::to_value(&q).unwrap()).unwrap();
        assert_eq!(back, q);
    }
}
