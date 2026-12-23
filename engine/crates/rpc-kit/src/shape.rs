//! The errors of an object param read by its type (one source). The value is checked against the
//! JSON Schema of the same type that describes the param, so every error is at the address of its
//! field, all reported at once, with what is allowed there: the keys of the object, the values of a
//! closed set, the type of a value. What the schema cannot express (the format of a date, a value
//! type of the kernel with its own message) comes from deserializing the type itself
//! ([`serde_error_text`]).

use serde_json::{Map, Value};

use crate::field::{FieldError, field_pointer};
use crate::input::UNKNOWN_FIELD;

/// The LIVR code for a missing required key.
const REQUIRED: &str = "REQUIRED";
/// The LIVR code for a value of the wrong type.
const FORMAT_ERROR: &str = "FORMAT_ERROR";
/// The code for a value outside a closed set (the LIVR code of `one_of`).
const NOT_ALLOWED_VALUE: &str = "NOT_ALLOWED_VALUE";
/// The rule that the errors of an object param name: the field takes the rule `object`
/// ([`crate::OBJECT`]), and its shape is the type's.
const RULE: &str = "object";
/// The labels of enum values in a service schema (its `x-enumLabels` extension).
const ENUM_LABELS: &str = "x-enumLabels";

/// The errors of `value` read as `T` at `path` (`choice`, `draft.modules.vat`). Empty if it
/// deserializes. Otherwise the errors that the schema of `T` finds, together with the values whose
/// format only the type knows; if neither finds anything, the single deserialization error at
/// `path`.
pub fn errors_of<T>(value: &Value, path: &str) -> Vec<FieldError>
where
    T: schemars::JsonSchema + serde::de::DeserializeOwned,
{
    errors_by::<T>(value, &crate::param_schema_of::<T>(), path)
}

/// [`errors_of`] with the schema of `T` as the service provides it (`root`, with its `components`):
/// the schema of the type with the words of its metadata (the title of an option, the labels of
/// enum values in `x-enumLabels`), so that the errors use them.
pub fn errors_by<T>(value: &Value, root: &Value, path: &str) -> Vec<FieldError>
where
    T: serde::de::DeserializeOwned,
{
    let Err(e) = serde_json::from_value::<T>(value.clone()) else {
        return Vec::new();
    };
    let mut walk = Walk {
        components: root
            .get("components")
            .and_then(|c| c.get("schemas"))
            .and_then(Value::as_object),
        out: Vec::new(),
    };
    walk.value(value, root, path);
    // Look for formats only the type knows even if the schema rejected another field:
    // deserialization stops at its first error, but the user should see all of them (one key of
    // `ui.prefs.set` of the wrong type must not hide the wrong period of the other).
    let related = |a: &str, b: &str| {
        a == b
            || [a, b].iter().zip([b, a]).any(|(outer, inner)| {
                inner
                    .strip_prefix(outer)
                    .is_some_and(|rest| rest.starts_with('.') || rest.starts_with('['))
            })
    };
    let schema_fields: Vec<String> = walk.out.iter().map(|e| e.field.clone()).collect();
    walk.out.extend(
        format_errors::<T>(value, root, path)
            .into_iter()
            .filter(|f| !schema_fields.iter().any(|s| related(s, &f.field))),
    );
    if walk.out.is_empty() {
        walk.out.push(error(
            path,
            format!("Поле «{path}»: {}", serde_error_text(&e)),
            FORMAT_ERROR,
            Value::Null,
        ));
    }
    walk.out.sort_by(|a, b| a.field.cmp(&b.field));
    walk.out
}

/// Finds where in `value` the type rejects a value that its schema does not forbid (a format: a
/// period, a date, an id, a variant of an untagged enum), with deserialization of the type as the
/// judge. An object is tried with its required keys plus one other key at a time, a list with one
/// item at a time; a part that still fails is examined further, down to the value that fails on its
/// own.
fn format_errors<T>(value: &Value, root: &Value, path: &str) -> Vec<FieldError>
where
    T: serde::de::DeserializeOwned,
{
    let walk = Walk {
        components: root
            .get("components")
            .and_then(|c| c.get("schemas"))
            .and_then(Value::as_object),
        out: Vec::new(),
    };
    let mut out = Vec::new();
    locate::<T>(&walk, value, &mut Vec::new(), Some(root), path, &mut out);
    out
}

/// A step into a JSON value: a key of an object or an item of a list.
enum Seg {
    Key(String),
    Item(usize),
}

fn node_mut<'v>(v: &'v mut Value, at: &[Seg]) -> Option<&'v mut Value> {
    let mut x = v;
    for seg in at {
        x = match seg {
            Seg::Key(k) => x.as_object_mut()?.get_mut(k)?,
            Seg::Item(i) => x.as_array_mut()?.get_mut(*i)?,
        };
    }
    Some(x)
}

/// `full` with its part at `at` replaced by `part`, read as `T`: the error, if any.
fn fails<T: serde::de::DeserializeOwned>(
    full: &Value,
    at: &[Seg],
    part: Value,
) -> Option<serde_json::Error> {
    let mut v = full.clone();
    *node_mut(&mut v, at)? = part;
    serde_json::from_value::<T>(v).err()
}

