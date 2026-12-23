//! LIVR → JSON Schema draft-07.
//!
//! A schema describes the **canonical** form a client must send: decimals as strings with a dot,
//! `true`/`false`, dates `YYYY-MM-DD`. The server accepts more (numbers instead of strings, a
//! comma, `"1"`/`"0"`), and that leniency stays in `x-livr` (the rules of the field verbatim)
//! rather than in `type`. Whatever a schema cannot express (`trim`, `equal_to_field`, bounds of a
//! decimal string) is a passthrough: the rule is kept in `x-livr` and the schema says nothing.
//!
//! [`STANDARD`] lists every standard rule (LIVR 2.0 and 2.5) with how it maps; a service rule maps
//! according to its declaration ([`crate::CustomRule::schema`]). A rule in neither is reported by
//! [`Converted::unknown`] and fails the tests of the service.

use serde_json::{Map, Value, json};

use crate::object::ObjectParam;
use crate::rules::{Inputs, RuleSchema};

/// The draft-07 schema of the result type `T`, as the type serializes (`schemars` `for_serialize`,
/// respecting the serde attributes), with its shared types referenced as
/// `#/components/schemas/<Name>` and their definitions under `components.schemas`. Always `Some`
/// (the `Option` matches the shape of a method's result schema, where `None` means not typed).
/// There is no silent `None` for a schema that does not serialize: that is a defect in the
/// description of the method and stops the build of the service when it registers the method. The
/// schema is serialized by serde, not through `Schema::to_value`: the serialization of `schemars`
/// writes its keywords in their published order (`$schema`, `title`, `description` first), while
/// `to_value` keeps the order they were inserted in.
#[expect(
    clippy::expect_used,
    reason = "a schema of schemars is a JSON value: its serialization into a JSON value does not fail, and if it ever did, the description of the method is broken and the service must not start with it"
)]
pub fn result_schema_of<T: schemars::JsonSchema>() -> Option<Value> {
    let mut settings = schemars::generate::SchemaSettings::draft07().for_serialize();
    settings.definitions_path = "/components/schemas".into();
    settings.meta_schema = None;
    let schema = settings.into_generator().into_root_schema_for::<T>();
    Some(serde_json::to_value(&schema).expect("a schema of schemars serializes into JSON"))
}

/// How a LIVR rule becomes JSON Schema.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mapping {
    /// The rule has a JSON Schema equivalent (fully or as the canonical form).
    Schema,
    /// The rule cannot be expressed: it stays in `x-livr` only.
    Passthrough,
    /// The rule makes the params conditional: a method using it gets `x-paramsSchema`.
    Conditional,
}

/// Every standard rule and how it maps: LIVR 2.0 and the LIVR 2.5 rules built into `livr` 0.2.
const STANDARD: &[(&str, Mapping)] = &[
    ("required", Mapping::Schema),
    ("not_empty", Mapping::Schema),
    ("not_empty_list", Mapping::Schema),
    ("any_object", Mapping::Schema),
    ("string", Mapping::Schema),
    ("eq", Mapping::Schema),
    ("one_of", Mapping::Schema),
    ("max_length", Mapping::Schema),
    ("min_length", Mapping::Schema),
    ("length_between", Mapping::Schema),
    ("length_equal", Mapping::Schema),
    ("like", Mapping::Schema),
    ("integer", Mapping::Schema),
    ("positive_integer", Mapping::Schema),
    ("decimal", Mapping::Schema),
    ("positive_decimal", Mapping::Schema),
    ("max_number", Mapping::Schema),
    ("min_number", Mapping::Schema),
    ("number_between", Mapping::Schema),
    ("email", Mapping::Schema),
    ("url", Mapping::Schema),
    ("iso_date", Mapping::Schema),
    ("equal_to_field", Mapping::Passthrough),
    ("nested_object", Mapping::Schema),
    ("variable_object", Mapping::Passthrough),
    ("list_of", Mapping::Schema),
    ("list_of_objects", Mapping::Schema),
    ("list_of_different_objects", Mapping::Passthrough),
    ("or", Mapping::Schema),
    ("trim", Mapping::Passthrough),
    ("to_lc", Mapping::Passthrough),
    ("to_uc", Mapping::Passthrough),
    ("remove", Mapping::Passthrough),
    ("leave_only", Mapping::Passthrough),
    ("default", Mapping::Schema),
    // LIVR 2.5
    ("boolean", Mapping::Schema),
    ("uuid", Mapping::Schema),
    ("required_if", Mapping::Conditional),
    ("when", Mapping::Conditional),
    ("not_one_of", Mapping::Schema),
    ("digits", Mapping::Schema),
    ("max_decimals", Mapping::Passthrough),
    ("iso_datetime", Mapping::Schema),
    ("iban", Mapping::Schema),
    ("list_length", Mapping::Schema),
    ("unique", Mapping::Schema),
];

