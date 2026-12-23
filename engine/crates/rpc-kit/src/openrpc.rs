//! The minimal OpenRPC document of a registry, for a service without its own generator. Each method
//! has its name, summary, params (one Content Descriptor per top-level field of its LIVR schema,
//! the required ones first), result and errors. The shared schemas that its rules and results
//! reference are in `components.schemas`, and its errors in `components.errors`. A service with its
//! own generator publishes more, and the method object of this document is a part of the method
//! object it publishes.

use std::collections::BTreeMap;

use serde_json::{Map, Value, json};

use crate::error::Owner;
use crate::method::{Declared, Host, MethodInfo};
use crate::registry::Registry;
use crate::rules::{Inputs, RuleSchema};

/// The OpenRPC version of the document.
pub const OPENRPC_VERSION: &str = "1.4.1";

/// What the document says about the service itself.
#[derive(Debug, Clone, Copy)]
pub struct About<'a> {
    /// The title of the service.
    pub title: &'a str,
    /// The version of the service.
    pub version: &'a str,
}

/// The document for the methods of `registry`, with their params described in the input language of
/// the service (`inputs`).
pub fn document<H: Host>(registry: &Registry<H>, inputs: &Inputs, about: About<'_>) -> Value {
    let mut schemas = Map::new();
    let mut errors: BTreeMap<String, Value> = BTreeMap::new();
    let methods: Vec<Value> = registry
        .iter()
        .map(|m| {
            let object = method_object(m.info(), inputs);
            collect(&object, m.info(), inputs, &mut schemas, &mut errors);
            object
        })
        .collect();
    json!({
        "openrpc": OPENRPC_VERSION,
        "info": {"title": about.title, "version": about.version},
        "methods": methods,
        "components": {
            "schemas": schemas,
            "errors": errors,
        },
    })
}

/// The method object of one description: `name`, `summary`, `paramStructure`, `params`,
/// `result`, `errors`.
pub fn method_object<X: ?Sized>(info: &MethodInfo<X>, inputs: &Inputs) -> Value {
    let params = params(&info.input, &info.objects, inputs);
    let declared = declared(info, !params.is_empty());
    json!({
        "name": info.name,
        "summary": info.description.trim(),
        "paramStructure": "by-name",
        "params": params,
        "result": result(info.result.as_ref()),
        "errors": declared
            .iter()
            .map(|d| json!({"$ref": format!("#/components/errors/{}", error_key(*d))}))
            .collect::<Vec<_>>(),
    })
}

/// The errors of a method: 1001 for a method with params, then those it declares, each once.
fn declared<X: ?Sized>(info: &MethodInfo<X>, has_params: bool) -> Vec<Declared> {
    let mut out: Vec<Declared> = Vec::new();
    if has_params {
        out.push(Declared::validation());
    }
    for d in &info.errors {
        if !out.contains(d) {
            out.push(*d);
        }
    }
    out
}

/// The Content Descriptors of the params: one per top-level field of the LIVR schema, the
/// required ones first.
fn params(input: &Value, objects: &[crate::ObjectParam], inputs: &Inputs) -> Vec<Value> {
    let Value::Object(fields) = input else {
        return Vec::new();
    };
    let mut required = Vec::new();
    let mut optional = Vec::new();
    for (name, rules) in fields {
        let c = inputs.field_schema_in(name, rules, objects);
        let d = json!({
            "name": name,
            "required": c.required,
            "schema": Value::Object(c.schema),
            (crate::extensions::Kit::Livr.key()): rules,
        });
        if c.required {
            required.push(d);
        } else {
            optional.push(d);
        }
    }
    required.extend(optional);
    required
}

/// The result's Content Descriptor: its schema without the definitions (they go into the
/// components); `{}` if the result is not typed or the schema says nothing about the value.
fn result(schema: Option<&Value>) -> Value {
    let schema = schema
        .map(|s| {
            let mut s = s.clone();
            if let Some(m) = s.as_object_mut() {
                m.remove("$schema");
                m.remove("components");
            }
            s
        })
        .filter(|s| !is_any(s))
        .unwrap_or_else(|| json!({}));
    json!({"name": "result", "schema": schema})
}

/// Whether the schema says nothing about the value: `true`, `{}` or a schema with only annotations.
fn is_any(s: &Value) -> bool {
    match s {
        Value::Bool(true) => true,
        Value::Object(m) => m
            .keys()
            .all(|k| matches!(k.as_str(), "title" | "description" | "$schema")),
        Value::Null
        | Value::Bool(false)
        | Value::Number(_)
        | Value::String(_)
        | Value::Array(_) => false,
    }
}

/// The key of an error in `components.errors`: its number, and the kind of a refusal.
fn error_key(d: Declared) -> String {
    match d.kind() {
        Some(kind) => format!("{}_{kind}", d.code().number()),
        None => d.code().number().to_string(),
    }
}

/// The message of the error object of a code.
fn error_message(d: Declared) -> String {
    let what = match (d.code().number(), d.code().owner()) {
        (1001, _) => "Некоректні параметри",
        (1004, _) => "Об'єкт не знайдено",
        (1005, _) => "Об'єкт змінено іншим користувачем",
        (1006, _) => "Дію заборонено правилом служби",
        (1009, _) => "Зараз недоступно: нічого не змінено",
        (_, Owner::Application) => "Помилка застосунку",
        (_, Owner::Protocol | Owner::Kit | Owner::Client) => "Помилка",
    };
    match d.kind() {
        Some(kind) => format!("{what}: {kind}"),
        None => what.to_string(),
    }
}