/// Finds the failing values in the part of `full` at `at` (its schema `schema`, when known);
/// `true` when it found one.
fn locate<T: serde::de::DeserializeOwned>(
    walk: &Walk<'_>,
    full: &Value,
    at: &mut Vec<Seg>,
    schema: Option<&Value>,
    path: &str,
    out: &mut Vec<FieldError>,
) -> bool {
    let schema = schema.and_then(|s| walk.resolve(s));
    let mut v = full.clone();
    let Some(node) = node_mut(&mut v, at).map(|n| n.clone()) else {
        return false;
    };
    let mut found = false;
    match &node {
        Value::Object(m) => {
            let required: Vec<&str> = schema
                .and_then(|s| s.get("required"))
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .collect();
            let base: Map<String, Value> = m
                .iter()
                .filter(|(k, _)| required.contains(&k.as_str()))
                .map(|(k, x)| (k.clone(), x.clone()))
                .collect();
            // If the required keys themselves fail, every other key would fail with them and none
            // can be judged alone; the error belongs to the required key that the type rejects (an
            // id of the wrong format, no matching variant of an untagged enum), not to the object.
            if fails::<T>(full, at, Value::Object(base.clone())).is_some() {
                return required_key_error::<T>(full, at, base, path, out);
            }
            for (key, x) in m {
                if required.contains(&key.as_str()) {
                    continue;
                }
                let mut alone = base.clone();
                alone.insert(key.clone(), x.clone());
                let Some(e) = fails::<T>(full, at, Value::Object(alone.clone())) else {
                    continue;
                };
                let field = if path.is_empty() {
                    key.clone()
                } else {
                    format!("{path}.{key}")
                };
                // Examine this key further, leaving the rest of the object aside.
                let mut narrowed = full.clone();
                if let Some(n) = node_mut(&mut narrowed, at) {
                    *n = Value::Object(alone);
                }
                at.push(Seg::Key(key.clone()));
                let child = schema
                    .and_then(|s| s.get("properties"))
                    .and_then(|p| p.get(key))
                    .or_else(|| schema.and_then(|s| s.get("additionalProperties")));
                let deeper = locate::<T>(walk, &narrowed, at, child, &field, out);
                at.pop();
                if !deeper {
                    out.push(error(
                        &field,
                        format!("Поле «{field}»: {}", serde_error_text(&e)),
                        FORMAT_ERROR,
                        Value::Null,
                    ));
                }
                found = true;
            }
        }
        Value::Array(items) => {
            for (i, x) in items.iter().enumerate() {
                let Some(e) = fails::<T>(full, at, Value::Array(vec![x.clone()])) else {
                    continue;
                };
                let field = format!("{path}[{i}]");
                let mut narrowed = full.clone();
                if let Some(n) = node_mut(&mut narrowed, at) {
                    *n = Value::Array(vec![x.clone()]);
                }
                at.push(Seg::Item(0));
                let child = schema.and_then(|s| s.get("items"));
                let deeper = locate::<T>(walk, &narrowed, at, child, &field, out);
                at.pop();
                if !deeper {
                    out.push(error(
                        &field,
                        format!("Поле «{field}»: {}", serde_error_text(&e)),
                        FORMAT_ERROR,
                        Value::Null,
                    ));
                }
                found = true;
            }
        }
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => {}
    }
    found
}

/// Reports the error of a required key of the object at `at` when the type rejects its required
/// keys (`base`): deserialization names the failing key (and the value inside it). Returns `false`
/// if it names the object itself (a missing key, which the schema reports).
fn required_key_error<T: serde::de::DeserializeOwned>(
    full: &Value,
    at: &[Seg],
    base: Map<String, Value>,
    path: &str,
    out: &mut Vec<FieldError>,
) -> bool {
    use serde_path_to_error::Segment;
    let mut v = full.clone();
    let Some(n) = node_mut(&mut v, at) else {
        return false;
    };
    *n = Value::Object(base);
    let Err(e) = serde_path_to_error::deserialize::<_, T>(v) else {
        return false;
    };
    let segments: Vec<&Segment> = e.path().iter().collect();
    // The path to the object matches `at`, and the error is deeper, inside it.
    let same_way = segments.len() > at.len()
        && segments.iter().zip(at).all(|(s, a)| match (s, a) {
            (Segment::Map { key }, Seg::Key(k)) => key == k,
            (Segment::Seq { index }, Seg::Item(i)) => index == i,
            _ => false,
        });
    if !same_way {
        return false;
    }
    let mut field = path.to_string();
    for s in &segments[at.len()..] {
        match s {
            Segment::Seq { index } => field.push_str(&format!("[{index}]")),
            Segment::Map { key } => {
                if !field.is_empty() {
                    field.push('.');
                }
                field.push_str(key);
            }
            Segment::Enum { .. } | Segment::Unknown => return false,
        }
    }
    out.push(error(
        &field,
        format!("Поле «{field}»: {}", serde_error_text(e.inner())),
        FORMAT_ERROR,
        Value::Null,
    ));
    true
}

/// The text that introduces the list of allowed values in the message for a value outside an
/// enumeration ([`not_allowed_message`]): [`with_texts`] keeps the list that follows it.
const ALLOWED_HEAD: &str = ". Допустимі значення: ";

