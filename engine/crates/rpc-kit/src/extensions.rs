//! Registries of the `x-*` extensions of an OpenRPC document: the levels of the document, the
//! shapes of a value, the declaration of a key, and a walk of the document that finds a key that is
//! not registered, is at the wrong level or has the wrong shape. All documents the kit builds share
//! this mechanism: the program (`engine::platform::api::openrpc::extensions::Ext`) and the
//! assistant service (`assistant-app::extensions::ExtensionKey`) declare their own keys with it.
//!
//! The kit declares the keys it writes itself ([`Kit`]: `x-livr` of a param, `x-semantic` of a
//! field); the registry of a document repeats them with its readers, never with a different text.

use std::path::{Path, PathBuf};

use serde_json::Value;

/// Where in the document an extension appears.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Level {
    /// The document itself (its root).
    Document,
    /// A tag of `components.tags`: a module, a namespace, an area.
    Tag,
    /// A Method Object.
    Method,
    /// A Content Descriptor of a param.
    Param,
    /// The Content Descriptor of the result.
    Result,
    /// An Example Pairing (`examples` and an extension of the shape [`Shape::Examples`]), its
    /// params and result.
    Example,
    /// An Error Object of `components.errors`.
    Error,
    /// A JSON Schema: a component, the schema of a param or a result, the items of an array.
    Schema,
    /// The schema of one field of an object (`properties.<name>`) and its alternatives.
    Field,
}

impl Level {
    /// The Ukrainian name of the level.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Level::Document => "корінь",
            Level::Tag => "тег",
            Level::Method => "метод",
            Level::Param => "параметр",
            Level::Result => "результат",
            Level::Example => "приклад",
            Level::Error => "помилка",
            Level::Schema => "схема",
            Level::Field => "поле",
        }
    }
}

/// The codes of a closed set, each with a short Ukrainian explanation.
pub type Codes = fn() -> Vec<(&'static str, &'static str)>;

/// The shape of an extension's value.
#[derive(Debug, Clone, Copy)]
pub enum Shape {
    /// Only `true`: a flag that is present or absent.
    True,
    /// `true` or `false`.
    Bool,
    /// A text.
    Text,
    /// A number.
    Number,
    /// A code of a closed set.
    Code(Codes),
    /// A list of texts.
    Texts,
    /// A list of objects.
    List,
    /// A list of Example Pairings, walked like `examples`.
    Examples,
    /// An object.
    Object,
    /// A condition on form values: exactly one of `{field, in: [..]}`, `{field, notIn: [..]}`,
    /// `{and: [..]}`, `{or: [..]}` (the language of `engine::meta::Condition`).
    Condition,
    /// A LIVR rule: a string, a list or an object.
    Rule,
}

impl Shape {
    /// Whether `v` has the shape.
    #[must_use]
    pub fn fits(self, v: &Value) -> bool {
        match self {
            Shape::True => v == &Value::Bool(true),
            Shape::Bool => v.is_boolean(),
            Shape::Text => v.is_string(),
            Shape::Number => v.is_number(),
            Shape::Code(codes) => v
                .as_str()
                .is_some_and(|c| codes().iter().any(|(k, _)| *k == c)),
            Shape::Texts => v.as_array().is_some_and(|a| a.iter().all(Value::is_string)),
            Shape::List | Shape::Examples => v.is_array(),
            Shape::Object => v.is_object(),
            Shape::Condition => is_condition(v),
            Shape::Rule => v.is_string() || v.is_array() || v.is_object(),
        }
    }

    /// The Ukrainian name of the shape (the column «Значення» of a table).
    #[must_use]
    pub fn label(self) -> String {
        match self {
            Shape::True => "`true`".into(),
            Shape::Bool => "`true` / `false`".into(),
            Shape::Text => "текст".into(),
            Shape::Number => "число".into(),
            Shape::Code(codes) => codes()
                .iter()
                .map(|(c, _)| format!("`{c}`"))
                .collect::<Vec<_>>()
                .join(", "),
            Shape::Texts => "перелік текстів".into(),
            Shape::List => "список об'єктів".into(),
            Shape::Examples => "список прикладів".into(),
            Shape::Object => "об'єкт".into(),
            Shape::Condition => {
                "умова: `{field, in}`, `{field, notIn}`, `{and: […]}`, `{or: […]}`".into()
            }
            Shape::Rule => "правило LIVR".into(),
        }
    }
}

