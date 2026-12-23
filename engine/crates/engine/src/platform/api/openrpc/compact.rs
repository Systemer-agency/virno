//! The published form of the OpenRPC document, which `rpc.discover` returns and
//! `docs/api/openrpc.json` holds: the same content as [`super::document`], with each repeated
//! schema stored once.
//!
//! The bodies of documents, catalogs and reports repeat their fields (`org`, `number`, `version` of
//! every document, the VAT rate of every table of goods, the period of every report…), and some
//! methods share a whole result. [`compact`] moves such a schema into `components.schemas` under a
//! name with one of the [`PREFIXES`] and puts a `$ref` in each place:
//!
//! - a whole schema that occurs in two or more places: `field:<field>`, `param:<param>`,
//!   `result:<method>`, after the field (param, method) of those places: `field:<a>-or-<b>` when
//!   two fields share it, `…-etc` when more do; a bare type shared by fields with different names
//!   is named after itself (`type:Id-or-null`, `type:integer-int64`);
//! - the values of an enumeration with their labels (`type`, `enum`, `x-enumLabels`), shared by
//!   fields that differ in title or hint: `enum:<field>`; the field keeps its own keys and gets
//!   `allOf: [{$ref}]` (draft-07 ignores the siblings of a bare `$ref`, but not those of `allOf`).
//!
//! Only the places of schemas change (`properties`, `items`, `anyOf`… of `components.schemas`, the
//! `schema` of a method's params and result). The Method Objects with their params, the `x-*`
//! extensions and the examples stay where they are, because the client reads `params[].x-livr` and
//! `params[].summary`. [`expand`] puts every shared schema back and returns the full document, key
//! for key and in the same order (the tests check this on the whole build).
//!
//! The `api.*` methods serve parts of the full document (`api.schema` and `api.method` include the
//! components a part refers to), so the shared names exist only here.

use crate::platform::api::openrpc::extensions::Ext;
use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};

use serde_json::{Map, Value, json};

/// The name prefixes of shared schemas; no component of the full document uses them.
pub const PREFIXES: [&str; 5] = ["field:", "enum:", "param:", "result:", "type:"];

/// The root extension that explains the shared schemas.
pub const NOTE_KEY: &str = Ext::SharedSchemas.key();

const NOTE: &str = "Схеми, що повторюються, записано один раз у components.schemas з префіксами field:, enum:, param:, result:, type: і замінено на $ref (enum: — через allOf поруч із власними title і description поля); після розгортання $ref — той самий документ, частини якого віддають api.method і api.schema (без того, що названо в x-unpublished).";

const REF: &str = "#/components/schemas/";

/// The keys of an enumeration that [`compact`] shares (`enum:`).
const ENUM_CORE: [&str; 3] = ["type", "enum", Ext::EnumLabels.key()];

/// A schema is shared only when that saves at least so many bytes.
const MIN_SAVING: usize = 48;

/// Rounds of [`compact`]: a shared schema can itself hold a schema that repeats elsewhere.
const MAX_ROUNDS: usize = 8;

/// Whether `name` is the name of a shared schema.
pub fn is_shared(name: &str) -> bool {
    PREFIXES.iter().any(|p| name.starts_with(p))
}

/// The published form of the full document `doc`.
pub fn compact(doc: &Value) -> Value {
    let mut out = doc.clone();
    let mut names = Names::of(&out);
    enums(&mut out, &mut names);
    for _ in 0..MAX_ROUNDS {
        if !round(&mut out, &mut names) {
            break;
        }
    }
    if names.created > 0
        && let Some(root) = out.as_object_mut()
    {
        root.insert(NOTE_KEY.into(), json!(NOTE));
    }
    out
}

