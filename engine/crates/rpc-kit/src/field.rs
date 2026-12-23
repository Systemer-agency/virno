//! [`FieldError`]: one message of a validation error, bound to a path in the params.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// One validation message, optionally bound to a field path such as `goods[2].qty`.
///
/// The LIVR 3 details (`code`, `rule`, `params`, `pointer`, item 4) are optional here: the kit's
/// LIVR translation and the generic checks of a service set them. A 1001 response always carries
/// all four ([`FieldError::details_json`]), and messages without a known rule get
/// [`BUSINESS_RULE`]. Warnings (`warnings: [{field, message}]`) keep their shape.
///
/// Its JSON Schema is the only source of the message schemas in an API document (the `FieldWarning`
/// and `FieldError` components of the engine): the kit knows no catalogue of notices, so it types
/// `fix` as an object, and an application that has a catalogue names the schema.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct FieldError {
    // The `///` line of a field is its description in the API schema, one line for the caller (the
    // budgets of `api.module`); what a developer needs goes in a `//` comment next to it. The
    // contract of error 1001 describes the LIVR details (`rule`, `params`, `pointer`), so they have
    // no `///` line.
    //
    // List items and table rows use zero-based indexes: `goods[0].qty`.
    /// Path (`goods[0].qty`); empty for the whole object.
    pub field: String,
    /// Text in Ukrainian.
    pub message: String,
    // A warning or an error made from a notice: its code in the catalogue of notices
    // (`<module>.<name>`, `engine::notice`).
    /// LIVR code, `BUSINESS_RULE` or the code of a notice.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    // The LIVR rule that failed (`required`, `max_length`, `iban`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rule: Option<String>,
    // The arguments of the rule (`{"max_length": 12}` → `12`); a notice that needs a confirmation
    // names the way to confirm here: `{"confirm": {"via": "FIELD", "object": …, "field": …}}` or
    // `{"confirm": {"via": "PARAM", "method": …, "param": …}}`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub params: Option<Value>,
    // JSON Pointer of the value (`/codes/0/kind`): [`field_pointer`] of `field`; a service that
    // edits objects of another shape sets its own (`/tables/goods/2/qty`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pointer: Option<String>,
    // `engine::notice::Notice::cause`.
    /// Why, when the text does not say it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cause: Option<String>,
    // The `fix` of the code in the catalogue of notices: where in the interface (`target`: `FIELD`,
    // `DOCUMENT`, `CATALOG`, `REPORT`, `METHOD`, `POLICY`, with its object) and how, in Ukrainian
    // (`how`). `None` for a message without a code or for an informational notice. The kit knows no
    // catalogue: the application names its schema.
    /// What fixes it: where (`target`) and how (`how`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<serde_json::Map<String, Value>>")]
    pub fix: Option<Value>,
}

/// Code of a 1001 message that comes from a domain rule of a service, not from a LIVR rule (`rule`
/// is `null`).
pub const BUSINESS_RULE: &str = "BUSINESS_RULE";

impl FieldError {
    pub fn new(field: impl Into<String>, message: impl Into<String>) -> Self {
        FieldError {
            field: field.into(),
            message: message.into(),
            code: None,
            rule: None,
            params: None,
            pointer: None,
            cause: None,
            fix: None,
        }
    }

    /// The error code (see [`FieldError::code`]).
    pub fn with_code(mut self, code: &str) -> Self {
        self.code = Some(code.to_string());
        self
    }

    /// Sets the LIVR rule and its arguments (`Value::Null` for none).
    pub fn with_rule(mut self, rule: &str, params: Value) -> Self {
        self.rule = Some(rule.to_string());
        self.params = (!params.is_null()).then_some(params);
        self
    }

    /// Sets the message arguments from a typed value (a struct with named fields: a line of a file,
    /// the document a message is about). Arguments that do not serialize, or serialize to something
    /// other than a JSON object, are an error: arguments are named, and [`FieldError::params_as`]
    /// reads them back by their names.
    pub fn with_params(mut self, params: &impl Serialize) -> Result<Self, serde_json::Error> {
        match serde_json::to_value(params)? {
            object @ Value::Object(_) => {
                self.params = Some(object);
                Ok(self)
            }
            other @ (Value::Null
            | Value::Bool(_)
            | Value::Number(_)
            | Value::String(_)
            | Value::Array(_)) => Err(serde::ser::Error::custom(format!(
                "the arguments of a message are named fields, not {other}"
            ))),
        }
    }

    /// The arguments set by [`FieldError::with_params`] read back as `T`: a message without
    /// arguments, or with arguments of another shape, is an error, not a default value.
    pub fn params_as<T: serde::de::DeserializeOwned>(&self) -> Result<T, serde_json::Error> {
        match &self.params {
            Some(params) => T::deserialize(params),
            None => Err(serde::de::Error::custom(format!(
                "the message «{}» has no arguments",
                self.message
            ))),
        }
    }