impl RuleSchema {
    /// How a rule with this schema maps.
    fn mapping(self) -> Mapping {
        match self {
            RuleSchema::Component(..) | RuleSchema::Object => Mapping::Schema,
            RuleSchema::Passthrough => Mapping::Passthrough,
        }
    }

    fn apply(self, m: &mut Map<String, Value>) {
        match self {
            RuleSchema::Component(name, _) => set_ref(m, name),
            RuleSchema::Passthrough | RuleSchema::Object => {}
        }
    }
}

impl Inputs {
    /// The mapping of a rule; `None` for a rule the service does not know.
    pub fn mapping(&self, rule: &str) -> Option<Mapping> {
        match self.rule(rule) {
            Some(r) => Some(r.schema.mapping()),
            None => STANDARD.iter().find(|(n, _)| *n == rule).map(|(_, m)| *m),
        }
    }

    /// The schema of a rule that the service declares: its own rule, or a standard one that it
    /// describes with its own schema ([`Inputs::standard_schemas`]).
    fn own_schema(&self, rule: &str) -> Option<RuleSchema> {
        match self.rule(rule) {
            Some(r) => Some(r.schema),
            None => self
                .standard_schemas
                .iter()
                .find(|(n, _)| *n == rule)
                .map(|(_, s)| *s),
        }
    }

    /// The JSON Schema of an object of fields (a LIVR schema `{field: rules}`): `properties`,
    /// `required`, `additionalProperties: false`. LIVR drops unknown fields, so the schema forbids
    /// them to expose a misspelled name before the call.
    pub fn object_schema(
        &self,
        fields: &Map<String, Value>,
        out: &mut Converted,
    ) -> Map<String, Value> {
        object_schema(self, fields, out, &At::root(&[]))
    }

    /// The JSON Schema of a field from its LIVR rules.
    pub fn field_schema(&self, rules: &Value) -> Converted {
        field_schema(self, rules, &At::root(&[]))
    }

    /// The JSON Schema of the field `name` of an input whose object fields are `objects`. A field
    /// with the rule `object` is a reference to the component of its declared type
    /// ([`Converted::components`]); without a declared type it is [`Converted::undeclared`].
    pub fn field_schema_in(&self, name: &str, rules: &Value, objects: &[ObjectParam]) -> Converted {
        field_schema(self, rules, &At::root(objects).child(name).at())
    }

    /// The JSON Schema of the whole `params` object of a method with conditional rules
    /// (`x-paramsSchema`): the object of the fields plus an `if/then` for every `required_if`
    /// (`{"required_if": {"type": "company"}}` → if `type` is `company`, the field is required).
    /// `when` stays in the `x-livr` of its field.
    pub fn params_schema(&self, fields: &Map<String, Value>) -> Value {
        params_schema(self, fields, &[])
    }

    /// [`Inputs::params_schema`] for an input whose object fields are `objects`.
    pub fn params_schema_in(&self, fields: &Map<String, Value>, objects: &[ObjectParam]) -> Value {
        params_schema(self, fields, objects)
    }
}

/// `$ref` to a shared schema of `components.schemas`.
pub fn component(name: &str) -> Value {
    json!({ "$ref": format!("#/components/schemas/{name}") })
}