/// Restores the full document from its published form: replaces every `$ref` to a shared schema
/// with that schema and removes the shared schemas, [`NOTE_KEY`] and
/// [`super::UNPUBLISHED_NOTE_KEY`]. What the published form leaves out
/// ([`super::published_content`]) does not come back.
pub fn expand(doc: &Value) -> Value {
    let mut out = doc.clone();
    let mut shared = Map::new();
    if let Some(root) = out.as_object_mut() {
        root.shift_remove(NOTE_KEY);
        root.shift_remove(super::UNPUBLISHED_NOTE_KEY);
    }
    if let Some(schemas) = out
        .pointer_mut("/components/schemas")
        .and_then(Value::as_object_mut)
    {
        let names: Vec<String> = schemas.keys().filter(|k| is_shared(k)).cloned().collect();
        for n in names {
            if let Some(s) = schemas.shift_remove(&n) {
                shared.insert(n, s);
            }
        }
    }
    each_root(&mut out, &mut |v| inline(v, Pos::Schema, &shared));
    out
}

/// Where a value is: a schema, a map of schemas (`properties`), a list of schemas (`anyOf`),
/// or anything else (`enum`, `x-*`, `default`…).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pos {
    Schema,
    Map,
    List,
    Other,
}

/// The position of the value of `key` in a schema object.
fn child(key: &str, value: &Value) -> Pos {
    match key {
        "properties" | "patternProperties" | "definitions" => Pos::Map,
        "allOf" | "anyOf" | "oneOf" => Pos::List,
        "items" if value.is_array() => Pos::List,
        "items"
        | "additionalProperties"
        | "additionalItems"
        | "contains"
        | "propertyNames"
        | "not"
        | "if"
        | "then"
        | "else" => Pos::Schema,
        _ => Pos::Other,
    }
}

/// Calls `f` on every root schema of the document: the components, and the `schema` of each
/// method's params and result.
fn each_root(doc: &mut Value, f: &mut dyn FnMut(&mut Value)) {
    if let Some(schemas) = doc
        .pointer_mut("/components/schemas")
        .and_then(Value::as_object_mut)
    {
        for s in schemas.values_mut() {
            f(s);
        }
    }
    if let Some(methods) = doc.get_mut("methods").and_then(Value::as_array_mut) {
        for m in methods {
            if let Some(params) = m.get_mut("params").and_then(Value::as_array_mut) {
                for p in params {
                    if let Some(s) = p.get_mut("schema") {
                        f(s);
                    }
                }
            }
            if let Some(s) = m.pointer_mut("/result/schema") {
                f(s);
            }
        }
    }
}

/// The schema `$ref` names when it is a bare reference to a shared schema.
fn shared_ref(v: &Value) -> Option<&str> {
    let m = v.as_object()?;
    if m.len() != 1 {
        return None;
    }
    let name = m.get("$ref")?.as_str()?.strip_prefix(REF)?;
    is_shared(name).then_some(name)
}

fn reference(name: &str) -> Value {
    json!({ "$ref": format!("{REF}{name}") })
}

/// Puts the shared schemas back into `v` (at `pos`), recursively.
fn inline(v: &mut Value, pos: Pos, shared: &Map<String, Value>) {
    match pos {
        Pos::Schema => {
            if let Some(body) = shared_ref(v).and_then(|n| shared.get(n)) {
                *v = body.clone();
                inline(v, Pos::Schema, shared);
                return;
            }
            let Some(m) = v.as_object_mut() else { return };
            merge_all_of(m, shared);
            for (k, c) in m.iter_mut() {
                let p = child(k, c);
                inline(c, p, shared);
            }
        }
        Pos::Map => {
            if let Some(m) = v.as_object_mut() {
                for c in m.values_mut() {
                    inline(c, Pos::Schema, shared);
                }
            }
        }
        Pos::List => {
            if let Some(a) = v.as_array_mut() {
                for c in a {
                    inline(c, Pos::Schema, shared);
                }
            }
        }
        Pos::Other => {}
    }
}