/// Exactly one form, a list of texts for `in` / `notIn`, a list of conditions for `and` / `or`.
fn is_condition(v: &Value) -> bool {
    let Some(o) = v.as_object() else {
        return false;
    };
    let texts = |x: &Value| {
        x.as_array()
            .is_some_and(|a| !a.is_empty() && a.iter().all(Value::is_string))
    };
    let conditions = |x: &Value| {
        x.as_array()
            .is_some_and(|a| !a.is_empty() && a.iter().all(is_condition))
    };
    let keys: Vec<&str> = o.keys().map(String::as_str).collect();
    match keys.as_slice() {
        ["field", "in"] | ["in", "field"] => o["field"].is_string() && texts(&o["in"]),
        ["field", "notIn"] | ["notIn", "field"] => o["field"].is_string() && texts(&o["notIn"]),
        ["and"] => conditions(&o["and"]),
        ["or"] => conditions(&o["or"]),
        _ => false,
    }
}

/// The declaration of one extension: its key, levels, shape and meaning.
#[derive(Debug, Clone, Copy)]
pub struct ExtensionKey {
    /// The key in the document: `x-` and camelCase.
    pub key: &'static str,
    /// The levels where it may appear.
    pub levels: &'static [Level],
    /// The shape of its value.
    pub shape: Shape,
    /// Its description, in Ukrainian.
    pub text: &'static str,
}

/// A declaration (for the rows of a registry: `key("x-effect", METHOD, Shape::Code(..), "…")`).
#[must_use]
pub const fn key(
    key: &'static str,
    levels: &'static [Level],
    shape: Shape,
    text: &'static str,
) -> ExtensionKey {
    ExtensionKey {
        key,
        levels,
        shape,
        text,
    }
}

/// The keys the kit writes itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kit {
    /// The LIVR rule of a param (`openrpc::document`, `rules`) and, at the root, the version and
    /// the names of the rules.
    Livr,
    /// What a text is (`schema.rs`, the rule `iban`).
    Semantic,
}

impl Kit {
    /// Every key of the kit.
    pub const ALL: &'static [Kit] = &[Kit::Livr, Kit::Semantic];

    /// The declaration.
    #[must_use]
    pub const fn def(self) -> ExtensionKey {
        match self {
            Kit::Livr => key(
                "x-livr",
                &[Level::Document, Level::Param],
                Shape::Rule,
                "Правила перевірки параметрів LIVR: у корені опису — версія й назви правил, у параметрі — його правило",
            ),
            Kit::Semantic => key(
                "x-semantic",
                &[Level::Schema, Level::Field],
                Shape::Text,
                "Що це за текст: IBAN, ЄДРПОУ, код валюти…",
            ),
        }
    }

    /// The key in the document.
    #[must_use]
    pub const fn key(self) -> &'static str {
        self.def().key
    }
}

/// What is wrong with the declarations of a registry: a key declared twice, a key that is not
/// `x-` and camelCase (`x-requestId`, not `x-request-id`), no level, no text.
#[must_use]
pub fn declaration_problems(keys: &[ExtensionKey]) -> Vec<String> {
    let mut out = Vec::new();
    for (i, k) in keys.iter().enumerate() {
        if keys[..i].iter().any(|o| o.key == k.key) {
            out.push(format!("{}: оголошено двічі", k.key));
        }
        let camel = k.key.strip_prefix("x-").is_some_and(|name| {
            name.chars().next().is_some_and(|c| c.is_ascii_lowercase())
                && name.chars().all(|c| c.is_ascii_alphanumeric())
        });
        if !camel {
            out.push(format!(
                "{}: ключ — `x-` і camelCase (`x-requestId`, не `x-request-id`)",
                k.key
            ));
        }
        if k.levels.is_empty() {
            out.push(format!("{}: без рівня", k.key));
        }
        if k.text.is_empty() {
            out.push(format!("{}: без пояснення", k.key));
        }
    }
    out
}

/// Everything in `doc` that breaks a registry (`of_key`; `registry` names its file in the message):
/// an unregistered key, a key at the wrong level, a value of the wrong shape. The values of the
/// extensions themselves and the data of the examples are not walked: they are payload, not part of
/// the document.
#[must_use]
pub fn problems(
    doc: &Value,
    of_key: &dyn Fn(&str) -> Option<ExtensionKey>,
    registry: &str,
) -> Vec<String> {
    let mut out = Vec::new();
    Walk { of_key, registry }.visit(doc, Level::Document, "", &mut out);
    out
}