/// The JSON Schema of one field and what the conversion found.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Converted {
    pub schema: Map<String, Value>,
    /// The field has `required`.
    pub required: bool,
    /// Rules the service does not know (a defect of the mapping, see [`STANDARD`]).
    pub unknown: Vec<String>,
    /// The field uses a conditional rule (`required_if`, `when`).
    pub conditional: bool,
    /// The components the declared types of the object fields need (`name → schema`).
    pub components: Map<String, Value>,
    /// The paths of the object fields described by their declared types.
    pub described: Vec<String>,
    /// The paths of the fields with the rule `object` and no declared type (a defect).
    pub undeclared: Vec<String>,
}

/// Where a conversion is: the path of the field (names by `.`, no indexes) and the declared object
/// fields of the input.
#[derive(Clone, Copy)]
struct At<'a> {
    path: &'a str,
    objects: &'a [ObjectParam],
}

/// An owned path for a child ([`At::child`]).
struct AtBuf<'a> {
    path: String,
    objects: &'a [ObjectParam],
}

impl<'a> At<'a> {
    fn root(objects: &'a [ObjectParam]) -> At<'a> {
        At { path: "", objects }
    }

    fn child(&self, name: &str) -> AtBuf<'a> {
        let path = if self.path.is_empty() {
            name.to_string()
        } else {
            format!("{}.{name}", self.path)
        };
        AtBuf {
            path,
            objects: self.objects,
        }
    }
}

impl<'a> AtBuf<'a> {
    fn at(&self) -> At<'_> {
        At {
            path: &self.path,
            objects: self.objects,
        }
    }
}

impl Converted {
    fn take(&mut self, c: Converted) {
        self.unknown.extend(c.unknown);
        self.conditional |= c.conditional;
        self.components.extend(c.components);
        self.described.extend(c.described);
        self.undeclared.extend(c.undeclared);
    }
}

/// The schema of the object field at `at`: the reference to its declared type, or a bare object
/// and the path as undeclared.
fn declared_object(m: &mut Map<String, Value>, out: &mut Converted, at: &At<'_>) {
    match at.objects.iter().find(|o| o.path() == at.path) {
        Some(object) => {
            let (schema, components) = object.described();
            if let Value::Object(s) = schema {
                m.extend(s);
            }
            out.components.extend(components);
            out.described.push(at.path.to_string());
        }
        None => {
            set_type(m, "object");
            out.undeclared.push(at.path.to_string());
        }
    }
}

/// The `(name, args)` of one rule: `"trim"` → `("trim", [])`, `{"max_length": 5}` →
/// `("max_length", [5])`, `{"one_of": [["a", "b"]]}` → `("one_of", [["a", "b"]])`.
pub(crate) fn rule_parts(rule: &Value) -> Vec<(String, Vec<Value>)> {
    match rule {
        Value::String(name) => vec![(name.clone(), Vec::new())],
        Value::Object(m) => m
            .iter()
            .map(|(name, args)| (name.clone(), as_list(args)))
            .collect(),
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::Array(_) => Vec::new(),
    }
}

/// A list as it is, any other value as a list of it alone.
fn as_list(v: &Value) -> Vec<Value> {
    match v {
        Value::Array(a) => a.clone(),
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) | Value::Object(_) => {
            vec![v.clone()]
        }
    }
}

/// The rules of a field as a list (`"string"`, `["required", "string"]`, `{"one_of": …}`).
pub(crate) fn rule_list(rules: &Value) -> Vec<Value> {
    as_list(rules)
}

/// The values of a list argument: `{"one_of": [["a","b"]]}` and `{"one_of": ["a","b"]}` both
/// give `["a","b"]` (LIVR accepts both forms).
fn list_arg(args: &[Value]) -> Vec<Value> {
    match args {
        [Value::Array(values)] => values.clone(),
        values => values.to_vec(),
    }
}

fn number_arg(args: &[Value], i: usize) -> Option<Value> {
    args.get(i).filter(|v| v.is_number()).cloned()
}

fn set_type(m: &mut Map<String, Value>, ty: &str) {
    m.insert("type".into(), json!(ty));
}

/// Puts a `$ref` into a schema; [`finalize`] moves it into `allOf` if the schema has other keywords
/// (draft-07 ignores the siblings of `$ref`).
fn set_ref(m: &mut Map<String, Value>, name: &str) {
    m.insert("$ref".into(), json!(format!("#/components/schemas/{name}")));
}

