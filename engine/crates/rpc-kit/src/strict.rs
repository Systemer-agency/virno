//! The keys of the params that a LIVR schema does not declare (п. 6). LIVR drops such a key
//! silently, so a client that misspells a parameter (`doc_type` for `docType`) gets a response as
//! if it had not sent it. The walk goes exactly where the schema of the method says
//! `additionalProperties: false` ([`crate::Inputs::params_schema`]): the top level, a
//! `nested_object`, every item of a `list_of_objects` and of a `list_of` such objects. A field with
//! any other rule (`any_object`, a declared object type, `variable_object`,
//! `list_of_different_objects`, `or`, a rule of the service) accepts whatever keys its own check
//! allows. The schema shows this; there is no list of exceptions.

use serde_json::{Map, Value};

use crate::schema::{rule_list, rule_parts};

/// One key the schema does not declare.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnknownKey {
    /// The key itself (`tpye`).
    pub key: String,
    /// Its path in the params: `tpye`, `filter.tpye`, `rows[2].tpye`.
    pub path: String,
    /// Its JSON Pointer (RFC 6901): `/filter/tpye`, `/rows/2/tpye`.
    pub pointer: String,
    /// The path of the containing object (`""` for the top level of the params).
    pub parent: String,
    /// The row of the innermost list that contains the key: the path of the list without indexes
    /// (`rows`, `rows.lines`) and the row number, counted **from 1**, as a message shows it to the
    /// user («Рядки, рядок 2»); `None` if not in a list.
    pub row: Option<(String, usize)>,
    /// The keys that object declares, sorted.
    pub known: Vec<String>,
}

/// The keys of `params` that `schema` (the LIVR schema of an input as JSON: field → rules) does not
/// declare, in the order of the params, with nested ones after the key that contains them. There
/// are none if `schema` is not an object (`null`: an input without a fixed schema) or `params` is
/// not an object.
pub fn unknown_keys(schema: &Value, params: &Value) -> Vec<UnknownKey> {
    unknown_keys_with(schema, params, &|_, _| false)
}

/// [`unknown_keys`] for params where a top-level field may be a body with its own schema. If
/// `own_body(name, rules)` is true, the service publishes the field with a separate schema (a
/// document, a catalog card), whose keys its own check reads, so the walk does not go into it.
pub fn unknown_keys_with(
    schema: &Value,
    params: &Value,
    own_body: &dyn Fn(&str, &Value) -> bool,
) -> Vec<UnknownKey> {
    let mut out = Vec::new();
    if let (Value::Object(fields), Value::Object(given)) = (schema, params) {
        for (key, value) in given {
            match fields.get(key) {
                Some(rules) if own_body(key, rules) => {}
                Some(rules) => field(rules, value, &At::root().key(key), &mut out),
                None => out.push(unknown(fields, key, &At::root())),
            }
        }
    }
    out
}

/// The key `key` of the object at `at`, which declares `fields` and not it.
fn unknown(fields: &Map<String, Value>, key: &str, at: &At) -> UnknownKey {
    let here = at.key(key);
    let mut known: Vec<String> = fields.keys().cloned().collect();
    known.sort_unstable();
    UnknownKey {
        key: key.to_string(),
        path: here.path,
        pointer: here.pointer,
        parent: at.path.clone(),
        row: at.row.clone(),
        known,
    }
}

/// Where a value is: its path, its pointer, its path without indexes and the row of the innermost
/// list.
struct At {
    path: String,
    pointer: String,
    plain: String,
    row: Option<(String, usize)>,
}

impl At {
    fn root() -> Self {
        At {
            path: String::new(),
            pointer: String::new(),
            plain: String::new(),
            row: None,
        }
    }

    fn key(&self, key: &str) -> Self {
        let join = |base: &str| {
            if base.is_empty() {
                key.to_string()
            } else {
                format!("{base}.{key}")
            }
        };
        At {
            path: join(&self.path),
            pointer: format!(
                "{}/{}",
                self.pointer,
                key.replace('~', "~0").replace('/', "~1")
            ),
            plain: join(&self.plain),
            row: self.row.clone(),
        }
    }