/// The message for a value outside a closed set (one text for the core policy options, described by
/// their schema, and for module options, described by their metadata): «`what`: значення «v» не
/// підходить. Допустимі значення: FIFO — ФІФО; AVERAGE — …». It lists the codes with their labels
/// if every value has one, else only the codes.
pub fn not_allowed_message(
    what: &str,
    value: &Value,
    allowed: &[(String, Option<String>)],
) -> String {
    let shown = value
        .as_str()
        .map_or_else(|| value.to_string(), str::to_string);
    let labelled = !allowed.is_empty() && allowed.iter().all(|(_, l)| l.is_some());
    let list: Vec<String> = allowed
        .iter()
        .map(|(code, label)| match label {
            Some(label) if labelled => format!("{code} — {label}"),
            _ => code.clone(),
        })
        .collect();
    format!(
        "{what}: значення «{shown}» не підходить{ALLOWED_HEAD}{}",
        list.join(if labelled { "; " } else { ", " })
    )
}

/// Applies the texts of a type ([`crate::ParsedObject::TEXTS`]) to its `errors` at `path`: a format
/// error at a field the type names gets the user-facing text; for a value outside a closed set
/// there, the text is followed by the allowed values with their labels ([`not_allowed_message`]).
pub fn with_texts(
    mut errors: Vec<FieldError>,
    path: &str,
    texts: &[(&str, &str)],
) -> Vec<FieldError> {
    if texts.is_empty() {
        return errors;
    }
    for e in &mut errors {
        let Some(relative) = relative_field(&e.field, path) else {
            continue;
        };
        let Some((_, text)) = texts.iter().find(|(f, _)| *f == relative) else {
            continue;
        };
        match e.code.as_deref() {
            Some(FORMAT_ERROR) => e.message = (*text).to_string(),
            Some(NOT_ALLOWED_VALUE) => {
                let list = e
                    .message
                    .split_once(ALLOWED_HEAD)
                    .map(|(_, list)| list.to_string());
                e.message = match list {
                    Some(list) => format!("{text}{ALLOWED_HEAD}{list}"),
                    None => (*text).to_string(),
                };
            }
            _ => {}
        }
    }
    errors
}

/// The keys of `texts` ([`crate::ParsedObject::TEXTS`]) that name no field of the schema `root`
/// (with its `components`). A key can be a property (`registrationDate`), a property of list items
/// (`[].asset`) or a path through them (`opening.quarters[].income`), and the alternatives of an
/// optional value (`anyOf`, `oneOf`, `allOf`) are searched too. A text under an unknown key is
/// never shown: a typo brings back the schema's text with the JSON path.
pub fn texts_off_schema(root: &Value, texts: &[(&str, &str)]) -> Vec<String> {
    let components = root
        .get("components")
        .and_then(|c| c.get("schemas"))
        .and_then(Value::as_object);
    texts
        .iter()
        .filter(|(key, _)| !names_a_field(components, root, &steps_of(key)))
        .map(|(key, _)| (*key).to_string())
        .collect()
}

/// The steps of a [`crate::ParsedObject::TEXTS`] key: a name, or `[]` for a list item.
fn steps_of(key: &str) -> Vec<&str> {
    let mut out = Vec::new();
    for part in key.split('.') {
        // `quarters[]` → `quarters`, `[]`; `[]` → `[]`
        let mut pieces = part.split("[]");
        if let Some(name) = pieces.next().filter(|n| !n.is_empty()) {
            out.push(name);
        }
        for piece in pieces {
            out.push("[]");
            if !piece.is_empty() {
                out.push(piece);
            }
        }
    }
    out
}

/// Whether `steps` lead from `schema` to a field.
fn names_a_field(components: Option<&Map<String, Value>>, schema: &Value, steps: &[&str]) -> bool {
    // The field itself is reached: its schema may be a shared component the type does not carry
    // (`Timestamp`).
    if steps.is_empty() {
        return true;
    }
    let mut s = schema;
    for _ in 0..16 {
        let Some(r) = s.get("$ref").and_then(Value::as_str) else {
            break;
        };
        match r
            .strip_prefix("#/components/schemas/")
            .and_then(|n| components?.get(n))
        {
            Some(next) => s = next,
            None => return false,
        }
    }
    let Some((first, rest)) = steps.split_first() else {
        return true;
    };
    let branches = ["anyOf", "oneOf", "allOf"]
        .iter()
        .filter_map(|k| s.get(*k).and_then(Value::as_array))
        .flatten();
    let next = if *first == "[]" {
        s.get("items")
    } else {
        s.get("properties").and_then(|p| p.get(*first))
    };
    next.is_some_and(|n| names_a_field(components, n, rest))
        || branches
            .into_iter()
            .any(|b| names_a_field(components, b, steps))
}