/// Draft-07 ignores the keywords next to `$ref`, so a schema with both gets the reference moved
/// into `allOf`.
pub fn finalize(mut m: Map<String, Value>) -> Map<String, Value> {
    if m.len() > 1
        && let Some(r) = m.remove("$ref")
    {
        let mut all = vec![json!({ "$ref": r })];
        if let Some(Value::Array(more)) = m.remove("allOf") {
            all.extend(more);
        }
        m.insert("allOf".into(), Value::Array(all));
    }
    m
}

/// [`Inputs::object_schema`].
fn object_schema(
    inputs: &Inputs,
    fields: &Map<String, Value>,
    out: &mut Converted,
    at: &At<'_>,
) -> Map<String, Value> {
    let mut properties = Map::new();
    let mut required = Vec::new();
    for (name, rules) in fields {
        let mut c = field_schema(inputs, rules, &at.child(name).at());
        let schema = std::mem::take(&mut c.schema);
        let is_required = c.required;
        out.take(c);
        if is_required {
            required.push(json!(name));
        }
        properties.insert(name.clone(), Value::Object(schema));
    }
    let mut m = Map::new();
    m.insert("type".into(), json!("object"));
    m.insert("properties".into(), Value::Object(properties));
    if !required.is_empty() {
        m.insert("required".into(), Value::Array(required));
    }
    m.insert("additionalProperties".into(), json!(false));
    m
}

/// [`Inputs::field_schema`].
fn field_schema(inputs: &Inputs, rules: &Value, at: &At<'_>) -> Converted {
    let mut out = Converted::default();
    let mut m = Map::new();
    let mut any_of: Vec<Value> = Vec::new();
    for rule in rule_list(rules) {
        for (name, args) in rule_parts(&rule) {
            apply(inputs, &name, &args, &mut m, &mut any_of, &mut out, at);
        }
    }
    if !any_of.is_empty() {
        m.insert("anyOf".into(), Value::Array(any_of));
    }
    out.schema = finalize(m);
    out
}