/// Turns a field's `allOf: [{$ref: enum:…}]` back into its own keys, where `allOf` was.
fn merge_all_of(m: &mut Map<String, Value>, shared: &Map<String, Value>) {
    let Some(list) = m.get("allOf").and_then(Value::as_array) else {
        return;
    };
    let bodies: Vec<Value> = list
        .iter()
        .filter_map(|e| shared_ref(e).and_then(|n| shared.get(n)).cloned())
        .collect();
    if bodies.is_empty() {
        return;
    }
    let rest: Vec<Value> = list
        .iter()
        .filter(|e| shared_ref(e).is_none())
        .cloned()
        .collect();
    let old = std::mem::take(m);
    for (k, v) in old {
        if k != "allOf" {
            m.insert(k, v);
            continue;
        }
        for b in &bodies {
            let mut b = b.clone();
            inline(&mut b, Pos::Schema, shared);
            if let Value::Object(b) = b {
                for (bk, bv) in b {
                    m.insert(bk, bv);
                }
            }
        }
        if !rest.is_empty() {
            m.insert(k, Value::Array(rest.clone()));
        }
    }
}

/// The names of the components: those of the document and the shared ones made so far.
struct Names {
    used: HashSet<String>,
    created: usize,
}

impl Names {
    fn of(doc: &Value) -> Names {
        let mut used = HashSet::new();
        if let Some(m) = doc
            .pointer("/components/schemas")
            .and_then(Value::as_object)
        {
            used.extend(m.keys().cloned());
        }
        Names { used, created: 0 }
    }

    /// `hint`, or `hint-2`, `hint-3`… when taken.
    fn fresh(&mut self, hint: &str) -> String {
        let mut name = hint.to_string();
        let mut i = 2_usize;
        while self.used.contains(&name) {
            name = format!("{hint}-{i}");
            i += 1;
        }
        self.used.insert(name.clone());
        self.created += 1;
        name
    }

    /// Adds a shared schema to the components.
    fn add(&mut self, doc: &mut Value, hint: &str, body: Value) -> String {
        let name = self.fresh(hint);
        if let Some(schemas) = doc
            .pointer_mut("/components/schemas")
            .and_then(Value::as_object_mut)
        {
            schemas.insert(name.clone(), body);
        }
        name
    }
}

/// The length of `v` as compact JSON.
fn len(v: &Value) -> usize {
    v.to_string().len()
}

/// What a schema place is called when it becomes shared: the field (or param, or method) it
/// belongs to, with `.item` for the rows of a list.
fn sanitize(name: &str) -> String {
    name.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-') {
                c
            } else {
                '_'
            }
        })
        .collect()
}

/// The JSON Pointer token of a key.
fn token(key: &str) -> String {
    key.replace('~', "~0").replace('/', "~1")
}

/// A place in the document whose schema may be shared.
struct Place {
    ptr: String,
    digest: u64,
    size: usize,
    /// The name it gets when shared, with its prefix.
    hint: String,
}

/// All schema places of the document, each with the digest and length of its compact JSON (computed
/// once, bottom-up).
fn places(doc: &Value) -> Vec<Place> {
    let mut out = Vec::new();
    if let Some(schemas) = doc
        .pointer("/components/schemas")
        .and_then(Value::as_object)
    {
        for (k, v) in schemas {
            let at = Walk {
                ptr: format!("/components/schemas/{}", token(k)),
                pos: Pos::Schema,
                hint: format!("field:{}", sanitize(k)),
                record: false,
            };
            digest(v, &at, &mut out);
        }
    }
    if let Some(methods) = doc.get("methods").and_then(Value::as_array) {
        for (i, m) in methods.iter().enumerate() {
            // A Method Object always has its name (the meta-schema requires it).
            let Some(method) = m.get("name").and_then(Value::as_str) else {
                continue;
            };
            if let Some(params) = m.get("params").and_then(Value::as_array) {
                for (j, p) in params.iter().enumerate() {
                    let (Some(s), Some(name)) =
                        (p.get("schema"), p.get("name").and_then(Value::as_str))
                    else {
                        continue;
                    };
                    let at = Walk {
                        ptr: format!("/methods/{i}/params/{j}/schema"),
                        pos: Pos::Schema,
                        hint: format!("param:{}", sanitize(name)),
                        record: true,
                    };
                    digest(s, &at, &mut out);
                }
            }
            if let Some(s) = m.pointer("/result/schema") {
                let at = Walk {
                    ptr: format!("/methods/{i}/result/schema"),
                    pos: Pos::Schema,
                    hint: format!("result:{}", sanitize(method)),
                    record: true,
                };
                digest(s, &at, &mut out);
            }
        }
    }
    out
}