/// `field` relative to `path`, with list indexes as `[]` (`draft.modules.assets[0].asset` at
/// `draft.modules.assets` → `[].asset`); `None` if it is not inside `path`.
fn relative_field(field: &str, path: &str) -> Option<String> {
    let rest = field.strip_prefix(path)?;
    let rest = match rest.strip_prefix('.') {
        Some(r) => r,
        None if rest.is_empty() || rest.starts_with('[') => rest,
        None => return None,
    };
    let mut out = String::with_capacity(rest.len());
    let mut in_index = false;
    for c in rest.chars() {
        match c {
            '[' => {
                in_index = true;
                out.push_str("[]");
            }
            ']' => in_index = false,
            _ if in_index => {}
            _ => out.push(c),
        }
    }
    Some(out)
}

fn error(field: &str, message: String, code: &str, params: Value) -> FieldError {
    FieldError::new(field, message)
        .with_code(code)
        .with_rule(RULE, params)
        .with_pointer(field_pointer(field))
}

struct Walk<'a> {
    components: Option<&'a Map<String, Value>>,
    out: Vec<FieldError>,
}

impl<'a> Walk<'a> {
    /// The schema that a `$ref` names, following chains of them; `None` for a component that the
    /// type does not carry (a shared schema registered by the service: `Date`), which
    /// deserialization of the type checks instead.
    fn resolve(&self, schema: &'a Value) -> Option<&'a Value> {
        let mut s = schema;
        for _ in 0..16 {
            let Some(r) = s.get("$ref").and_then(Value::as_str) else {
                return Some(s);
            };
            let name = r.strip_prefix("#/components/schemas/")?;
            s = self.components?.get(name)?;
        }
        None
    }

    fn value(&mut self, v: &Value, schema: &'a Value, at: &str) {
        let Some(s) = self.resolve(schema) else {
            return;
        };
        let alternatives = s
            .get("anyOf")
            .or_else(|| s.get("oneOf"))
            .and_then(Value::as_array);
        if let Some(branches) = alternatives {
            self.alternatives(v, branches, at);
            return;
        }
        for part in s
            .get("allOf")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            self.value(v, part, at);
        }
        if !self.admits(s, v) {
            let what = types_of(s).iter().map(|t| type_name(t)).collect::<Vec<_>>();
            self.out.push(error(
                at,
                format!("Поле «{at}»: очікується {}", what.join(" або ")),
                FORMAT_ERROR,
                Value::Null,
            ));
            return;
        }
        if let Some(allowed) = s.get("enum").and_then(Value::as_array)
            && !allowed.contains(v)
        {
            // Show the values with their labels (`x-enumLabels` of a metadata field: «FIFO —
            // ФІФО»), so the user sees what each code means; name the field by its title alone, as
            // the form shows it.
            let labels = s.get(ENUM_LABELS).and_then(Value::as_object);
            let list: Vec<(String, Option<String>)> = allowed
                .iter()
                // `null` of an optional value is no value to choose: it is not listed
                .filter(|a| !a.is_null())
                .map(|a| {
                    let code = a.as_str().map_or_else(|| a.to_string(), str::to_string);
                    let label = labels
                        .and_then(|l| l.get(&code))
                        .and_then(Value::as_str)
                        .map(str::to_string);
                    (code, label)
                })
                .collect();
            let title = s.get("title").and_then(Value::as_str);
            let what = match (title, labels) {
                (Some(t), Some(_)) => t.to_string(),
                (Some(t), None) => format!("{t} («{at}»)"),
                (None, _) => format!("Поле «{at}»"),
            };
            self.out.push(error(
                at,
                not_allowed_message(&what, v, &list),
                NOT_ALLOWED_VALUE,
                serde_json::json!({"allowed": allowed}),
            ));
            return;
        }
        match v {
            Value::Object(m) => self.object(m, s, at),
            Value::Array(items) => {
                if let Some(item) = s.get("items") {
                    for (i, x) in items.iter().enumerate() {
                        self.value(x, item, &format!("{at}[{i}]"));
                    }
                }
            }
            Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => {}
        }
    }

    /// Checks a value against alternatives (`Option<T>`, an untagged enum): if one of them accepts
    /// it, there is no error; otherwise the errors come from the alternative that matches the
    /// value's JSON type, or name the types it may have.
    fn alternatives(&mut self, v: &Value, branches: &'a [Value], at: &str) {
        let mut fitting = Vec::new();
        for b in branches {
            let mut trial = Walk {
                components: self.components,
                out: Vec::new(),
            };
            trial.value(v, b, at);
            if trial.out.is_empty() {
                return;
            }
            if self.resolve(b).is_some_and(|s| self.admits(s, v)) {
                fitting.push(trial.out);
            }
        }
        if let Some(first) = fitting.into_iter().next() {
            self.out.extend(first);
            return;
        }
        let mut what: Vec<&str> = Vec::new();
        for b in branches {
            for t in self.types_of_alternative(b) {
                let name = type_name(t);
                if !what.contains(&name) {
                    what.push(name);
                }
            }
        }
        self.out.push(error(
            at,
            format!("Поле «{at}»: очікується {}", what.join(" або ")),
            FORMAT_ERROR,
            Value::Null,
        ));
    }

