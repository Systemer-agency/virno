//! Fields whose values are the codes of one list: the input declares `{"one_of": Enum}`, and the
//! codes come from the enum, so they are never written a second time.
//!
//! The LIVR of `livr::schema!` takes the values of `one_of` only as literals, so the service checks
//! such a field with its own rule, one per list ([`CodeRule::rule`], `code_of_<list>`), which works
//! like `one_of` over the codes and outputs the typed value. What the service publishes
//! (`rpc.discover`, the error messages, the client's schema) is standard LIVR again: [`with_codes`]
//! puts `{"one_of": [<codes>]}` in place of each such rule, so a client and an agent see the codes
//! as if they were literals.

use serde_json::{Map, Value, json};

/// An input rule that stands in for `one_of` over the codes of a list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CodeRule {
    /// The name of the rule in the schema that the macro compiled (`code_of_doc_status`).
    pub rule: &'static str,
    /// The codes of the list, in list order.
    pub codes: &'static [&'static str],
}

impl CodeRule {
    /// The prefix of every such rule; no other rule name starts with it.
    pub const PREFIX: &'static str = "code_of_";

    pub const fn new(rule: &'static str, codes: &'static [&'static str]) -> Self {
        CodeRule { rule, codes }
    }

    /// `{"one_of": [<codes>]}`: the rule written in standard LIVR.
    pub fn one_of(&self) -> Value {
        json!({ "one_of": self.codes })
    }
}

/// `schema` with every rule of `codes` rewritten as `{"one_of": [<codes>]}`, at any depth: in the
/// rules of a field, of `list_of` items, of the fields of `nested_object` and `list_of_objects`,
/// and in the rule sets of `or`.
pub fn with_codes(schema: Value, codes: &[CodeRule]) -> Value {
    if codes.is_empty() {
        return schema;
    }
    rewrite(schema, codes)
}

fn rewrite(v: Value, codes: &[CodeRule]) -> Value {
    match v {
        Value::String(name) => match codes.iter().find(|c| c.rule == name) {
            Some(c) => c.one_of(),
            None => Value::String(name),
        },
        Value::Array(items) => Value::Array(items.into_iter().map(|x| rewrite(x, codes)).collect()),
        Value::Object(map) => Value::Object(
            map.into_iter()
                .map(|(k, x)| (k, rewrite(x, codes)))
                .collect::<Map<String, Value>>(),
        ),
        other @ (Value::Null | Value::Bool(_) | Value::Number(_)) => other,
    }
}

/// The schema of a service's typed input as the service publishes it: [`crate::schema_of`] with its
/// code list rules written as `one_of` ([`with_codes`], [`crate::Objects::CODES`]).
pub fn input_schema_of<T: livr::Schema + crate::Objects>() -> Value {
    with_codes(crate::schema_of::<T>(), T::CODES)
}

#[cfg(test)]
mod tests {
    use super::*;

    const KINDS: CodeRule = CodeRule::new("code_of_kind", &["GOODS", "SERVICE"]);

    #[test]
    fn a_rule_of_codes_is_one_of_at_every_depth() {
        let schema = json!({
            "kind": ["required", "code_of_kind"],
            "other": "code_of_kind",
            "rows": {"list_of_objects": {"kind": ["trim", "code_of_kind"]}},
            "kinds": {"list_of": "code_of_kind"},
            "name": ["required", "string"],
        });
        let out = with_codes(schema, &[KINDS]);
        assert_eq!(
            out,
            json!({
                "kind": ["required", {"one_of": ["GOODS", "SERVICE"]}],
                "other": {"one_of": ["GOODS", "SERVICE"]},
                "rows": {"list_of_objects": {"kind": ["trim", {"one_of": ["GOODS", "SERVICE"]}]}},
                "kinds": {"list_of": {"one_of": ["GOODS", "SERVICE"]}},
                "name": ["required", "string"],
            })
        );
    }

    #[test]
    fn a_value_that_names_no_rule_stays() {
        // A default or a literal argument that happens to equal no rule of codes.
        let schema = json!({"goal": [{"default": "CLOSE"}, "code_of_kind"]});
        assert_eq!(
            with_codes(schema, &[KINDS]),
            json!({"goal": [{"default": "CLOSE"}, {"one_of": ["GOODS", "SERVICE"]}]})
        );
    }
}