/// Where [`digest`] is.
struct Walk {
    ptr: String,
    pos: Pos,
    hint: String,
    /// Whether this place may be shared (a root component may not: it is a component already).
    record: bool,
}

/// The digest and the compact length of `v`; the schema places inside go to `out`.
fn digest(v: &Value, at: &Walk, out: &mut Vec<Place>) -> (u64, usize) {
    let mut h = DefaultHasher::new();
    let size = match v {
        Value::Object(m) => {
            h.write_u8(b'{');
            let mut size = 2 + m.len().saturating_sub(1);
            for (k, c) in m {
                let pos = match at.pos {
                    Pos::Schema => child(k, c),
                    Pos::Map => Pos::Schema,
                    Pos::List | Pos::Other => Pos::Other,
                };
                let hint = match (at.pos, k.as_str()) {
                    (Pos::Map, _) => format!("field:{}", sanitize(k)),
                    (Pos::Schema, "items" | "properties" | "patternProperties" | "definitions") => {
                        if k == "items" {
                            format!("{}.item", at.hint)
                        } else {
                            at.hint.clone()
                        }
                    }
                    (Pos::Schema, _) => format!("{}.{}", at.hint, sanitize(k)),
                    _ => at.hint.clone(),
                };
                let sub = Walk {
                    ptr: format!("{}/{}", at.ptr, token(k)),
                    pos,
                    hint,
                    record: true,
                };
                let (d, s) = digest(c, &sub, out);
                k.hash(&mut h);
                h.write_u64(d);
                size += len(&Value::String(k.clone())) + 1 + s;
            }
            size
        }
        Value::Array(a) => {
            h.write_u8(b'[');
            let mut size = 2 + a.len().saturating_sub(1);
            for (i, c) in a.iter().enumerate() {
                let pos = match at.pos {
                    Pos::List => Pos::Schema,
                    Pos::Schema | Pos::Map | Pos::Other => Pos::Other,
                };
                let sub = Walk {
                    ptr: format!("{}/{i}", at.ptr),
                    pos,
                    hint: if at.pos == Pos::List {
                        format!("{}.{i}", at.hint)
                    } else {
                        at.hint.clone()
                    },
                    record: true,
                };
                let (d, s) = digest(c, &sub, out);
                h.write_u64(d);
                size += s;
            }
            size
        }
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => {
            let text = v.to_string();
            h.write_u8(b's');
            text.hash(&mut h);
            text.len()
        }
    };
    let d = h.finish();
    if at.record && at.pos == Pos::Schema && v.is_object() && v.get("$ref").is_none() {
        out.push(Place {
            ptr: at.ptr.clone(),
            digest: d,
            size,
            hint: at.hint.clone(),
        });
    }
    (d, size)
}

/// The bytes sharing a schema of `size` met `n` times saves.
fn saving(size: usize, n: usize, hint: &str) -> usize {
    let r = len(&reference(hint));
    let entry = len(&Value::String(hint.to_string())) + 2 + size;
    (n * size).saturating_sub(n * r + entry)
}