struct Walk<'a> {
    of_key: &'a dyn Fn(&str) -> Option<ExtensionKey>,
    registry: &'a str,
}

impl Walk<'_> {
    fn each(&self, v: &Value, level: Level, path: &str, out: &mut Vec<String>) {
        match v {
            Value::Array(a) => {
                for (i, x) in a.iter().enumerate() {
                    self.visit(x, level, &format!("{path}/{i}"), out);
                }
            }
            Value::Object(m) => {
                for (k, x) in m {
                    self.visit(x, level, &format!("{path}/{k}"), out);
                }
            }
            Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => {}
        }
    }

    fn visit(&self, node: &Value, level: Level, path: &str, out: &mut Vec<String>) {
        let Some(o) = node.as_object() else {
            return;
        };
        for (k, v) in o {
            let here = format!("{path}/{k}");
            if k.starts_with("x-") {
                // The examples in errors are Example Pairings, like `examples`.
                if let Some(Shape::Examples) = self.check(k, v, level, &here, out) {
                    self.each(v, Level::Example, &here, out);
                }
                continue;
            }
            match (level, k.as_str()) {
                (Level::Document, "methods") => {
                    for (i, m) in v.as_array().into_iter().flatten().enumerate() {
                        // The path names the method; a method without a name is a defect of the
                        // document itself, reported, and its extensions are still checked.
                        let here = match m["name"].as_str() {
                            Some(name) => format!("/methods/{name}"),
                            None => {
                                out.push(format!("/methods/{i}: a method without `name`"));
                                format!("/methods/{i}")
                            }
                        };
                        self.visit(m, Level::Method, &here, out);
                    }
                }
                (Level::Document, "components") => {
                    for (kind, into) in [
                        ("schemas", Level::Schema),
                        ("tags", Level::Tag),
                        ("errors", Level::Error),
                        ("contentDescriptors", Level::Param),
                    ] {
                        for (name, x) in v[kind].as_object().into_iter().flatten() {
                            // A field schema a compact document shares (`field:<name>`) is still
                            // the schema of a field.
                            let into = if into == Level::Schema && name.starts_with("field:") {
                                Level::Field
                            } else {
                                into
                            };
                            self.visit(x, into, &format!("{here}/{kind}/{name}"), out);
                        }
                    }
                }
                (Level::Method, "params") => self.each(v, Level::Param, &here, out),
                (Level::Method, "result") => self.visit(v, Level::Result, &here, out),
                (Level::Method, "examples") => self.each(v, Level::Example, &here, out),
                (Level::Param | Level::Result, "schema") => {
                    self.visit(v, Level::Schema, &here, out);
                }
                (Level::Example, "params") => self.each(v, Level::Example, &here, out),
                (Level::Example, "result") => self.visit(v, Level::Example, &here, out),
                (Level::Schema | Level::Field, "properties" | "patternProperties") => {
                    self.each(v, Level::Field, &here, out);
                }
                (Level::Schema | Level::Field, "items" | "additionalProperties" | "contains") => {
                    match v {
                        Value::Array(_) => self.each(v, Level::Schema, &here, out),
                        Value::Object(_)
                        | Value::Null
                        | Value::Bool(_)
                        | Value::Number(_)
                        | Value::String(_) => self.visit(v, Level::Schema, &here, out),
                    }
                }
                (Level::Schema | Level::Field, "prefixItems" | "$defs" | "definitions") => {
                    self.each(v, Level::Schema, &here, out);
                }
                // An alternative of a schema describes the same value, so it has the parent's
                // level.
                (Level::Schema | Level::Field, "anyOf" | "oneOf" | "allOf") => {
                    self.each(v, level, &here, out);
                }
                (Level::Schema | Level::Field, "not" | "if" | "then" | "else") => {
                    self.visit(v, level, &here, out);
                }
                _ => {}
            }
        }
    }

    /// Checks one key; its shape when it is registered.
    fn check(
        &self,
        key: &str,
        v: &Value,
        level: Level,
        path: &str,
        out: &mut Vec<String>,
    ) -> Option<Shape> {
        let Some(def) = (self.of_key)(key) else {
            out.push(format!(
                "{path}: розширення {key} не зареєстровано ({})",
                self.registry
            ));
            return None;
        };
        if !def.levels.contains(&level) {
            out.push(format!(
                "{path}: {key} на рівні «{}», а його рівні — {}",
                level.label(),
                levels_label(def.levels)
            ));
        }
        if !def.shape.fits(v) {
            let shown = v.to_string();
            let shown: String = shown.chars().take(80).collect();
            out.push(format!(
                "{path}: {key} = {shown}, а має бути {}",
                def.shape.label()
            ));
        }
        Some(def.shape)
    }
}