    /// The JSON Pointer of the value (see [`FieldError::pointer`]).
    pub fn with_pointer(mut self, pointer: impl Into<String>) -> Self {
        self.pointer = Some(pointer.into());
        self
    }

    /// The message as a 1001 response carries it: `field`, `message` and the LIVR 3 details, which
    /// are `code` ([`BUSINESS_RULE`] if unknown), `rule` and `params` (`null` if unknown) and
    /// `pointer` (from [`FieldError::pointer`], else [`field_pointer`] of `field`).
    pub fn details_json(&self) -> Value {
        let mut v = json!({
            "field": self.field,
            "message": self.message,
            // saturate: a domain-rule message has no LIVR code, the contract names it BUSINESS_RULE
            "code": self.code.as_deref().unwrap_or(BUSINESS_RULE),
            "rule": self.rule,
            "params": self.params,
            "pointer": self
                .pointer
                .clone()
                .unwrap_or_else(|| field_pointer(&self.field)),
        });
        // An error made from a notice also names its cause and its action.
        if let Some(o) = v.as_object_mut() {
            if let Some(c) = &self.cause {
                o.insert("cause".into(), json!(c));
            }
            if let Some(f) = &self.fix {
                o.insert("fix".into(), f.clone());
            }
        }
        v
    }
}

/// The JSON Pointer (RFC 6901) of a field path in the params (`""` for the whole object):
/// `codes[0].kind` → `/codes/0/kind`, `a/b` → `/a~1b`.
pub fn field_pointer(field: &str) -> String {
    let mut out = String::new();
    for s in field_segments(field) {
        out.push('/');
        out.push_str(&s.replace('~', "~0").replace('/', "~1"));
    }
    out
}

/// The parts of a field path: `goods[2].qty` → `["goods", "2", "qty"]`,
/// `data.children[0].name` → `["data", "children", "0", "name"]`. A service that maps paths onto
/// objects of another shape reads them (a document: `goods[2].qty` → `/tables/goods/2/qty`).
pub fn field_segments(field: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for c in field.chars() {
        match c {
            '.' | '[' | ']' => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            _ => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pointers_of_paths() {
        assert_eq!(field_pointer(""), "");
        assert_eq!(field_pointer("codes[0].kind"), "/codes/0/kind");
        assert_eq!(field_pointer("data.inn"), "/data/inn");
        assert_eq!(field_pointer("a/b.c~d"), "/a~1b/c~0d");
        assert_eq!(
            field_segments("data.children[0].name"),
            vec!["data", "children", "0", "name"]
        );
    }

    #[test]
    fn details_carry_the_four_parts() {
        let plain = FieldError::new("rows[1].qty", "Погано");
        assert_eq!(
            plain.details_json(),
            json!({"field": "rows[1].qty", "message": "Погано", "code": "BUSINESS_RULE",
                   "rule": null, "params": null, "pointer": "/rows/1/qty"})
        );
        let livr = FieldError::new("name", "Задовго")
            .with_code("TOO_LONG")
            .with_rule("max_length", json!(5))
            .with_pointer("/data/name");
        assert_eq!(
            livr.details_json(),
            json!({"field": "name", "message": "Задовго", "code": "TOO_LONG",
                   "rule": "max_length", "params": 5, "pointer": "/data/name"})
        );
        // A rule without arguments has no params.
        assert_eq!(
            FieldError::new("a", "b")
                .with_rule("required", Value::Null)
                .params,
            None
        );
        // The JSON of a warning keeps its shape.
        assert_eq!(
            serde_json::to_value(FieldError::new("a", "b")).unwrap(),
            json!({"field": "a", "message": "b"})
        );
        // An error made from a notice names its cause and its action.
        let notice = FieldError {
            cause: Some("Причина".into()),
            fix: Some(json!({"kind": "ACTION", "target": "FIELD", "how": "Заповніть"})),
            ..FieldError::new("a", "b").with_code("engine.x")
        };
        let d = notice.details_json();
        assert_eq!(d["cause"], "Причина");
        assert_eq!(d["fix"]["how"], "Заповніть");
        assert_eq!(
            serde_json::to_value(&notice).unwrap()["fix"]["target"],
            "FIELD"
        );
    }

    #[test]
    fn named_params_round_trip_and_others_are_errors() {
        #[derive(Debug, PartialEq, Serialize, Deserialize)]
        struct Line {
            line: u32,
        }
        let e = FieldError::new("file", "Погано")
            .with_params(&Line { line: 3 })
            .unwrap();
        assert_eq!(e.params_as::<Line>().unwrap(), Line { line: 3 });
        assert!(FieldError::new("file", "Погано").with_params(&3).is_err());
        assert!(
            FieldError::new("file", "Погано")
                .params_as::<Line>()
                .is_err()
        );
    }
}
