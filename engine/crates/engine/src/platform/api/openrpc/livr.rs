//! LIVR → JSON Schema draft-07 for the `ledgerd` API: the converter of `rpc-kit` with the API's
//! input language ([`crate::usecase::rules::INPUTS`]), with the model rules as their components
//! (`amount` → `Amount`) and `uuid` as `Id`.
//!
//! A schema describes the **canonical** form a client must send: decimals as strings with a dot,
//! `true`/`false`, dates `YYYY-MM-DD`. The server accepts more (numbers instead of strings, a
//! comma, `"1"`/`"0"`), and that leniency stays in `x-livr`, which holds the field rules verbatim,
//! rather than in `type`. Whatever a schema cannot express (`trim`, `equal_to_field`, bounds of a
//! decimal string) is a passthrough: the rule is kept in `x-livr` and the schema says nothing.

use serde_json::{Map, Value};

use crate::usecase::rules::INPUTS;

pub use rpc_kit::{Converted, Mapping, component, finalize};

/// The mapping of a rule; `None` for a rule the server does not know (a finding of the
/// generator).
pub fn mapping(rule: &str) -> Option<Mapping> {
    INPUTS.mapping(rule)
}

/// The JSON Schema of an object of fields (a LIVR schema `{field: rules}`).
pub fn object_schema(fields: &Map<String, Value>, out: &mut Converted) -> Map<String, Value> {
    INPUTS.object_schema(fields, out)
}

/// The JSON Schema of a field from its LIVR rules.
pub fn field_schema(rules: &Value) -> Converted {
    INPUTS.field_schema(rules)
}

/// The JSON Schema of the whole `params` object of a method with conditional rules
/// (`x-paramsSchema`).
pub fn params_schema(fields: &Map<String, Value>) -> Value {
    INPUTS.params_schema(fields)
}

/// [`params_schema`] of an input with object fields described by their types.
pub fn params_schema_in(fields: &Map<String, Value>, objects: &[rpc_kit::ObjectParam]) -> Value {
    INPUTS.params_schema_in(fields, objects)
}

/// [`field_schema`] of the field `name` of an input with object fields described by their types:
/// the field with the rule `object` is a reference to the component of its type.
pub fn field_schema_in(name: &str, rules: &Value, objects: &[rpc_kit::ObjectParam]) -> Converted {
    INPUTS.field_schema_in(name, rules, objects)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::usecase::livr_rule_names;
    use serde_json::json;

    /// Every rule a server schema may use has a mapping: a JSON Schema, a passthrough to `x-livr`
    /// or a conditional (`x-paramsSchema`).
    #[test]
    fn every_rule_of_the_registry_is_mapped() {
        let missing: Vec<&str> = livr_rule_names()
            .into_iter()
            .filter(|n| mapping(n).is_none())
            .collect();
        assert!(missing.is_empty(), "rules without a mapping: {missing:?}");
        // And the converter handles each of them (an unknown one would be reported).
        for name in livr_rule_names() {
            let c = field_schema(&json!(name));
            assert!(c.unknown.is_empty(), "{name}");
        }
    }

    #[test]
    fn fields_map_to_canonical_schemas() {
        let c = field_schema(&json!(["required", "uuid"]));
        assert!(c.required);
        assert_eq!(Value::Object(c.schema), component("Id"));
        let c = field_schema(&json!([{"default": false}, "boolean"]));
        assert_eq!(
            Value::Object(c.schema),
            json!({"default": false, "type": "boolean"})
        );
        // A `$ref` with siblings goes into `allOf` (draft-07 ignores the siblings of `$ref`).
        let c = field_schema(&json!(["trim", {"default": "2026-01-01"}, "date"]));
        assert_eq!(
            Value::Object(c.schema),
            json!({"allOf": [{"$ref": "#/components/schemas/Date"}], "default": "2026-01-01"})
        );
        let c = field_schema(&json!({"one_of": ["CUSTOMER", "SUPPLIER"]}));
        assert_eq!(c.schema["enum"], json!(["CUSTOMER", "SUPPLIER"]));
        let c = field_schema(&json!({"one_of": [[3, 6, 9, 12]]}));
        assert_eq!(c.schema["enum"], json!([3, 6, 9, 12]));
        // Bounds of a decimal string stay in `x-livr`; bounds of an integer are
        // `minimum`/`maximum`.
        let c = field_schema(&json!(["amount", {"min_number": 0}]));
        assert_eq!(Value::Object(c.schema), component("Amount"));
        let c = field_schema(&json!(["integer", {"number_between": [1, 12]}]));
        assert_eq!(c.schema["minimum"], json!(1));
        assert_eq!(c.schema["maximum"], json!(12));
        let c = field_schema(&json!(["required", {"list_of_objects": {
            "qty": ["required", "qty"], "kind": {"one_of": ["GOODS"]}
        }}]));
        assert_eq!(c.schema["type"], "array");
        assert_eq!(c.schema["items"]["required"], json!(["qty"]));
        assert_eq!(c.schema["items"]["additionalProperties"], json!(false));
        let c = field_schema(&json!({"list_of": ["required", "uuid"]}));
        assert_eq!(c.schema["items"], component("Id"));
        let c = field_schema(&json!({"or": ["uuid", {"one_of": ["ALL"]}]}));
        assert_eq!(c.schema["anyOf"][1]["enum"], json!(["ALL"]));
        let c = field_schema(&json!(["madeUpRule"]));
        assert_eq!(c.unknown, vec!["madeUpRule".to_string()]);
    }

    #[test]
    fn conditional_rules_give_a_params_schema() {
        let fields = json!({
            "type": ["required", {"one_of": ["PERSON", "COMPANY"]}],
            "edrpou": [{"required_if": {"type": "COMPANY"}}, "digits"],
        });
        let c = field_schema(&fields["edrpou"]);
        assert!(c.conditional && !c.required);
        let p = params_schema(fields.as_object().unwrap());
        assert_eq!(
            p["allOf"][0],
            json!({"if": {"properties": {"type": {"enum": ["COMPANY"]}}, "required": ["type"]},
                   "then": {"required": ["edrpou"]}})
        );
    }
}