/// The levels in Ukrainian, joined.
#[must_use]
pub fn levels_label(levels: &[Level]) -> String {
    levels
        .iter()
        .map(|l| l.label())
        .collect::<Vec<_>>()
        .join(", ")
}

/// The header of a registry's table: «Розширення | Рівень | Значення | Що каже».
pub const TABLE_HEAD: &str = "| Розширення | Рівень | Значення | Що каже |\n|---|---|---|---|\n";

/// One row of a registry's table.
#[must_use]
pub fn table_row(k: &ExtensionKey) -> String {
    format!(
        "| `{}` | {} | {} | {} |\n",
        k.key,
        levels_label(k.levels),
        k.shape.label(),
        k.text
    )
}

/// The folders of `docs/` that hold records of a particular date (`history`, `qa` reports, package
/// `reports`, `adr`, `engine-requests`) or generated files (`api`, `accounting`): a retired name
/// stays in them. Everything else under `docs/`, and every `README.md` and `AGENTS.md` in the
/// repository, describes the current state.
const NOT_LIVING: &[&str] = &["history", "qa", "reports", "adr", "engine-requests"];
const GENERATED: &[&str] = &["api", "accounting"];
const NOT_SOURCES: &[&str] = &[
    "node_modules",
    "target",
    "build",
    "dist",
    ".dart_tool",
    ".git",
];

/// The documentation that describes the current state, for the check of retired names
/// ([`retired_problems`]): the `.md` files under `docs/` except records and generated files, and
/// every `README.md` and `AGENTS.md`. A file with a date in its name (`2026-11-13-…`) is a record
/// too.
#[must_use]
pub fn living_docs(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    walk_docs(root, root, &mut out);
    out.sort();
    out
}

fn walk_docs(root: &Path, dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let Ok(within) = dir.strip_prefix(root) else {
        return;
    };
    let rel: Vec<String> = within
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect();
    let in_docs = rel.first().is_some_and(|f| f == "docs");
    for e in entries.flatten() {
        let p = e.path();
        let name = e.file_name().to_string_lossy().into_owned();
        if p.is_dir() {
            let skip = name.starts_with('.')
                || NOT_SOURCES.contains(&name.as_str())
                || (in_docs && NOT_LIVING.contains(&name.as_str()))
                || (in_docs && rel.len() == 1 && GENERATED.contains(&name.as_str()));
            if !skip {
                walk_docs(root, &p, out);
            }
        } else if name.ends_with(".md")
            && (name == "README.md" || name == "AGENTS.md" || in_docs)
            && !dated(&name)
        {
            out.push(p);
        }
    }
}

/// Whether the name contains a date `YYYY-MM-DD`.
fn dated(name: &str) -> bool {
    let b = name.as_bytes();
    b.windows(10).any(|w| {
        w.iter().enumerate().all(|(i, c)| match i {
            4 | 7 => *c == b'-',
            _ => c.is_ascii_digit(),
        })
    })
}

/// Whether `old` appears in `line` as a whole key, not as part of a longer one (`x-confirm` is not
/// in `x-confirmText`, `x-request-id` is not in `x-request-id-required`).
fn names_key(line: &str, old: &str) -> bool {
    let part = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
    line.match_indices(old).any(|(i, _)| {
        let before = line.get(..i).and_then(|s| s.chars().next_back());
        let after = line.get(i + old.len()..).and_then(|s| s.chars().next());
        !before.is_some_and(part) && !after.is_some_and(part)
    })
}