/// The components a method object references: the shared schemas of its rules (the bodies the
/// service declares with them, [`RuleSchema::Component`]) and of its result, and its errors.
fn collect<X: ?Sized>(
    object: &Value,
    info: &MethodInfo<X>,
    inputs: &Inputs,
    schemas: &mut Map<String, Value>,
    errors: &mut BTreeMap<String, Value>,
) {
    let mut names = Vec::new();
    references(&object["params"], &mut names);
    for name in names {
        if let Some(body) = inputs.component(&name) {
            schemas.entry(name).or_insert_with(body);
        }
    }
    for object in &info.objects {
        for (name, def) in object.described().1 {
            schemas.entry(name).or_insert(def);
        }
    }
    if let Some(Value::Object(defs)) = info
        .result
        .as_ref()
        .and_then(|r| r.get("components"))
        .and_then(|c| c.get("schemas"))
    {
        for (name, def) in defs {
            schemas.entry(name.clone()).or_insert_with(|| def.clone());
        }
    }
    let has_params = object["params"].as_array().is_some_and(|p| !p.is_empty());
    for d in declared(info, has_params) {
        errors
            .entry(error_key(d))
            .or_insert_with(|| json!({"code": d.code().number(), "message": error_message(d)}));
    }
}

/// The names of the shared schemas `value` references (`#/components/schemas/<name>`).
fn references(value: &Value, out: &mut Vec<String>) {
    match value {
        Value::Object(m) => {
            if let Some(Value::String(r)) = m.get("$ref")
                && let Some(name) = r.strip_prefix("#/components/schemas/")
                && !out.iter().any(|n| n == name)
            {
                out.push(name.to_string());
            }
            m.values().for_each(|v| references(v, out));
        }
        Value::Array(a) => a.iter().for_each(|v| references(v, out)),
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => {}
    }
}

impl Inputs {
    /// The body of the shared schema `name` that a service rule references
    /// ([`RuleSchema::Component`]): looked up in the service's own rules, then in the standard ones
    /// it describes.
    pub fn component(&self, name: &str) -> Option<fn() -> Value> {
        self.rules
            .iter()
            .map(|r| r.schema)
            .chain(self.standard_schemas.iter().map(|(_, s)| *s))
            .find_map(|s| match s {
                RuleSchema::Component(n, body) if n == name => Some(body),
                RuleSchema::Component(..) | RuleSchema::Passthrough | RuleSchema::Object => None,
            })
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]

    use serde_json::json;

    use super::*;
    use crate::method::{Method, info};
    use crate::testing::INPUTS;
    use crate::testing::service::{ECHO, Echo, Service};

    fn registry() -> Registry<Service> {
        let mut even = info::<Echo>();
        even.name = "test.page".into();
        even.input = json!({"size": ["required", "even"], "tag": "string"});
        Registry::build([Method::new(info::<Echo>(), ECHO), Method::new(even, ECHO)]).unwrap()
    }

    #[test]
    fn a_method_says_its_name_params_result_and_errors() {
        let doc = document(
            &registry(),
            &INPUTS,
            About {
                title: "Служба",
                version: "1.0.0",
            },
        );
        assert_eq!(doc["openrpc"], OPENRPC_VERSION);
        assert_eq!(doc["info"], json!({"title": "Служба", "version": "1.0.0"}));
        let echo = &doc["methods"][0];
        assert_eq!(echo["name"], "test.echo");
        assert_eq!(echo["summary"], "Повертає параметри");
        assert_eq!(echo["params"][0]["name"], "text");
        assert_eq!(echo["params"][0]["required"], true);
        assert_eq!(echo["params"][0]["schema"]["type"], "string");
        assert_eq!(
            echo["result"],
            json!({"name": "result", "schema": {"type": "object"}})
        );
        assert_eq!(
            echo["errors"],
            json!([{"$ref": "#/components/errors/1001"}, {"$ref": "#/components/errors/1006_TOO_LOUD"}])
        );
        assert_eq!(doc["components"]["errors"]["1006_TOO_LOUD"]["code"], 1006);
        // the required params first
        assert_eq!(
            error_message(Declared::busy("NOT_SET_UP")),
            "Зараз недоступно: нічого не змінено: NOT_SET_UP"
        );
        assert_eq!(error_key(Declared::busy("NOT_SET_UP")), "1009_NOT_SET_UP");
        let page = &doc["methods"][1];
        assert_eq!(page["params"][0]["name"], "size");
        assert_eq!(page["params"][1]["name"], "tag");
    }

    /// Every `$ref` in the document names a component that it has: the component bodies of the
    /// rules come with their declarations.
    #[test]
    fn the_document_references_only_the_components_it_has() {
        let doc = document(
            &registry(),
            &INPUTS,
            About {
                title: "Служба",
                version: "1.0.0",
            },
        );
        let mut names = Vec::new();
        references(&doc["methods"], &mut names);
        assert!(names.contains(&"Even".to_string()), "{names:?}");
        for name in names {
            assert!(doc["components"]["schemas"].get(&name).is_some(), "{name}");
        }
    }
}