    fn item(&self, i: usize) -> Self {
        At {
            path: format!("{}[{i}]", self.path),
            pointer: format!("{}/{i}", self.pointer),
            plain: self.plain.clone(),
            row: Some((self.plain.clone(), i + 1)),
        }
    }
}

fn object(
    fields: &Map<String, Value>,
    given: &Map<String, Value>,
    at: &At,
    out: &mut Vec<UnknownKey>,
) {
    for (key, value) in given {
        match fields.get(key) {
            Some(rules) => field(rules, value, &at.key(key), out),
            None => out.push(unknown(fields, key, at)),
        }
    }
}

/// The value of a field by its rules: an object rule declares the keys of the value.
fn field(rules: &Value, value: &Value, at: &At, out: &mut Vec<UnknownKey>) {
    for rule in rule_list(rules) {
        for (name, args) in rule_parts(&rule) {
            match (name.as_str(), args.as_slice(), value) {
                ("nested_object", [Value::Object(fields)], Value::Object(given)) => {
                    object(fields, given, at, out);
                }
                ("list_of_objects", [Value::Object(fields)], Value::Array(items)) => {
                    for (i, item) in items.iter().enumerate() {
                        if let Value::Object(given) = item {
                            object(fields, given, &at.item(i), out);
                        }
                    }
                }
                ("list_of", args, Value::Array(items)) => {
                    let rules = match args {
                        [one] => one.clone(),
                        many => Value::Array(many.to_vec()),
                    };
                    for (i, item) in items.iter().enumerate() {
                        field(&rules, item, &at.item(i), out);
                    }
                }
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]

    use serde_json::json;

    use super::*;

    fn paths(schema: &Value, params: &Value) -> Vec<(String, String, String)> {
        unknown_keys(schema, params)
            .into_iter()
            .map(|u| (u.path, u.pointer, u.parent))
            .collect()
    }

    /// Covers the top level, a nested object, the items of a list of objects and of a list of
    /// nested objects; a free-form object (`any_object`) and an input without a schema accept any
    /// key.
    #[test]
    fn the_walk_goes_where_the_schema_forbids_other_keys() {
        let schema = json!({
            "type": ["required", "string"],
            "filter": {"nested_object": {"org": "uuid", "kinds": {"list_of": "string"}}},
            "rows": ["required", {"list_of_objects": {"qty": "integer"}}],
            "groups": {"list_of": [{"nested_object": {"name": "string"}}]},
            "extra": "any_object",
        });
        let params = json!({
            "type": "a",
            "tpye": "b",
            "filter": {"org": "x", "orgg": "y"},
            "rows": [{"qty": 1}, {"qty": 2, "price": 3}],
            "groups": [{"name": "a", "nmae": "b"}],
            "extra": {"anything": 1},
        });
        assert_eq!(
            paths(&schema, &params),
            [
                ("tpye", "/tpye", ""),
                ("filter.orgg", "/filter/orgg", "filter"),
                ("rows[1].price", "/rows/1/price", "rows[1]"),
                ("groups[0].nmae", "/groups/0/nmae", "groups[0]"),
            ]
            .map(|(a, b, c)| (a.to_string(), b.to_string(), c.to_string()))
        );
        let u = &unknown_keys(&schema, &params)[1];
        assert_eq!(u.known, ["kinds", "org"]);
        assert_eq!(u.row, None);
        // The list row, numbered from 1 as a user reads it.
        let rows: Vec<_> = unknown_keys(&schema, &params)
            .into_iter()
            .map(|u| u.row)
            .collect();
        assert_eq!(
            rows,
            [
                None,
                None,
                Some(("rows".to_string(), 2)),
                Some(("groups".to_string(), 1))
            ]
        );
        assert!(unknown_keys(&Value::Null, &json!({"any": 1})).is_empty());
        assert!(unknown_keys(&json!({}), &json!([1])).is_empty());
        // A field that is a body with its own schema: its keys are not walked.
        let own = unknown_keys_with(&schema, &params, &|name, _| name == "filter");
        assert_eq!(own.len(), 3);
        assert!(own.iter().all(|u| !u.path.starts_with("filter")));
        // A key with `/` and `~` is one token of the pointer.
        assert_eq!(
            unknown_keys(&json!({}), &json!({"a/b~c": 1}))[0].pointer,
            "/a~1b~0c"
        );
    }
}