fn apply(
    inputs: &Inputs,
    name: &str,
    args: &[Value],
    m: &mut Map<String, Value>,
    any_of: &mut Vec<Value>,
    out: &mut Converted,
    at: &At<'_>,
) {
    if let Some(schema) = inputs.own_schema(name) {
        match schema {
            RuleSchema::Object => declared_object(m, out, at),
            RuleSchema::Component(..) | RuleSchema::Passthrough => schema.apply(m),
        }
        return;
    }
    match name {
        "required" => out.required = true,
        "not_empty" => {
            m.insert("not".into(), json!({"const": ""}));
        }
        "not_empty_list" => {
            set_type(m, "array");
            m.insert("minItems".into(), json!(1));
        }
        "any_object" => set_type(m, "object"),
        "string" => set_type(m, "string"),
        "eq" => {
            if let Some(v) = args.first() {
                m.insert("const".into(), v.clone());
            }
        }
        "one_of" => {
            m.insert("enum".into(), Value::Array(list_arg(args)));
        }
        "not_one_of" => {
            m.insert("not".into(), json!({"enum": list_arg(args)}));
        }
        "max_length" => {
            if let Some(n) = number_arg(args, 0) {
                m.insert("maxLength".into(), n);
            }
        }
        "min_length" => {
            if let Some(n) = number_arg(args, 0) {
                m.insert("minLength".into(), n);
            }
        }
        "length_between" => {
            if let (Some(a), Some(b)) = (number_arg(args, 0), number_arg(args, 1)) {
                m.insert("minLength".into(), a);
                m.insert("maxLength".into(), b);
            }
        }
        "length_equal" => {
            if let Some(n) = number_arg(args, 0) {
                m.insert("minLength".into(), n.clone());
                m.insert("maxLength".into(), n);
            }
        }
        "like" => {
            if let Some(Value::String(p)) = args.first() {
                // Flags (`[re, "i"]`) have no draft-07 equivalent: x-livr keeps them.
                if args.len() < 2 {
                    m.insert("pattern".into(), json!(p));
                }
            }
        }
        "integer" => set_type(m, "integer"),
        "positive_integer" => {
            set_type(m, "integer");
            m.insert("minimum".into(), json!(1));
        }
        "decimal" => set_type(m, "number"),
        "positive_decimal" => {
            set_type(m, "number");
            m.insert("exclusiveMinimum".into(), json!(0));
        }
        // JSON Schema cannot express bounds of a decimal string (a component of the service):
        // x-livr only
        "min_number" | "max_number" | "number_between" if is_numeric(m) => {
            let (min, max) = match name {
                "min_number" => (number_arg(args, 0), None),
                "max_number" => (None, number_arg(args, 0)),
                _ => (number_arg(args, 0), number_arg(args, 1)),
            };
            if let Some(v) = min {
                m.insert("minimum".into(), v);
            }
            if let Some(v) = max {
                m.insert("maximum".into(), v);
            }
        }
        "min_number" | "max_number" | "number_between" => {}
        "email" => {
            set_type(m, "string");
            m.insert("format".into(), json!("email"));
        }
        "url" => {
            set_type(m, "string");
            m.insert("format".into(), json!("uri"));
            m.insert("pattern".into(), json!("^https?://"));
        }
        "iso_date" => {
            set_type(m, "string");
            m.insert("format".into(), json!("date"));
        }
        "iso_datetime" => {
            set_type(m, "string");
            m.insert("format".into(), json!("date-time"));
        }
        "nested_object" => {
            if let Some(Value::Object(fields)) = args.first() {
                for (k, v) in object_schema(inputs, fields, out, at) {
                    m.insert(k, v);
                }
            } else {
                set_type(m, "object");
            }
        }
        "list_of" => {
            set_type(m, "array");
            let rules = match args {
                [one] => one.clone(),
                many => Value::Array(many.to_vec()),
            };
            let mut c = field_schema(inputs, &rules, at);
            let items = std::mem::take(&mut c.schema);
            out.take(c);
            m.insert("items".into(), Value::Object(items));
        }
        "list_of_objects" => {
            set_type(m, "array");
            let mut item = Map::new();
            if let Some(Value::Object(fields)) = args.first() {
                item = object_schema(inputs, fields, out, at);
            } else {
                set_type(&mut item, "object");
            }
            m.insert("items".into(), Value::Object(item));
        }
        "list_of_different_objects" => {
            set_type(m, "array");
            m.insert("items".into(), json!({"type": "object"}));
        }
        "variable_object" => set_type(m, "object"),
        "or" => {
            for branch in args {
                let mut c = field_schema(inputs, branch, at);
                let schema = std::mem::take(&mut c.schema);
                out.take(c);
                any_of.push(Value::Object(schema));
            }
        }
        "default" => {
            if let Some(v) = args.first() {
                m.insert("default".into(), v.clone());
            }
        }
        "boolean" => set_type(m, "boolean"),
        // A service with its own identifier type declares it ([`Inputs::standard_schemas`]).
        "uuid" => {
            set_type(m, "string");
            m.insert("format".into(), json!("uuid"));
        }
        "digits" => {
            set_type(m, "string");
            m.insert("pattern".into(), json!("^\\d+$"));
        }
        "iban" => {
            set_type(m, "string");
            m.insert("pattern".into(), json!("^[A-Z]{2}\\d{2}[A-Z0-9]{11,30}$"));
            m.insert(crate::extensions::Kit::Semantic.key().into(), json!("IBAN"));
        }
        "list_length" => {
            set_type(m, "array");
            let (min, max) = match args {
                [Value::Number(n)] => (Some(json!(n)), Some(json!(n))),
                [Value::Object(o)] => (o.get("min").cloned(), o.get("max").cloned()),
                [a, b] => (Some(a.clone()), Some(b.clone())),
                [Value::Array(ab)] if ab.len() == 2 => (Some(ab[0].clone()), Some(ab[1].clone())),
                _ => (None, None),
            };
            if let Some(v) = min.filter(Value::is_number) {
                m.insert("minItems".into(), v);
            }
            if let Some(v) = max.filter(Value::is_number) {
                m.insert("maxItems".into(), v);
            }
        }
        "unique" => {
            // A list of scalars; uniqueness by object keys stays in x-livr.
            if args.is_empty() || args.iter().all(|a| !a.is_array() && !a.is_string()) {
                m.insert("uniqueItems".into(), json!(true));
            }
        }
        "required_if" | "when" => out.conditional = true,
        other => match inputs.mapping(other) {
            Some(Mapping::Passthrough) => {}
            Some(_) => {}
            None => out.unknown.push(other.to_string()),
        },
    }
}