    fn object(&mut self, m: &Map<String, Value>, s: &'a Value, at: &str) {
        let props = s.get("properties").and_then(Value::as_object);
        let child = |key: &str| {
            if at.is_empty() {
                key.to_string()
            } else {
                format!("{at}.{key}")
            }
        };
        for key in s
            .get("required")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
        {
            if m.get(key).is_none_or(Value::is_null) {
                let field = child(key);
                self.out.push(error(
                    &field,
                    format!("Не заповнено поле «{field}»"),
                    REQUIRED,
                    Value::Null,
                ));
            }
        }
        let extra = s.get("additionalProperties");
        for (key, x) in m {
            let field = child(key);
            if let Some(p) = props.and_then(|p| p.get(key)) {
                self.value(x, p, &field);
                continue;
            }
            match extra {
                Some(Value::Bool(false)) => {
                    let mut known: Vec<&str> = props
                        .map(|p| p.keys().map(String::as_str).collect())
                        // saturate: a schema without `properties` has no known keys, so the list of them is empty
                        .unwrap_or_default();
                    known.sort_unstable();
                    self.out.push(error(
                        &field,
                        format!(
                            "Невідоме поле «{key}» у «{at}». Допустимі поля: {}",
                            known.join(", ")
                        ),
                        UNKNOWN_FIELD,
                        serde_json::json!({"allowed": known}),
                    ));
                }
                Some(extra @ Value::Object(_)) => self.value(x, extra, &field),
                _ => {}
            }
        }
    }

    /// The JSON types that a branch of alternatives accepts, including nested alternatives (for an
    /// `Option` of an untagged enum, `anyOf [anyOf [string, number], null]` accepts a string, a
    /// number or null, not only null).
    fn types_of_alternative(&self, b: &'a Value) -> Vec<&'a str> {
        let Some(s) = self.resolve(b) else {
            return Vec::new();
        };
        match s
            .get("anyOf")
            .or_else(|| s.get("oneOf"))
            .and_then(Value::as_array)
        {
            Some(inner) => inner
                .iter()
                .flat_map(|x| self.types_of_alternative(x))
                .collect(),
            None => types_of(s),
        }
    }

    /// Whether the schema `s` accepts the JSON type of `v` (a schema without `type` accepts any; an
    /// alternative accepts what one of its branches accepts).
    fn admits(&self, s: &Value, v: &Value) -> bool {
        if let Some(branches) = s
            .get("anyOf")
            .or_else(|| s.get("oneOf"))
            .and_then(Value::as_array)
        {
            return branches
                .iter()
                .any(|b| self.resolve(b).is_none_or(|b| self.admits(b, v)));
        }
        let types = types_of(s);
        // The type itself judges a string value type with a pattern (a sum, an id, a month): a sum
        // also accepts a number.
        let own_format = s.get("pattern").is_some() && types.contains(&"string") && v.is_number();
        own_format || types.is_empty() || types.iter().any(|t| is_of_type(v, t))
    }
}

fn types_of(s: &Value) -> Vec<&str> {
    match s.get("type") {
        Some(Value::String(t)) => vec![t.as_str()],
        Some(Value::Array(ts)) => ts.iter().filter_map(Value::as_str).collect(),
        _ => Vec::new(),
    }
}

fn is_of_type(v: &Value, t: &str) -> bool {
    match t {
        "string" => v.is_string(),
        "number" => v.is_number(),
        "integer" => v.is_i64() || v.is_u64(),
        "boolean" => v.is_boolean(),
        "object" => v.is_object(),
        "array" => v.is_array(),
        "null" => v.is_null(),
        _ => true,
    }
}

fn type_name(t: &str) -> &'static str {
    match t {
        "string" => "рядок",
        "number" => "число",
        "integer" => "ціле число",
        "boolean" => "так чи ні (true / false)",
        "object" => "об'єкт",
        "array" => "список",
        "null" => "null",
        _ => "значення іншого типу",
    }
}