/// Every place in `files` (paths from `root`) that names a retired key of `retired` (the old key
/// and what replaces it). Documentation and code that are read as current must not lead to a key
/// that the document no longer has; records keep it ([`living_docs`]).
#[must_use]
pub fn retired_problems(root: &Path, files: &[PathBuf], retired: &[(&str, &str)]) -> Vec<String> {
    let mut out = Vec::new();
    for f in files {
        let Ok(text) = std::fs::read_to_string(f) else {
            continue;
        };
        let shown = match f.strip_prefix(root) {
            Ok(within) => within.display().to_string(),
            Err(_) => f.display().to_string(),
        };
        for (n, line) in text.lines().enumerate() {
            for (old, now) in retired {
                if names_key(line, old) {
                    out.push(format!(
                        "{shown}:{}: вилучена назва {old} — тепер {now}",
                        n + 1
                    ));
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn of_key(k: &str) -> Option<ExtensionKey> {
        Kit::ALL
            .iter()
            .map(|x| x.def())
            .find(|d| d.key == k)
            .or(match k {
                "x-when" => Some(key("x-when", &[Level::Field], Shape::Condition, "умова")),
                "x-errs" => Some(key("x-errs", &[Level::Method], Shape::Examples, "приклади")),
                _ => None,
            })
    }

    #[test]
    fn a_retired_name_in_the_living_docs_is_a_problem_in_a_record_it_stays() {
        let root = std::env::temp_dir().join(format!("rpc-kit-retired-{}", std::process::id()));
        // The paths are made of their segments: the tree is a temporary one, not the repository.
        let path = |segments: &[&str]| segments.iter().collect::<PathBuf>();
        let file = |segments: &[&str], text: &str| {
            let p = root.join(path(segments));
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, text).unwrap();
        };
        let api = ["docs", "dev", "api.md"];
        let readme = ["app", "README.md"];
        file(
            &api,
            "ключ `x-confirm`; `x-confirmText` — ні\n`x-request-id-required`\n",
        );
        file(
            &["docs", "dev", "qa", "2026-11-13-review.md"],
            "`x-confirm`\n",
        );
        file(&["docs", "dev", "batch-2026-11-22.md"], "`x-confirm`\n");
        file(&["docs", "api", "methods.md"], "`x-confirm`\n");
        file(&readme, "`x-confirm`\n");
        file(&["app", "notes.md"], "`x-confirm`\n");
        let docs = living_docs(&root);
        assert_eq!(docs, [root.join(path(&readme)), root.join(path(&api))]);
        let p = retired_problems(
            &root,
            &docs,
            &[
                ("x-confirm", "x-confirmText"),
                ("x-request-id", "x-requestId"),
            ],
        );
        std::fs::remove_dir_all(&root).unwrap();
        let at = |segments: &[&str]| {
            format!(
                "{}:1: вилучена назва x-confirm — тепер x-confirmText",
                path(segments).display()
            )
        };
        assert_eq!(p, [at(&readme), at(&api)]);
    }

    #[test]
    fn the_kit_declares_its_keys_well() {
        let keys: Vec<ExtensionKey> = Kit::ALL.iter().map(|k| k.def()).collect();
        assert!(declaration_problems(&keys).is_empty());
        let bad = [
            key("x-request-id", &[Level::Method], Shape::True, "так"),
            key("x-livr", &[], Shape::True, ""),
            key("x-livr", &[Level::Method], Shape::True, "так"),
        ];
        let p = declaration_problems(&bad);
        assert_eq!(p.len(), 4, "{p:#?}");
        assert!(p[0].contains("camelCase"), "{p:#?}");
    }

    #[test]
    fn a_key_off_the_registry_its_level_or_its_shape_is_a_problem() {
        let doc = json!({
            "x-livr": {"version": "2.5"},
            "x-whatever": 1,
            "methods": [{"name": "a.b", "x-livr": "string",
                "x-errs": [{"params": [{"name": "p", "value": 1, "x-when": {"field": "a", "in": ["1"]}}]}],
                "params": [{"name": "p", "x-livr": "string", "schema": {"type": "object",
                    "properties": {
                        "f": {"x-when": {"field": "kind", "values": ["A"]}},
                        "g": {"x-when": {"or": [{"field": "a", "notIn": [""]}]}}
                    }}}]}]
        });
        let p = problems(&doc, &of_key, "test.rs");
        assert_eq!(p.len(), 4, "{p:#?}");
        assert!(
            p.iter()
                .any(|x| x.contains("x-whatever не зареєстровано (test.rs)"))
        );
        assert!(
            p.iter()
                .any(|x| x.contains("/methods/a.b/x-livr: x-livr на рівні «метод»"))
        );
        // An example of the shape Examples is walked as an example: x-when is off its level there.
        assert!(
            p.iter()
                .any(|x| x.contains("/x-errs/0/params/0/x-when: x-when на рівні «приклад»"))
        );
        // The old shape of a condition is not a condition.
        assert!(
            p.iter().any(|x| x.contains("/f/x-when: x-when = ")),
            "{p:#?}"
        );
    }
}