/// One round: shares the schemas that repeat whole. Returns `false` when nothing is left to share.
fn round(doc: &mut Value, names: &mut Names) -> bool {
    let all = places(doc);
    // Group equal schemas: first by digest and length, then by value.
    let mut groups: Vec<Vec<usize>> = Vec::new();
    let mut by_digest: HashMap<(u64, usize), Vec<usize>> = HashMap::new();
    for (i, p) in all.iter().enumerate() {
        let same = by_digest.entry((p.digest, p.size)).or_default();
        let found = same.iter().copied().find(|&g| {
            groups[g]
                .first()
                .is_some_and(|&f| doc.pointer(&all[f].ptr) == doc.pointer(&p.ptr))
        });
        match found {
            Some(g) => groups[g].push(i),
            None => {
                same.push(groups.len());
                groups.push(vec![i]);
            }
        }
    }
    let mut candidates: Vec<(usize, usize, &Vec<usize>)> = groups
        .iter()
        .filter(|g| g.len() > 1)
        .filter_map(|g| {
            let first = *g.first()?;
            let p = &all[first];
            Some((saving(p.size, g.len(), &p.hint), first, g))
        })
        .filter(|(s, _, _)| *s >= MIN_SAVING)
        .collect();
    candidates.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));

    // The chosen places and every place that contains one.
    let mut chosen: HashSet<&str> = HashSet::new();
    let mut holders: HashSet<&str> = HashSet::new();
    let mut plan: Vec<(String, Vec<&str>)> = Vec::new();
    let hint_of: HashMap<&str, &str> = all
        .iter()
        .map(|p| (p.ptr.as_str(), p.hint.as_str()))
        .collect();
    for (_, first, group) in candidates {
        let live: Vec<&str> = group
            .iter()
            .map(|&i| all[i].ptr.as_str())
            .filter(|p| !holders.contains(p) && !ancestors(p).any(|a| chosen.contains(a)))
            .collect();
        let p = &all[first];
        if live.len() < 2 || saving(p.size, live.len(), &p.hint) < MIN_SAVING {
            continue;
        }
        for &l in &live {
            chosen.insert(l);
            holders.extend(ancestors(l));
        }
        let hints: Vec<&str> = live
            .iter()
            .filter_map(|l| hint_of.get(l).copied())
            .collect();
        let body = doc.pointer(&p.ptr);
        plan.push((name_of(&hints, body), live));
    }
    if plan.is_empty() {
        return false;
    }
    for (hint, live) in plan {
        let Some(body) = live.first().and_then(|f| doc.pointer(f)).cloned() else {
            continue;
        };
        let name = names.add(doc, &hint, body);
        for l in live {
            if let Some(v) = doc.pointer_mut(l) {
                *v = reference(&name);
            }
        }
    }
    true
}

/// A hint without its prefix (`field:org` → `org`).
fn unprefixed(hint: &str) -> &str {
    match hint.split_once(':') {
        Some((_, rest)) => rest,
        None => hint,
    }
}

/// Names a shared schema from the hints of its places: the single hint if they agree; otherwise,
/// for a bare type, the type itself; otherwise the two most frequent hints (`field:dateTo-or-to`,
/// plus `…-etc` if there are more).
fn name_of(hints: &[&str], body: Option<&Value>) -> String {
    let mut counts: Vec<(&str, usize)> = Vec::new();
    for h in hints {
        match counts.iter_mut().find(|c| c.0 == *h) {
            Some(c) => c.1 += 1,
            None => counts.push((h, 1)),
        }
    }
    counts.sort_by_key(|c| std::cmp::Reverse(c.1));
    let mut names = counts.iter().map(|c| c.0);
    let (Some(first), second) = (names.next(), names.next()) else {
        return "field:schema".into();
    };
    let Some(second) = second else {
        return first.to_string();
    };
    if let Some(t) = body.and_then(bare_type) {
        return format!("type:{t}");
    }
    let (prefix, sep) = match first.split_once(':') {
        Some((p, _)) => (p, ":"),
        None => ("", ""),
    };
    let etc = if counts.len() > 2 { "-etc" } else { "" };
    format!(
        "{prefix}{sep}{}-or-{}{etc}",
        unprefixed(first),
        unprefixed(second)
    )
}