fn is_numeric(m: &Map<String, Value>) -> bool {
    matches!(
        m.get("type").and_then(Value::as_str),
        Some("integer" | "number")
    )
}

/// [`Inputs::params_schema`].
fn params_schema(inputs: &Inputs, fields: &Map<String, Value>, objects: &[ObjectParam]) -> Value {
    let mut conv = Converted::default();
    let mut m = object_schema(inputs, fields, &mut conv, &At::root(objects));
    let mut all_of = Vec::new();
    for (name, rules) in fields {
        for rule in rule_list(rules) {
            for (rule_name, args) in rule_parts(&rule) {
                if rule_name != "required_if" {
                    continue;
                }
                let Some(Value::Object(conds)) = args.first() else {
                    continue;
                };
                let mut props = Map::new();
                let mut req = Vec::new();
                for (reference, values) in conds {
                    let values = as_list(values);
                    props.insert(reference.clone(), json!({"enum": values}));
                    req.push(json!(reference));
                }
                all_of.push(json!({
                    "if": {"properties": props, "required": req},
                    "then": {"required": [name]},
                }));
            }
        }
    }
    if !all_of.is_empty() {
        m.insert("allOf".into(), Value::Array(all_of));
    }
    Value::Object(m)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]

    use super::*;
    use crate::testing::INPUTS;

    /// Every rule that a schema of the service may use has a mapping: a JSON Schema, a passthrough
    /// to `x-livr` or a conditional (`x-paramsSchema`).
    #[test]
    fn every_rule_is_mapped() {
        let names = INPUTS.rule_names();
        let missing: Vec<&str> = names
            .iter()
            .copied()
            .filter(|n| INPUTS.mapping(n).is_none())
            .collect();
        assert!(missing.is_empty(), "rules without a mapping: {missing:?}");
        let extra: Vec<&str> = STANDARD
            .iter()
            .map(|(n, _)| *n)
            .filter(|n| !names.contains(n))
            .collect();
        assert!(extra.is_empty(), "mapped but unknown rules: {extra:?}");
        // And the converter handles each of them (an unknown one would be reported).
        for name in &names {
            let c = INPUTS.field_schema(&json!(name));
            assert!(c.unknown.is_empty(), "{name}");
        }
        assert_eq!(INPUTS.mapping("madeUpRule"), None);
    }

    #[test]
    fn fields_map_to_canonical_schemas() {
        let field = |rules: Value| Value::Object(INPUTS.field_schema(&rules).schema);
        let c = INPUTS.field_schema(&json!(["required", "uuid"]));
        assert!(c.required);
        // The kit's uuid; the test service has no component for it.
        assert_eq!(
            Value::Object(c.schema),
            json!({"type": "string", "format": "uuid"})
        );
        assert_eq!(
            field(json!([{"default": false}, "boolean"])),
            json!({"default": false, "type": "boolean"})
        );
        assert_eq!(
            field(json!({"one_of": ["CUSTOMER", "SUPPLIER"]}))["enum"],
            json!(["CUSTOMER", "SUPPLIER"])
        );
        assert_eq!(
            field(json!({"one_of": [[3, 6, 9, 12]]}))["enum"],
            json!([3, 6, 9, 12])
        );
        assert_eq!(
            field(json!({"not_one_of": ["X"]})),
            json!({"not": {"enum": ["X"]}})
        );
        // Bounds of a number type are minimum/maximum.
        let c = field(json!(["integer", {"number_between": [1, 12]}]));
        assert_eq!(c["minimum"], json!(1));
        assert_eq!(c["maximum"], json!(12));
        assert_eq!(
            field(json!(["positive_decimal"])),
            json!({"type": "number", "exclusiveMinimum": 0})
        );
        assert_eq!(
            field(json!([{"length_between": [2, 5]}])),
            json!({"minLength": 2, "maxLength": 5})
        );
        assert_eq!(field(json!({"like": "^a"})), json!({"pattern": "^a"}));
        // Flags of a pattern have no draft-07 equivalent.
        assert_eq!(field(json!({"like": ["^a", "i"]})), json!({}));
        let c = field(json!(["required", {"list_of_objects": {
            "qty": ["required", "integer"], "kind": {"one_of": ["GOODS"]}
        }}]));
        assert_eq!(c["type"], "array");
        assert_eq!(c["items"]["required"], json!(["qty"]));
        assert_eq!(c["items"]["additionalProperties"], json!(false));
        assert_eq!(
            field(json!({"list_of": ["required", "integer"]}))["items"],
            json!({"type": "integer"})
        );
        assert_eq!(
            field(json!({"or": ["integer", {"one_of": ["ALL"]}]}))["anyOf"][1]["enum"],
            json!(["ALL"])
        );
        assert_eq!(
            field(json!({"list_length": [1, 3]})),
            json!({"type": "array", "minItems": 1, "maxItems": 3})
        );
        assert_eq!(field(json!("unique")), json!({"uniqueItems": true}));
        assert_eq!(field(json!("iban"))["x-semantic"], json!("IBAN"));
        assert_eq!(
            field(json!("url")),
            json!({"type": "string", "format": "uri", "pattern": "^https?://"})
        );
        // Passthrough rules add nothing to the schema.
        assert_eq!(
            field(json!(["trim", "to_lc", {"max_decimals": 2}])),
            json!({})
        );
        let c = INPUTS.field_schema(&json!(["madeUpRule"]));
        assert_eq!(c.unknown, vec!["madeUpRule".to_string()]);
    }

    /// A service rule maps according to its declaration; for a standard rule that the service
    /// describes with its own component, that component replaces the kit's schema.
    #[test]
    fn rules_of_a_service_map_by_their_declaration() {
        let field = |rules: Value| Value::Object(INPUTS.field_schema(&rules).schema);
        assert_eq!(field(json!("even")), component("Even"));
        assert_eq!(INPUTS.mapping("even"), Some(Mapping::Schema));
        // A passthrough rule of the service.
        assert_eq!(field(json!("code")), json!({}));
        assert_eq!(INPUTS.mapping("code"), Some(Mapping::Passthrough));
        // A $ref with siblings goes into allOf (draft-07 ignores the siblings of $ref).
        assert_eq!(
            field(json!(["trim", {"default": "2"}, "even"])),
            json!({"allOf": [{"$ref": "#/components/schemas/Even"}], "default": "2"})
        );
        // Bounds on a component value (a decimal string) stay in x-livr.
        assert_eq!(field(json!(["even", {"min_number": 0}])), component("Even"));
        let with_id = Inputs::new(&[]).standard_schemas(&[(
            "uuid",
            RuleSchema::Component(
                "Id",
                || serde_json::json!({"type": "string", "format": "uuid"}),
            ),
        )]);
        let list = with_id.field_schema(&json!({"list_of": ["required", "uuid"]}));
        assert_eq!(list.schema["items"], component("Id"));
    }

    #[test]
    fn conditional_rules_give_a_params_schema() {
        let fields = json!({
            "type": ["required", {"one_of": ["PERSON", "COMPANY"]}],
            "edrpou": [{"required_if": {"type": "COMPANY"}}, "digits"],
        });
        let c = INPUTS.field_schema(&fields["edrpou"]);
        assert!(c.conditional && !c.required);
        let p = INPUTS.params_schema(fields.as_object().unwrap());
        assert_eq!(
            p["allOf"][0],
            json!({"if": {"properties": {"type": {"enum": ["COMPANY"]}}, "required": ["type"]},
                   "then": {"required": ["edrpou"]}})
        );
        let mut out = Converted::default();
        let o = INPUTS.object_schema(fields.as_object().unwrap(), &mut out);
        assert!(out.conditional);
        assert_eq!(o["required"], json!(["type"]));
    }
}