/// A Ukrainian message for a deserialization error (`serde_json` reports in English). The common
/// cases are translated: a missing or unknown field, a value outside an enumeration and a value of
/// the wrong type.
pub fn serde_error_text(e: &serde_json::Error) -> String {
    let raw = e.to_string();
    // `… at line 1 column 23` is meaningless for parameters built by the client.
    let text = raw
        .split_once(" at line ")
        // saturate: a serde text without the position suffix is the text itself
        .map_or(raw.as_str(), |(text, _)| text);
    let quoted = |s: &str| -> Vec<String> {
        s.split('`')
            .enumerate()
            .filter(|(i, _)| i % 2 == 1)
            .map(|(_, part)| part.to_string())
            .collect()
    };
    if let Some(rest) = text.strip_prefix("missing field ")
        && let Some(name) = quoted(rest).first()
    {
        return format!("не заповнено параметр «{name}»");
    }
    if let Some(rest) = text.strip_prefix("unknown field ")
        && let Some(name) = quoted(rest).first()
    {
        return format!("невідомий параметр «{name}»");
    }
    if let Some(rest) = text.strip_prefix("unknown variant ") {
        let parts = quoted(rest);
        if let Some((value, allowed)) = parts.split_first() {
            return if allowed.is_empty() {
                format!("недопустиме значення «{value}»")
            } else {
                format!(
                    "недопустиме значення «{value}» (допустимі: {})",
                    allowed.join(", ")
                )
            };
        }
    }
    if let Some(rest) = text.strip_prefix("invalid type: ") {
        // saturate: an `invalid type` text without the expected part names no expected type, and the message is then written without it
        let expected = rest.split(", expected ").nth(1).unwrap_or("");
        let what = match expected {
            e if e.contains("string") || e.contains("UUID") => "рядок",
            e if e.contains("bool") => "булеве значення",
            e if e.contains("integer") || e.starts_with('i') || e.starts_with('u') => "ціле число",
            e if e.contains("sequence") => "масив",
            e if e.contains("map") || e.starts_with("struct") => "об'єкт",
            _ => "",
        };
        return if what.is_empty() {
            "некоректний тип значення".to_string()
        } else {
            format!("некоректний тип значення (очікується {what})")
        };
    }
    if text.contains("UUID") {
        return "некоректний ідентифікатор".to_string();
    }
    if text.contains("premature end of input")
        || text.contains("input contains invalid characters")
        || text.contains("input is out of range")
        || text.contains("input is not enough for unique date")
        || text.contains("trailing input")
    {
        return "некоректна дата (очікується РРРР-ММ-ДД)".to_string();
    }
    // Custom errors of the kernel value types (numbers, periods) are already Ukrainian.
    if text
        .chars()
        .any(|c| matches!(c, 'а'..='я' | 'А'..='Я' | 'і' | 'ї' | 'є' | 'ґ'))
    {
        return text.to_string();
    }
    "некоректне значення параметра".to_string()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]

    use serde_json::json;

    use super::*;

    /// A test context, like the `ChoiceContext` of the engine.
    #[derive(schemars::JsonSchema, serde::Deserialize)]
    #[serde(rename_all = "camelCase", deny_unknown_fields)]
    #[expect(dead_code, reason = "read by its errors only")]
    struct Context {
        form: String,
        #[serde(default)]
        table: Option<String>,
        #[serde(default)]
        kind: Option<Kind>,
        #[serde(default)]
        rows: Vec<Row>,
    }

    #[derive(schemars::JsonSchema, serde::Deserialize)]
    #[serde(rename_all = "SCREAMING_SNAKE_CASE")]
    enum Kind {
        Goods,
        Service,
    }

    #[derive(schemars::JsonSchema, serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    #[expect(dead_code, reason = "read by its errors only")]
    struct Row {
        qty: u32,
    }

    fn fields(errors: &[FieldError]) -> Vec<(&str, &str)> {
        errors
            .iter()
            .map(|e| (e.field.as_str(), e.code.as_deref().unwrap_or("")))
            .collect()
    }

    #[test]
    fn a_value_of_the_type_has_no_errors() {
        let v = json!({"form": "document:x", "kind": "GOODS", "rows": [{"qty": 1}]});
        assert!(errors_of::<Context>(&v, "choice").is_empty());
    }

    #[test]
    fn every_error_is_at_its_field_with_what_is_allowed() {
        let v = json!({"form": 5, "colour": 1, "kind": "OTHER", "rows": [{"qty": 1, "x": 2}, {"qty": "a"}]});
        let errors = errors_of::<Context>(&v, "choice");
        assert_eq!(
            fields(&errors),
            vec![
                ("choice.colour", UNKNOWN_FIELD),
                ("choice.form", FORMAT_ERROR),
                ("choice.kind", NOT_ALLOWED_VALUE),
                ("choice.rows[0].x", UNKNOWN_FIELD),
                ("choice.rows[1].qty", FORMAT_ERROR),
            ],
            "{errors:#?}"
        );
        assert_eq!(
            errors[0].message,
            "Невідоме поле «colour» у «choice». Допустимі поля: form, kind, rows, table"
        );
        assert_eq!(errors[0].pointer.as_deref(), Some("/choice/colour"));
        assert_eq!(errors[1].message, "Поле «choice.form»: очікується рядок");
        assert!(
            errors[2]
                .message
                .contains("Допустимі значення: GOODS, SERVICE"),
            "{}",
            errors[2].message
        );
    }

    /// The service's schema labels the values of an enumeration (`x-enumLabels`) and the field
    /// (`title`): the error uses them, not the codes alone.
    #[test]
    fn the_values_of_an_enumeration_are_named_by_their_labels() {
        let mut root = crate::param_schema_of::<Context>();
        root["properties"]["kind"] = json!({
            "title": "Вид позиції",
            "type": "string",
            "enum": ["GOODS", "SERVICE"],
            "x-enumLabels": {"GOODS": "Товар", "SERVICE": "Послуга"},
        });
        let errors = errors_by::<Context>(&json!({"form": "x", "kind": "OTHER"}), &root, "choice");
        assert_eq!(fields(&errors), vec![("choice.kind", NOT_ALLOWED_VALUE)]);
        assert_eq!(
            errors[0].message,
            "Вид позиції: значення «OTHER» не підходить. Допустимі значення: GOODS — Товар; SERVICE — Послуга"
        );
    }

    /// A value that only the type rejects (its own format).
    #[derive(schemars::JsonSchema, serde::Deserialize)]
    #[expect(dead_code, reason = "read by its errors only")]
    struct Even(#[serde(deserialize_with = "even")] u32);

    fn even<'de, D: serde::Deserializer<'de>>(d: D) -> Result<u32, D::Error> {
        let n = <u32 as serde::Deserialize>::deserialize(d)?;
        if n % 2 == 0 {
            Ok(n)
        } else {
            Err(serde::de::Error::custom("непарне число"))
        }
    }

    #[derive(schemars::JsonSchema, serde::Deserialize)]
    #[expect(dead_code, reason = "read by its errors only")]
    struct Counts {
        name: String,
        #[serde(default)]
        a: Option<Even>,
        #[serde(default)]
        b: Option<Even>,
    }

    #[test]
    fn a_format_only_the_type_knows_is_at_its_key() {
        let errors = errors_of::<Counts>(&json!({"name": "x", "a": 3, "b": 5}), "values");
        assert_eq!(
            fields(&errors),
            vec![("values.a", FORMAT_ERROR), ("values.b", FORMAT_ERROR)]
        );
        assert_eq!(errors[0].message, "Поле «values.a»: непарне число");
    }

    #[test]
    fn a_format_is_named_beside_an_error_of_the_schema() {
        // `a` has the wrong JSON type (found by the schema), `b` a format that only the type knows:
        // deserialization stops at the first, but both are reported
        let errors = errors_of::<Counts>(&json!({"name": "x", "a": "два", "b": 5}), "values");
        assert_eq!(
            fields(&errors),
            vec![("values.a", FORMAT_ERROR), ("values.b", FORMAT_ERROR)],
            "{errors:#?}"
        );
        assert_eq!(errors[1].message, "Поле «values.b»: непарне число");
        // The schema rejects a required key: the other keys are not judged along with it.
        let errors = errors_of::<Counts>(&json!({"name": 1, "a": 2}), "values");
        assert_eq!(
            fields(&errors),
            vec![("values.name", FORMAT_ERROR)],
            "{errors:#?}"
        );
    }

    #[derive(schemars::JsonSchema, serde::Deserialize)]
    #[expect(dead_code, reason = "read by its errors only")]
    struct Lines {
        name: String,
        #[serde(default)]
        lines: Vec<Counts>,
    }

    #[test]
    fn a_format_inside_a_list_is_at_its_item_and_key() {
        let v = json!({"name": "x", "lines": [{"name": "a", "a": 2}, {"name": "b", "b": 7}]});
        let errors = errors_of::<Lines>(&v, "spec");
        assert_eq!(
            fields(&errors),
            vec![("spec.lines[1].b", FORMAT_ERROR)],
            "{errors:#?}"
        );
    }

    #[test]
    fn a_missing_required_key_is_named() {
        let errors = errors_of::<Context>(&json!({}), "choice");
        assert_eq!(fields(&errors), vec![("choice.form", REQUIRED)]);
        assert_eq!(errors[0].message, "Не заповнено поле «choice.form»");
    }

    /// A card of a row: an even number or a new card (the card of an asset of the wizard).
    #[derive(schemars::JsonSchema, serde::Deserialize)]
    #[serde(untagged)]
    #[expect(dead_code, reason = "read by its errors only")]
    enum Card {
        Id(Even),
        New { name: String },
    }

    #[derive(schemars::JsonSchema, serde::Deserialize)]
    #[expect(dead_code, reason = "read by its errors only")]
    struct CardRow {
        card: Card,
        #[serde(default)]
        a: Option<Even>,
    }

    /// When the type rejects a required key, the error names the key itself, not the object that
    /// holds it.
    #[test]
    fn a_required_key_of_a_wrong_format_is_at_the_key() {
        let errors = errors_of::<Vec<CardRow>>(&json!([{"card": 2}, {"card": 3, "a": 4}]), "rows");
        assert_eq!(
            fields(&errors),
            vec![("rows[1].card", FORMAT_ERROR)],
            "{errors:#?}"
        );
        // A string in a format the type cannot read: the error is at the key, as above.
        let errors = errors_of::<CardRow>(&json!({"card": "abc"}), "row");
        assert_eq!(
            fields(&errors),
            vec![("row.card", FORMAT_ERROR)],
            "{errors:#?}"
        );
    }

    #[derive(schemars::JsonSchema, serde::Deserialize)]
    #[expect(dead_code, reason = "read by its errors only")]
    struct Share {
        #[serde(default)]
        share: Option<TextOrNumber>,
    }

    #[derive(schemars::JsonSchema, serde::Deserialize)]
    #[serde(untagged)]
    #[expect(dead_code, reason = "read by its errors only")]
    enum TextOrNumber {
        Text(String),
        Number(f64),
    }

    /// An `Option` of an untagged enum accepts what its variants accept, plus null: the hint names
    /// them all, not only null.
    #[test]
    fn an_optional_union_names_every_type_it_takes() {
        let errors = errors_of::<Share>(&json!({"share": true}), "part");
        assert_eq!(fields(&errors), vec![("part.share", FORMAT_ERROR)]);
        assert_eq!(
            errors[0].message, "Поле «part.share»: очікується рядок або число або null",
            "{errors:#?}"
        );
    }

    /// The texts of a type describe a value of a wrong format in the user's words, at any item of a
    /// list (`[]`); other errors keep their own texts.
    #[test]
    fn the_texts_of_the_type_name_a_wrong_format() {
        let texts = [
            ("[].card", "Некоректна картка"),
            ("[].a", "Некоректне парне число"),
        ];
        let errors = with_texts(
            errors_of::<Vec<CardRow>>(&json!([{"card": "x", "a": 3}, {"card": 4, "a": 5}]), "rows"),
            "rows",
            &texts,
        );
        let got: Vec<(&str, &str)> = errors
            .iter()
            .map(|e| (e.field.as_str(), e.message.as_str()))
            .collect();
        assert_eq!(
            got,
            vec![
                ("rows[0].card", "Некоректна картка"),
                ("rows[1].a", "Некоректне парне число")
            ],
            "{errors:#?}"
        );
        let errors = with_texts(errors_of::<Context>(&json!({}), "c"), "c", &[("form", "x")]);
        assert_eq!(errors[0].message, "Не заповнено поле «c.form»");
        assert_eq!(
            relative_field("draft.modules.vatx", "draft.modules.vat"),
            None
        );
        assert_eq!(
            relative_field("a.b[12].c[3]", "a").as_deref(),
            Some("b[].c[]")
        );
    }

    /// An optional value outside a closed set, at a field with a user-facing text, gets the text
    /// followed by the values with their labels, not the JSON path or `null`.
    #[test]
    fn a_text_names_a_value_outside_the_set_with_the_labels_of_the_values() {
        #[derive(serde::Deserialize, schemars::JsonSchema)]
        #[serde(deny_unknown_fields)]
        #[expect(dead_code, reason = "read by its errors only")]
        struct Month {
            #[serde(default)]
            exempt: Option<Exempt>,
        }
        #[derive(serde::Deserialize)]
        enum Exempt {
            #[serde(rename = "NONE")]
            None,
            #[serde(rename = "WAR")]
            War,
        }
        impl schemars::JsonSchema for Exempt {
            fn inline_schema() -> bool {
                true
            }
            fn schema_name() -> std::borrow::Cow<'static, str> {
                "Exempt".into()
            }
            fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
                schemars::json_schema!({"type": "string", "title": "Звільнення",
                    "enum": ["NONE", "WAR"], "x-enumLabels": {"NONE": "Немає", "WAR": "Військова служба"}})
            }
        }
        let bad = json!([{"exempt": "FOO"}]);
        let plain = errors_of::<Vec<Month>>(&bad, "m");
        assert_eq!(
            plain[0].message,
            "Звільнення: значення «FOO» не підходить. Допустимі значення: NONE — Немає; WAR — Військова служба",
            "{plain:#?}"
        );
        let texted = with_texts(plain, "m", &[("[].exempt", "Невідомий вид звільнення")]);
        assert_eq!(texted[0].field, "m[0].exempt");
        assert_eq!(
            texted[0].message,
            "Невідомий вид звільнення. Допустимі значення: NONE — Немає; WAR — Військова служба"
        );
        assert_eq!(texted[0].code.as_deref(), Some(NOT_ALLOWED_VALUE));
    }

    /// A text key names a field of the type: a property, a list item (`[]`), or a path through them
    /// and through an optional value; a typo, a field of another level or a step into a scalar is
    /// detected.
    #[test]
    fn a_key_of_the_texts_that_names_no_field_is_found() {
        #[derive(serde::Deserialize, schemars::JsonSchema)]
        #[serde(rename_all = "camelCase")]
        #[expect(dead_code, reason = "read by its errors only")]
        struct Part {
            registration_date: Option<String>,
            opening: Option<Opening>,
            cards: Vec<Line>,
        }
        #[derive(serde::Deserialize, schemars::JsonSchema)]
        #[serde(rename_all = "camelCase")]
        #[expect(dead_code, reason = "read by its errors only")]
        struct Opening {
            quarters: Vec<Quarter>,
            single_tax: Option<u32>,
        }
        #[derive(serde::Deserialize, schemars::JsonSchema)]
        #[expect(dead_code, reason = "read by its errors only")]
        struct Line {
            card: Option<String>,
            a: Option<u32>,
        }
        #[derive(serde::Deserialize, schemars::JsonSchema)]
        #[serde(rename_all = "camelCase")]
        #[expect(dead_code, reason = "read by its errors only")]
        struct Quarter {
            income_excess: Option<u32>,
        }
        let root = crate::param_schema_of::<Part>();
        let texts = [
            ("registrationDate", "a"),
            ("opening.singleTax", "b"),
            ("opening.quarters[].incomeExcess", "c"),
            ("cards[].card", "d"),
            // misprints
            ("registrationdate", "e"),
            ("opening.quarter[].incomeExcess", "f"),
            ("singleTax", "g"),
            ("registrationDate.day", "h"),
            ("opening.quarters.incomeExcess", "i"),
        ];
        assert_eq!(
            texts_off_schema(&root, &texts),
            vec![
                "registrationdate",
                "opening.quarter[].incomeExcess",
                "singleTax",
                "registrationDate.day",
                "opening.quarters.incomeExcess"
            ],
            "{root:#}"
        );
        // A list as the type (`[].asset`).
        let rows = crate::param_schema_of::<Vec<Line>>();
        assert_eq!(
            texts_off_schema(&rows, &[("[].card", "x"), ("[].a", "y"), ("[].cost", "z")]),
            vec!["[].cost"]
        );
    }
}