/// The name of a bare type: a nullable reference (`Id-or-null`) or `type` with its `format`
/// (`integer-int64`, `string-or-null`).
fn bare_type(v: &Value) -> Option<String> {
    let m = v.as_object()?;
    if m.len() == 1
        && let Some(list) = m
            .get("anyOf")
            .or_else(|| m.get("oneOf"))
            .and_then(Value::as_array)
        && let [a, b] = list.as_slice()
        && *b == json!({"type": "null"})
    {
        let target = a
            .as_object()
            .filter(|a| a.len() == 1)?
            .get("$ref")?
            .as_str()?;
        return Some(format!("{}-or-null", sanitize(target.strip_prefix(REF)?)));
    }
    if !m.keys().all(|k| k == "type" || k == "format") {
        return None;
    }
    let types: Vec<&str> = match m.get("type")? {
        Value::String(t) => vec![t.as_str()],
        Value::Array(a) => a.iter().filter_map(Value::as_str).collect(),
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::Object(_) => return None,
    };
    let mut name = types.join("-or-");
    if let Some(f) = m.get("format").and_then(Value::as_str) {
        name = format!("{name}-{}", sanitize(f));
    }
    Some(name)
}

/// The proper ancestors of a JSON Pointer and the pointer itself (`/a/b` → `/a/b`, `/a`).
fn ancestors(ptr: &str) -> impl Iterator<Item = &str> {
    std::iter::once(ptr).chain(
        ptr.match_indices('/')
            .filter(|(i, _)| *i > 0)
            .filter_map(|(i, _)| ptr.get(..i)),
    )
}

/// The enumerations with their labels that several fields share: `enum:<field>`.
fn enums(doc: &mut Value, names: &mut Names) {
    let mut found: Vec<(String, String)> = Vec::new();
    each_place(doc, &mut found);
    let mut groups: Vec<(Vec<String>, Value, Vec<String>)> = Vec::new();
    let mut index: HashMap<String, usize> = HashMap::new();
    for (ptr, hint) in found {
        let Some(core) = doc.pointer(&ptr).and_then(core_of) else {
            continue;
        };
        let key = core.to_string();
        match index.get(&key) {
            Some(&g) => {
                groups[g].0.push(hint);
                groups[g].2.push(ptr);
            }
            None => {
                index.insert(key, groups.len());
                groups.push((vec![hint], core, vec![ptr]));
            }
        }
    }
    for (hints, core, ptrs) in groups {
        if ptrs.len() < 2 {
            continue;
        }
        let fields: Vec<&str> = hints.iter().map(|h| unprefixed(h)).collect();
        let name = format!("enum:{}", name_of(&fields, None));
        let size = len(&core);
        // A field loses its core keys and gets `"allOf":[{"$ref":…}]`.
        let wrapper = len(&json!({"allOf": [reference(&name)]})) - 2;
        let n = ptrs.len();
        if (n * size).saturating_sub(n * wrapper + size + name.len() + 3) < MIN_SAVING {
            continue;
        }
        let name = names.add(doc, &name, core);
        for ptr in ptrs {
            if let Some(v) = doc.pointer_mut(&ptr) {
                share_core(v, &name);
            }
        }
    }
}

/// `type`, `enum` and `x-enumLabels` of a field with labelled values.
fn core_of(v: &Value) -> Option<Value> {
    let m = v.as_object()?;
    if !m.contains_key("enum")
        || !m.contains_key(Ext::EnumLabels.key())
        || m.contains_key("allOf")
        || m.contains_key("$ref")
    {
        return None;
    }
    // The core keys must be adjacent: [`expand`] puts them back where `allOf` is, so the field gets
    // its keys in the same order.
    let at: Vec<usize> = m
        .keys()
        .enumerate()
        .filter(|(_, k)| ENUM_CORE.contains(&k.as_str()))
        .map(|(i, _)| i)
        .collect();
    if at.windows(2).any(|w| w[1] != w[0] + 1) {
        return None;
    }
    let core: Map<String, Value> = m
        .iter()
        .filter(|(k, _)| ENUM_CORE.contains(&k.as_str()))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    Some(Value::Object(core))
}

/// Removes the field's core keys and puts `allOf: [{$ref}]` where the first of them was. A field
/// that consists of the core only becomes a bare `$ref`.
fn share_core(v: &mut Value, name: &str) {
    let Some(m) = v.as_object_mut() else { return };
    if m.keys().all(|k| ENUM_CORE.contains(&k.as_str())) {
        *v = reference(name);
        return;
    }
    let old = std::mem::take(m);
    let mut placed = false;
    for (k, val) in old {
        if ENUM_CORE.contains(&k.as_str()) {
            if !placed {
                m.insert("allOf".into(), json!([reference(name)]));
                placed = true;
            }
            continue;
        }
        m.insert(k, val);
    }
}

/// The document's schema places (pointer, name hint) that [`enums`] examines.
fn each_place(doc: &Value, out: &mut Vec<(String, String)>) {
    for p in places(doc) {
        out.push((p.ptr, p.hint));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc() -> Value {
        let rate = json!({"type": ["string", "null"], "enum": ["20", "7", null],
                          "x-enumLabels": {"20": "20 % — основна ставка ПДВ", "7": "7 % — пільгова ставка"}});
        let mut a = rate.clone();
        a["title"] = json!("Ставка ПДВ");
        let mut b = rate.clone();
        b["title"] = json!("Ставка ПДВ (заповнено програмою)");
        b["readOnly"] = json!(true);
        let org = json!({"anyOf": [{"$ref": "#/components/schemas/Id"}, {"type": "null"}],
                         "title": "Організація", "x-ref": {"kind": "CATALOG", "type": "organization"}});
        let row = json!({"type": "object", "properties": {"vatRate": a, "vatRateAuto": b,
                         "amount": {"type": "string", "title": "Сума без ПДВ, гривень"}}});
        json!({
            "openrpc": "1.4.1",
            "methods": [
                {"name": "x.get", "params": [{"name": "org", "schema": {"$ref": "#/components/schemas/Id"}}],
                 "result": {"name": "result", "schema": {"type": "object", "description": "Довгий опис результату, що повторюється", "properties": {"org": org}}}},
                {"name": "y.get", "params": [],
                 "result": {"name": "result", "schema": {"type": "object", "description": "Довгий опис результату, що повторюється", "properties": {"org": org}}}},
            ],
            "components": {"schemas": {
                "Id": {"type": "string", "format": "uuid"},
                "doc:a": {"type": "object", "properties": {"org": org, "goods": {"type": "array", "items": row}}},
                "doc:b": {"type": "object", "properties": {"org": org, "services": {"type": "array", "items": row}}},
                "doc:c": {"type": "object", "properties": {"org": org, "rate": rate}},
            }},
            "x-guides": [{"org": org}],
        })
    }

    #[test]
    fn the_published_form_is_smaller_and_expands_to_the_same_document() {
        let full = doc();
        let small = compact(&full);
        assert!(len(&small) < len(&full), "{}", len(&small));
        assert_eq!(expand(&small), full);
        // Key for key, in the same order.
        assert_eq!(expand(&small).to_string(), full.to_string());
        let schemas = small["components"]["schemas"].as_object().unwrap();
        assert!(schemas.keys().any(|k| k.starts_with("enum:")), "{small:#}");
        assert!(
            schemas.keys().any(|k| k.starts_with("result:")),
            "{small:#}"
        );
        assert_eq!(small[NOTE_KEY], json!(NOTE));
        // The extensions and the params stay as they are.
        assert_eq!(small["x-guides"], full["x-guides"]);
        assert_eq!(small["methods"][0]["params"], full["methods"][0]["params"]);
    }

    #[test]
    fn a_document_without_repeats_stays_as_it_is() {
        let full = json!({"openrpc": "1.4.1", "methods": [],
                          "components": {"schemas": {"Id": {"type": "string"}}}});
        assert_eq!(compact(&full), full);
        assert_eq!(expand(&full), full);
    }

    #[test]
    fn ancestors_of_a_pointer() {
        assert_eq!(
            ancestors("/a/b~1c/d").collect::<Vec<_>>(),
            ["/a/b~1c/d", "/a", "/a/b~1c"]
        );
    }
}
