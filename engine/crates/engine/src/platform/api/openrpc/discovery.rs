//! The levels of progressive discovery: projections of the one
//! OpenRPC document ([`super::document`]), each small enough for the context of an LLM agent.

use crate::platform::api::openrpc::extensions::{Ext, PutExt};
use std::collections::BTreeSet;

use schemars::JsonSchema;
use serde::{Serialize, Serializer};
use serde_json::{Map, Value, json};

use super::bodies;
use super::words;
use super::{ApiDocument, Concept, Guide};
use crate::error::{Error, Result};
use kernel::count::len_u64;

/// `api.overview`: the first call of an agent (≤ 13,5 КБ: every text is one line).
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Overview {
    pub api_hash: String,
    pub system: SystemSummary,
    pub concepts: Vec<Concept>,
    pub conventions: Vec<Convention>,
    /// What to do on each error (the data schemas: `api.schema {ref: "error:<key>"}`).
    pub errors: Vec<ErrorHint>,
    /// The modules of this build (`api.module {code}`).
    pub modules: Vec<ModuleSummary>,
    /// The namespaces (prefixes of method names) of every module that has more than one: those
    /// of the engine (`doc`, `catalog`, `report`, `closing` …), the areas of modules (`hr`,
    /// `profitTax`), those of the server level (`auth`, `infobase` …) and the module's own prefix
    /// next to them (`payroll`, `server`): `api.module {code: "ns.<code>"}`.
    pub namespaces: Vec<NamespaceSummary>,
    pub start: Vec<String>,
    pub guides: Vec<GuideRef>,
    /// How many methods the counts of `modules` add up to and why it is not the whole document
    /// (api-gaps п. 5).
    pub methods: MethodCounts,
    /// What the root of the OpenRPC document has besides methods and schemas, by `api.schema`.
    pub references: Vec<ReferenceRef>,
    /// Who calls (a session or an agent token).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub access: Option<CallerAccess>,
}

// `api.overview.access`: the caller, its roles, the access of its token (none — a
// person's session), the key of the view (`ifNoneMatch: "<apiHash>+<accessHash>"`) and the sections
// of the menu it does not see. The comments are `//`: a doc comment would go into `rpc.discover`.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CallerAccess {
    pub user: CallerUser,
    pub roles: Vec<CallerRole>,
    pub token: Option<String>,
    pub access_hash: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hidden_sections: Vec<String>,
}

// A user of `api.overview.access`.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct CallerUser {
    pub id: String,
    pub name: String,
}

// A role of `api.overview.access`.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct CallerRole {
    pub code: String,
    pub label: String,
}

/// The methods of the build (`api.overview.methods`).
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct MethodCounts {
    /// Every method of `rpc.discover` (this server mode included).
    pub total: u64,
    /// `x-audience: PUBLIC` — the sum of `modules[].methods` and of the methods of the namespaces
    /// with a level of their own (`api.module` of their module names them in `namespaces` with
    /// `level`).
    pub public: u64,
    /// `x-audience: CLIENT` — the plumbing of the interface, named in `api.module …
    /// clientMethods`, described by `api.method`.
    pub client: u64,
    pub text: String,
}

/// A part of the document by `api.schema {ref}` (`livr`).
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct ReferenceRef {
    #[serde(rename = "ref")]
    pub reference: String,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SystemSummary {
    pub name: String,
    pub summary: String,
    pub version: String,
    pub openrpc: String,
    pub transport: Transport,
}

#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct Transport {
    pub http: String,
    pub auth: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct Convention {
    pub code: String,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct ErrorHint {
    pub code: i64,
    /// The key of the case (`components.errors`, `api.schema {ref: "error:<key>"}`).
    pub key: String,
    pub next: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct ModuleSummary {
    pub code: String,
    /// The short name (`ПДВ`).
    pub label: String,
    pub summary: String,
    /// Public methods of the module: as many as `api.module {code}` lists (without those of its
    /// namespaces with their own level, `namespaces` here).
    pub methods: u64,
}

/// A namespace in one line (`api.overview.namespaces`).
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct NamespaceSummary {
    /// The prefix of the names. `api.module {code: "ns.<code>"}` — the namespace alone; the bare
    /// code is the module when a module has it (`closing`, `payroll`, `server`), else the
    /// namespace too.
    pub code: String,
    pub label: String,
    /// The module that owns most of its methods.
    pub module: String,
    pub methods: u64,
}

/// A recipe named by `api.overview`.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GuideRef {
    pub topic: String,
    pub label: String,
    /// The recipe only reads ([`reads_only`]): a read-only token runs it whole.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub read_only: bool,
}

fn text(v: &Value) -> String {
    // saturate: the API document is generated by the platform: a key it lacks reads empty
    v.as_str().unwrap_or_default().to_string()
}

fn uint(v: &Value) -> u64 {
    // saturate: the API document is generated by the platform: a key it lacks reads 0
    v.as_u64().unwrap_or(0)
}

fn root<'a>(doc: &'a ApiDocument, key: &str) -> &'a [Value] {
    // saturate: the platform generates the API document, so a key it lacks has no entries
    doc.openrpc[key].as_array().map_or(&[], Vec::as_slice)
}

/// `api.overview`.
pub fn overview(doc: &ApiDocument) -> Overview {
    let d = &doc.openrpc;
    let title = text(&d["info"]["title"]);
    // saturate: a title without « — » is the name itself
    let name = title.split(" — ").next().unwrap_or(&title).to_string();
    let summary = text(&d["info"]["description"])
        .split("\n\n")
        .next()
        // saturate: a description without paragraphs is empty
        .unwrap_or_default()
        .to_string();
    Overview {
        api_hash: doc.hash.clone(),
        system: SystemSummary {
            name,
            summary,
            version: text(&d["info"]["version"]),
            openrpc: text(&d["openrpc"]),
            transport: Transport {
                http: "POST /rpc".into(),
                auth: "Authorization: Bearer <token> (як увійти — підказка помилки 1007); без входу — api.*, rpc.discover, meta.*, system.info.get".into(),
            },
        },
        concepts: root(doc, Ext::Concepts.key())
            .iter()
            // saturate: an entry of concepts the platform wrote is always of its type; one that is not is skipped
            .filter_map(|c| serde_json::from_value(c.clone()).ok())
            .collect(),
        // The model of a method (the entries named by an extension, `x-kind` … `x-blocksOthers`,
        // with their codes) is explained in `rpc.discover` only: the overview — the first read of
        // every agent — would carry ≈ 1,1 КБ of the names of extensions without their codes; its
        // line `effects` says what they mean for a call and where the codes are.
        conventions: root(doc, Ext::Conventions.key())
            .iter()
            .filter(|c| !text(&c["code"]).starts_with("x-"))
            .map(|c| Convention {
                code: text(&c["code"]),
                text: text(&c["text"]),
            })
            .collect(),
        errors: d[Ext::Errors.key()]
            .as_object()
            .map(|m| {
                m.iter()
                    .map(|(key, h)| ErrorHint {
                        // saturate: the API document is generated by the platform: an error hint without a code reads 0
                        code: h["code"].as_i64().unwrap_or(0),
                        key: key.clone(),
                        next: text(&h["next"]),
                    })
                    .collect()
            })
            // saturate: the API document is generated by the platform: no error hints — none
            .unwrap_or_default(),
        modules: root(doc, Ext::Modules.key())
            .iter()
            .map(|m| ModuleSummary {
                code: text(&m["code"]),
                label: text(&m["label"]),
                summary: text(&m["summary"]),
                // As many as `api.module {code}` lists: the methods of a namespace with its own
                // level are the namespace's (`namespaces`, `api.module {code: "ns.<code>"}`).
                methods: uint(&m["methods"]).saturating_sub(apart_count(doc, &m["code"])),
            })
            .collect(),
        // Every namespace but the only one of its module (`vat.*` of `vat`: the module stands for
        // it), so that each is reachable from here (api-gaps п. 4).
        namespaces: root(doc, Ext::Namespaces.key())
            .iter()
            .filter(|n| !is_sole_prefix(doc, n))
            .map(|n| {
                let prefix = text(&n["code"]);
                NamespaceSummary {
                    // saturate: a namespace without a label is shown by its code
                    label: n["label"].as_str().unwrap_or(&prefix).to_string(),
                    module: main_owner(doc, &prefix),
                    methods: uint(&n["methods"]),
                    code: prefix,
                }
            })
            .filter(|n| n.methods > 0)
            .collect(),
        start: vec![
            "api.guide — усі рецепти типових завдань (readOnly — лише читає); api.guide {topic} — кроки".into(),
            "api.search {query} — методи, документи, довідники, звіти".into(),
            "api.module {code} — модуль; {code: \"ns.<простір>\"} — простір з namespaces; api.method {name} — повна схема".into(),
            "api.schema {ref: \"doc:<type>\", purpose: \"POST\"} — поля документа".into(),
        ],
        guides: overview_guides(doc),
        methods: method_counts(doc),
        access: None,
        references: vec![
            ReferenceRef {
                reference: "livr".into(),
                label: "Власні правила LIVR (x-livr у параметрах): назви, коди помилок, опис".into(),
            },
        ],
    }
}

/// `api.overview.methods`.
fn method_counts(doc: &ApiDocument) -> MethodCounts {
    let all = methods(doc);
    let total = len_u64(all.len());
    let client = len_u64(
        all.iter()
            .filter(|m| m[Ext::Audience.key()] == "CLIENT")
            .count(),
    );
    method_counts_of(total, client)
}

/// `api.overview.methods` of `total` methods, `client` of them the plumbing of the interface.
pub(crate) fn method_counts_of(total: u64, client: u64) -> MethodCounts {
    let public = total.saturating_sub(client);
    MethodCounts {
        total,
        public,
        client,
        text: format!(
            "{} з {total}: ще {client} — службові методи інтерфейсу (x-audience CLIENT), їх називає api.module у clientMethods",
            kernel::words::counted(
                public,
                ["публічний метод", "публічні методи", "публічних методів"]
            )
        ),
    }
}

/// The only namespace of the one module that owns it (`vat.*` of `vat`): the module stands for
/// it. A module with several (`payroll`: `hr`, `payroll`; `server`) lists each.
fn is_sole_prefix(doc: &ApiDocument, n: &Value) -> bool {
    is_own_prefix(n)
        && root(doc, Ext::Modules.key())
            .iter()
            .find(|m| m["code"] == n["code"])
            .is_some_and(|m| m["prefixes"].as_array().is_some_and(|p| p.len() <= 1))
}

/// How many recipes that only read `api.overview` names first: the questions of an
/// accountant an agent answers with a read-only token — all 13 of the build (an agent that sees
/// the recipe of its question in the overview goes to it without a search; ≈ 0,7 КБ, the
/// overview ≈ 15,8 of 16 КБ).
pub const OVERVIEW_READ_GUIDES: usize = 13;

/// How many recipes that write `api.overview` names after them: the tasks of every day — the
/// first ones by `order`; `api.guide` lists all.
pub const OVERVIEW_DAILY_GUIDES: usize = 5;

/// The recipes of `api.overview`: those that only read first, then the tasks of every day, each
/// group in the order of `api.guide`.
fn overview_guides(doc: &ApiDocument) -> Vec<GuideRef> {
    overview_guides_of(doc, |_| true)
}

/// [`overview_guides`] among the recipes `keep` accepts (those the caller may run).
pub(crate) fn overview_guides_of(
    doc: &ApiDocument,
    keep: impl Fn(&Guide) -> bool,
) -> Vec<GuideRef> {
    let reading = reading_methods(doc);
    let (read, write): (Vec<Guide>, Vec<Guide>) = guides(doc)
        .into_iter()
        .filter(|g| keep(g))
        .partition(|g| reads_only_with(&reading, g));
    read.iter()
        .take(OVERVIEW_READ_GUIDES)
        .map(|g| (g, true))
        .chain(write.iter().take(OVERVIEW_DAILY_GUIDES).map(|g| (g, false)))
        .map(|(g, read_only)| GuideRef {
            topic: g.topic.clone(),
            label: g.label.clone(),
            read_only,
        })
        .collect()
}

/// The names of the methods that change nothing (`x-effect: NONE`).
fn reading_methods(doc: &ApiDocument) -> BTreeSet<&str> {
    methods(doc)
        .iter()
        .filter(|m| m[Ext::Effect.key()] == "NONE")
        .filter_map(|m| m["name"].as_str())
        .collect()
}

fn reads_only_with(reading: &BTreeSet<&str>, guide: &Guide) -> bool {
    guide
        .steps
        .iter()
        .all(|s| reading.contains(s.call.as_str()))
}

/// A recipe that only reads: every step calls a method with `x-effect: NONE`. Computed from the
/// effects of the methods of the build, never declared by the recipe, so it cannot disagree with
/// what the dispatcher lets a read-only token do (`platform::api::access`).
pub fn reads_only(doc: &ApiDocument, guide: &Guide) -> bool {
    reads_only_with(&reading_methods(doc), guide)
}

/// Whether a method is of a namespace with a level of its own (`ownLevel` of `x-namespaces`, the
/// registry `generate::namespace_own_level`): its module does not list it.
pub fn in_own_level(doc: &ApiDocument, method: &Value) -> bool {
    root(doc, Ext::Namespaces.key())
        .iter()
        .any(|n| n["ownLevel"] == true && n["code"] == method[Ext::Namespace.key()])
}

/// The public methods of module `code` that its namespaces with a level of their own list.
fn apart_count(doc: &ApiDocument, code: &Value) -> u64 {
    len_u64(
        methods(doc)
            .iter()
            .filter(|m| m[Ext::Module.key()] == *code && m[Ext::Audience.key()] != "CLIENT")
            .filter(|m| in_own_level(doc, m))
            .count(),
    )
}

/// A namespace that is the own prefix of the one module that owns it (`vat.*` of `vat`): the
/// module stands for it.
fn is_own_prefix(n: &Value) -> bool {
    n["modules"]
        .as_array()
        .is_some_and(|m| m.len() == 1 && m[0] == n["code"])
}

/// The module that owns most methods of a namespace.
fn main_owner(doc: &ApiDocument, namespace: &str) -> String {
    let mut counts: std::collections::BTreeMap<String, usize> = std::collections::BTreeMap::new();
    for m in methods(doc)
        .iter()
        .filter(|m| m[Ext::Namespace.key()] == namespace)
    {
        *counts.entry(text(&m[Ext::Module.key()])).or_default() += 1;
    }
    counts
        .into_iter()
        .max_by(|a, b| a.1.cmp(&b.1).then(b.0.cmp(&a.0)))
        .map(|(m, _)| m)
        // saturate: a namespace without methods has no main module
        .unwrap_or_default()
}

/// The label of a namespace (its code when it has none).
fn namespace_label(doc: &ApiDocument, code: &str) -> String {
    root(doc, Ext::Namespaces.key())
        .iter()
        .find(|n| n["code"] == code)
        .and_then(|n| n["label"].as_str())
        // saturate: a namespace without a label is shown by its code
        .unwrap_or(code)
        .to_string()
}

/// The nearest of `candidates` to `wanted` (for «not found» messages).
pub(crate) fn suggestions<'a>(
    wanted: &str,
    candidates: impl Iterator<Item = &'a str>,
) -> Vec<String> {
    // Unauthenticated input: no near matches for a name far longer than any code (the edit
    // distance is quadratic in the lengths); the use cases also limit inputs to 200 chars.
    if wanted.chars().count() > MAX_SUGGESTION_INPUT {
        return Vec::new();
    }
    let w = wanted.to_lowercase();
    let mut scored: Vec<(usize, &str)> = candidates
        .map(|c| {
            let lc = c.to_lowercase();
            let d = if lc.contains(&w) || w.contains(&lc) {
                0
            } else {
                distance(&w, &lc)
            };
            (d, c)
        })
        .collect();
    scored.sort();
    scored
        .into_iter()
        .filter(|(d, _)| *d <= w.chars().count().max(3) / 2 + 1)
        .take(5)
        .map(|(_, c)| c.to_string())
        .collect()
}

/// The longest name for which near matches are computed.
const MAX_SUGGESTION_INPUT: usize = 100;

/// Levenshtein distance.
fn distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut cur = vec![i + 1];
        for (j, cb) in b.iter().enumerate() {
            let cost = usize::from(ca != *cb);
            cur.push((prev[j] + cost).min(prev[j + 1] + 1).min(cur[j] + 1));
        }
        prev = cur;
    }
    prev[b.len()]
}

fn not_found(entity: &str, what: &str, id: &str, near: Vec<String>) -> Error {
    let hint = if near.is_empty() {
        "Перелік — api.overview або api.search {query}".to_string()
    } else {
        format!("Схожі: {}", near.join(", "))
    };
    Error::not_found(entity, id, format!("{what} «{id}» не знайдено. {hint}"))
}

/// The schema of `data` of the error `key` (`x-errors`).
fn error_data<'a>(doc: &'a ApiDocument, key: &str) -> Option<&'a Value> {
    doc.openrpc[Ext::Errors.key()].get(key).map(|e| &e["data"])
}

/// What to do on the error `key`: its code, `data.kind` and the next step (`x-errors`).
fn error_hint(doc: &ApiDocument, key: &str) -> Option<Value> {
    let e = doc.openrpc[Ext::Errors.key()].get(key)?;
    Some(json!({"code": e["code"], "kind": e["kind"], "next": e["next"]}))
}

fn methods(doc: &ApiDocument) -> &[Value] {
    root(doc, "methods")
}

/// A method in one line (`api.module`, `related`): its kind, and the effect only where the kind
/// does not say it — a query changes nothing, an administration the database as a whole (the test
/// of the method model holds both); the engine's 120 methods fit the budget so.
fn brief(m: &Value) -> Value {
    let mut b = json!({"name": m["name"], "summary": m["summary"], "kind": m[Ext::Kind.key()]});
    if m[Ext::Kind.key()] != "QUERY" && m[Ext::Kind.key()] != "ADMIN" {
        b["effect"] = m[Ext::Effect.key()].clone();
    }
    if m.get(Ext::ConfirmText.key()).is_some() {
        b["confirm"] = json!(true);
    }
    if m.get(Ext::Irreversible.key()).is_some() {
        b["irreversible"] = json!(true);
    }
    b
}

/// Every `#/components/<kind>/<name>` referenced from `v`, transitively through the
/// schemas; the bodies (`doc:`, `catalog:`, `report:`) are not followed — `api.schema` gives
/// them.
fn referenced(doc: &ApiDocument, v: &Value) -> Value {
    let comps = &doc.openrpc["components"];
    let mut schemas = Map::new();
    let mut errors = Map::new();
    let mut stack = vec![v.clone()];
    let mut seen = BTreeSet::new();
    while let Some(v) = stack.pop() {
        collect_refs(&v, &mut |r| {
            let Some(rest) = r.strip_prefix("#/components/") else {
                return;
            };
            let Some((kind, name)) = rest.split_once('/') else {
                return;
            };
            if !seen.insert(rest.to_string()) {
                return;
            }
            match kind {
                "schemas" if !name.contains(':') => {
                    if let Some(s) = comps["schemas"].get(name) {
                        let mut s = s.clone();
                        // The bodies by type are api.schema's: an envelope keeps only x-bodyRef.
                        if s.get(Ext::BodyRef.key()).is_some()
                            && let Some(m) = s.as_object_mut()
                        {
                            m.remove("allOf");
                        }
                        stack.push(s.clone());
                        schemas.insert(name.to_string(), s);
                    }
                }
                "errors" => {
                    if let Some(e) = comps["errors"].get(name) {
                        errors.insert(name.to_string(), e.clone());
                        if let Some(data) = error_data(doc, name) {
                            stack.push(data.clone());
                        }
                    }
                }
                _ => {}
            }
        });
    }
    json!({"schemas": schemas, "errors": errors})
}

fn collect_refs(v: &Value, f: &mut impl FnMut(&str)) {
    match v {
        Value::Object(m) => {
            for (k, child) in m {
                if k == "$ref"
                    && let Some(r) = child.as_str()
                {
                    f(r);
                } else {
                    collect_refs(child, f);
                }
            }
        }
        Value::Array(a) => a.iter().for_each(|c| collect_refs(c, f)),
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => {}
    }
}

/// The budget of an `api.module {detail: FULL}` answer (96 КБ + 256 Б).
///
/// A namespace keeps within it by compact schemas of its own (`ActionTarget`, the enumerations
/// `SignalCost`, `SignalSpan` without descriptions of their values) and by descriptions written
/// for the caller: what told the developer (a doctest, the derivations of `App::build`, the
/// longer part of the description of a field) is a `//` comment next to the code, a description
/// keeps one line for the caller, and the Method Objects of `FULL` do not say a thing twice
/// (`tags`, `x-livr` of the params, [`module`]). The budget grew once, by 256 Б, for the
/// measured growth of a legal surface, not verbosity: the print form `split_appendix`
/// «Розподіл рядків» on every type with split rows, the split params of `doc.*` and the notices
/// of the catalogue in the answers of `doc`.
pub const MODULE_FULL_BUDGET: usize = 96 * 1024 + 256;

/// What `api.module {code}` describes (the `kind` of its answer): a module, an area of a module
/// (`Manifest::area`) or a namespace of methods.
#[derive(Debug, Clone, Copy, PartialEq, Eq, crate::CodeEnum)]
pub enum ModuleKind {
    #[value(code = "MODULE")]
    Module,
    #[value(code = "AREA")]
    Area,
    #[value(code = "NAMESPACE")]
    Namespace,
}

/// The answer of `api.module {code, detail}`: a module, an area or a namespace (a prefix of names).
///
/// For a module code it lists the methods of the module (`x-module`), as many as
/// `api.overview.modules[].methods`. The methods of its namespaces that have a level of their own
/// are not among them: the module names such a namespace (`namespaces[].level`), and
/// `api.module {code: "ns.<code>"}` lists them. A code that is also a namespace of another owner
/// (`closing`: the module of the profit tax and the year-end documents, and `closing.*` of the
/// engine, the month and year closing) names that namespace in `alsoNamespace`; `ns.<code>` (the
/// tag of the namespace) asks for the namespace alone, so the counts of the overview and of this
/// page agree.
///
/// A module whose methods span several namespaces lists them (`namespaces`). Its `FULL` answer
/// carries the Method Objects when they fit [`MODULE_FULL_BUDGET`]. Otherwise (the engine, ≈ 100
/// methods) it says `fullByNamespace: true`, and the Method Objects come namespace by namespace:
/// `api.module {code: "<namespace>", detail: "FULL"}`.
pub fn module(doc: &ApiDocument, code: &str, full: bool) -> Result<Value> {
    let modules = root(doc, Ext::Modules.key());
    let (only_namespace, code) = match code.strip_prefix("ns.") {
        Some(c) => (true, c),
        None => (false, code),
    };
    let module = modules
        .iter()
        .find(|m| m["code"] == code)
        .filter(|_| !only_namespace);
    let namespace = root(doc, Ext::Namespaces.key())
        .iter()
        .find(|n| n["code"] == code);
    // An area of a module (`Manifest::area`): its methods and the objects placed in its section.
    let area_of = namespace.and_then(|n| n["areaOf"].as_str());
    let (kind, label, summary) = match (module, namespace) {
        (Some(m), _) => (ModuleKind::Module, text(&m["label"]), text(&m["summary"])),
        (None, Some(n)) if area_of.is_some() => {
            // saturate: guarded just above: area_of is Some on this arm
            let owner = area_of.unwrap_or_default();
            let owner_label = modules
                .iter()
                .find(|m| m["code"] == owner)
                .map(|m| text(&m["label"]))
                .unwrap_or_else(|| owner.to_string());
            // saturate: a namespace without a label is shown by its code
            let label = n["label"].as_str().unwrap_or(code).to_string();
            let summary = format!(
                "Область «{label}» модуля «{owner_label}» ({owner}): методи {code}.* і документи, довідники, звіти розділу «{label}»"
            );
            (ModuleKind::Area, label, summary)
        }
        (None, Some(n)) => (
            ModuleKind::Namespace,
            // saturate: a namespace without a label is shown by its code
            n["label"].as_str().unwrap_or(code).to_string(),
            format!(
                "Методи з назвами {code}.* (модуль {})",
                main_owner(doc, code)
            ),
        ),
        (None, None) => {
            let names = modules
                .iter()
                .chain(root(doc, Ext::Namespaces.key()))
                .filter_map(|m| m["code"].as_str());
            return Err(not_found(
                "apiModule",
                "Модуль",
                code,
                suggestions(code, names),
            ));
        }
    };
    let all: Vec<&Value> = methods(doc)
        .iter()
        .filter(|m| match module {
            Some(_) => m[Ext::Module.key()] == code,
            None => m[Ext::Namespace.key()] == code,
        })
        .collect();
    // The namespace of another owner with the module's code (`closing.*` of the engine).
    let also = namespace
        .filter(|_| module.is_some())
        .filter(|n| !n["modules"].as_array().is_some_and(|o| o.len() == 1 && o[0] == code))
        .map(|n| {
            json!({"code": code, "label": n["label"], "module": main_owner(doc, code), "methods": n["methods"]})
        });
    // The plumbing of the interface (`x-audience: CLIENT`) is named, not described.
    let (own, client): (Vec<&Value>, Vec<&Value>) = all
        .into_iter()
        .partition(|m| m[Ext::Audience.key()] != "CLIENT");
    // A namespace with a level of its own (`ownLevel` of `x-namespaces`, the registry
    // `generate::namespace_own_level`): the module names it with the level to read
    // (`level: "ns.<code>"`) and lists its methods and settings there, not here — the namespace of
    // a product area grows within its own budget, not within the module's.
    let apart: BTreeSet<&str> = match module {
        Some(_) => root(doc, Ext::Namespaces.key())
            .iter()
            .filter(|n| n["ownLevel"] == true)
            .filter_map(|n| n["code"].as_str())
            .collect(),
        None => BTreeSet::new(),
    };
    let is_apart = |m: &Value| {
        m[Ext::Namespace.key()]
            .as_str()
            .is_some_and(|ns| apart.contains(ns))
    };
    let listed: Vec<&Value> = own.iter().copied().filter(|m| !is_apart(m)).collect();
    let mut prefixes: std::collections::BTreeMap<String, u64> = std::collections::BTreeMap::new();
    for m in &own {
        *prefixes.entry(text(&m[Ext::Namespace.key()])).or_default() += 1;
    }
    let namespaces: Vec<Value> = if prefixes.len() > 1 || own.iter().any(|m| is_apart(m)) {
        prefixes
            .iter()
            .map(|(p, n)| {
                let mut ns = json!({"code": p, "label": namespace_label(doc, p), "methods": n});
                if apart.contains(p.as_str()) {
                    ns["level"] = json!(format!("ns.{p}"));
                }
                ns
            })
            .collect()
    } else {
        Vec::new()
    };
    let model = &doc.openrpc[Ext::Model.key()];
    // A setting `<space>.<name>` of a namespace with a level of its own goes with its methods.
    fn space_of(x: &Value) -> Option<&str> {
        x["code"]
            .as_str()
            .and_then(|c| c.split_once('.'))
            .map(|(s, _)| s)
    }
    let own_level = namespace.is_some_and(|n| n["ownLevel"] == true);
    let of_module = |key: &str| -> Vec<Value> {
        model[key]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter(|x| match kind {
                        // The module of the regulated reports serves every form of the build
                        // (`regforms.*` take the code of any): it lists them all, each with the
                        // module that registered it.
                        ModuleKind::Module => {
                            (x["module"] == code || (key == "regforms" && code == FORMS_MODULE))
                                && !(key == "settings"
                                    && space_of(x).is_some_and(|s| apart.contains(s)))
                        }
                        ModuleKind::Area => {
                            // saturate: a filter of an area without its module matches no module
                            x["module"] == area_of.unwrap_or_default() && x["area"] == code
                        }
                        ModuleKind::Namespace => {
                            own_level && key == "settings" && space_of(x) == Some(code)
                        }
                    })
                    .map(|x| {
                        let mut x = x.clone();
                        if let Some(o) = x.as_object_mut() {
                            // The words of the search stay with the search (api.search).
                            o.remove("keywords");
                            // An object of the answer's own module says nothing new by its module
                            // (a processor is always the module's own); a form of another module in
                            // the answer of the regulated reports keeps it.
                            if key == "processors" || o.get("module").is_some_and(|m| m == code) {
                                o.remove("module");
                            }
                            // A report names its required params (all of them, `?` — optional, in
                            // api.search and api.schema {ref: "report:…"}).
                            if key == "reports"
                                && let Some(p) = o
                                    .get("code")
                                    .and_then(Value::as_str)
                                    .and_then(|c| report_params(doc, c))
                            {
                                let required: Vec<String> =
                                    p.into_iter().filter(|p| !p.ends_with('?')).collect();
                                o.insert("required".into(), json!(required));
                            }
                        }
                        x
                    })
                    .collect()
            })
            // saturate: the platform generates the API document, so a key it lacks has no entries
            .unwrap_or_default()
    };
    // The recipes of the module and those that write through its methods.
    let reading = reading_methods(doc);
    let writes: BTreeSet<&str> = own
        .iter()
        .filter(|m| m[Ext::Effect.key()] != "NONE")
        .filter_map(|m| m["name"].as_str())
        .collect();
    let guides: Vec<Value> = root(doc, Ext::Guides.key())
        .iter()
        .filter(|g| {
            g["module"] == code
                || g["steps"].as_array().is_some_and(|steps| {
                    steps
                        .iter()
                        .any(|s| s["call"].as_str().is_some_and(|c| writes.contains(c)))
                })
        })
        // saturate: an entry of guides the platform wrote is always of its type; one that is not is skipped
        .filter_map(|g| serde_json::from_value::<Guide>(g.clone()).ok())
        .map(|g| json!({"topic": g.topic, "label": g.label, "readOnly": reads_only_with(&reading, &g)}))
        .collect();
    let mut out = json!({
        "apiHash": doc.hash,
        "code": code,
        "kind": kind.code(),
        "label": label,
        "summary": summary,
        "methods": listed.iter().map(|m| brief(m)).collect::<Vec<_>>(),
        "model": {
            "documentTypes": of_module("documentTypes"),
            "catalogTypes": of_module("catalogTypes"),
            "reports": of_module("reports"),
            "registers": of_module("registers"),
            "regforms": of_module("regforms"),
            "processors": of_module("processors"),
            "sections": sections_of(doc, kind, code),
            "settings": of_module("settings"),
        },
        "guides": guides,
        "next": "api.method {name} — повна схема з прикладами; api.schema {ref}: \"doc:<type>\" — тіло документа, \"report:<code>\" — параметри звіту, \"register:<code>\" — поля руху регістра",
    });
    if let Some(also) = also {
        out["alsoNamespace"] = also;
    }
    if !namespaces.is_empty() {
        out["namespaces"] = Value::Array(namespaces);
    }
    if !client.is_empty() {
        out["clientMethods"] = json!(client.iter().map(|m| &m["name"]).collect::<Vec<_>>());
    }
    if full {
        // The examples of the methods are a level deeper (api.method): with them a module would not
        // fit its budget.
        let objects: Vec<Value> = listed
            .iter()
            .map(|m| {
                let mut m = (*m).clone();
                if let Some(o) = m.as_object_mut() {
                    o.remove("examples");
                    o.remove(Ext::ErrorExamples.key());
                    o.remove(Ext::ExamplesFile.key());
                    // The access of the method is a level deeper too: `api.method` gives
                    // `x-access`, and what the caller may call `api.module` marks for the caller
                    // (`available`, `need`).
                    o.remove(Ext::Access.key());
                    o.remove(Ext::Agent.key());
                    o.remove(Ext::DryRun.key());
                    // What the page says twice: `tags` point to `components.tags`, which this
                    // answer does not carry, and name the module and the namespace `x-module` and
                    // `x-namespace` give; `x-livr` of a param is the rule its `schema` was built
                    // from — the client's validator reads it in `rpc.discover`, `api.method` gives
                    // both.
                    o.remove("tags");
                    if let Some(Value::Array(params)) = o.get_mut("params") {
                        for p in params.iter_mut().filter_map(Value::as_object_mut) {
                            p.remove(Ext::Livr.key());
                        }
                    }
                }
                m
            })
            .collect();
        let comps = referenced(doc, &Value::Array(objects.clone()));
        let mut with = out.clone();
        with["openrpc"] = json!({"methods": objects, "components": comps});
        if size_of(&with) <= MODULE_FULL_BUDGET || out.get("namespaces").is_none() {
            out = with;
        } else {
            out["fullByNamespace"] = json!(true);
            out["next"] = json!(format!(
                "Повний опис модуля більший за {} КБ: api.module {{code: \"ns.<простір з namespaces>\", detail: \"FULL\"}} — повні описи методів простору; api.method {{name}} — одного методу",
                MODULE_FULL_BUDGET / 1024
            ));
        }
    }
    Ok(out)
}

/// The module of the regulated reports (the crate `regforms`): `api.module {code: "regforms"}`
/// lists every form of the build, the modules that own them list their own.
const FORMS_MODULE: &str = "regforms";

/// The sections of the menu where a person finds a module (its objects or processors are placed
/// there, `x-model.sections`) or an area (its own section): `{code, label}` in the order of the
/// menu. A namespace has none.
fn sections_of(doc: &ApiDocument, kind: ModuleKind, code: &str) -> Vec<Value> {
    doc.openrpc[Ext::Model.key()]["sections"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|s| match kind {
            ModuleKind::Module => s["modules"]
                .as_array()
                .is_some_and(|m| m.iter().any(|m| m == code)),
            ModuleKind::Area => s["code"] == code,
            ModuleKind::Namespace => false,
        })
        .map(|s| json!({"code": s["code"], "label": s["label"]}))
        .collect()
}

/// Compact JSON size in bytes.
fn size_of(v: &Value) -> usize {
    // saturate: a value of JSON always serializes; the size bounds the answer only
    serde_json::to_vec(v).map_or(0, |b| b.len())
}

/// `api.method {name}`: the Method Object with the components it references and the methods of
/// the same entity.
pub fn method(doc: &ApiDocument, name: &str) -> Result<Value> {
    method_from(doc, name, None)
}

/// [`method`] with the embedded examples starting at `example_from` (`api.method {name,
/// exampleFrom}`): the examples the budget left out of the first answer. Without it (the usual
/// call) an answer whose one example does not fit [`METHOD_BUDGET`] gives none
/// (`examplesOmitted.next` — `exampleFrom: 0`); with it the first example is always given.
pub fn method_from(doc: &ApiDocument, name: &str, example_from: Option<usize>) -> Result<Value> {
    let keep_one = example_from.is_some();
    // saturate: no exampleFrom — the examples from the first
    let example_from = example_from.unwrap_or(0);
    let all = methods(doc);
    let Some(m) = all.iter().find(|m| m["name"] == name) else {
        let names = all.iter().filter_map(|m| m["name"].as_str());
        return Err(not_found(
            "apiMethod",
            "Метод",
            name,
            suggestions(name, names),
        ));
    };
    // The methods of the same entity first (`doc.post` → `doc.unpost`), then the rest of the
    // namespace (`auth.login` → `auth.user.list`, where its params come from)
    // saturate: a method name without a dot is its own entity.
    let entity = name.rsplit_once('.').map_or(name, |(e, _)| e);
    let entity_of = |o: &Value| {
        o["name"]
            .as_str()
            .and_then(|n| n.rsplit_once('.'))
            .map(|(e, _)| e.to_string())
    };
    let others = || all.iter().filter(|o| o["name"] != name);
    let related: Vec<Value> = others()
        .filter(|o| entity_of(o).as_deref() == Some(entity))
        .chain(others().filter(|o| {
            o[Ext::Namespace.key()] == m[Ext::Namespace.key()]
                && entity_of(o).as_deref() != Some(entity)
        }))
        .take(12)
        .map(brief)
        .collect();
    let mut comps = referenced(doc, m);
    if let Some(tags) = doc.openrpc["components"]["tags"].as_object() {
        let mut t = Map::new();
        collect_refs(&m["tags"], &mut |r| {
            if let Some(key) = r.strip_prefix("#/components/tags/")
                && let Some(tag) = tags.get(key)
            {
                t.insert(key.to_string(), tag.clone());
            }
        });
        comps["tags"] = Value::Object(t);
    }
    let hints: Map<String, Value> = comps["errors"]
        .as_object()
        .map(|e| {
            e.keys()
                .filter_map(|k| error_hint(doc, k).map(|h| (k.clone(), h)))
                .collect()
        })
        // saturate: the platform generates the API document, so a key it lacks has no entries
        .unwrap_or_default();
    let deferred = defer_schemas(m, &mut comps, METHOD_SCHEMAS_BUDGET);
    let refs = schema_refs(m, &comps);
    let mut m = (*m).clone();
    let counts = skip_examples(&mut m, example_from);
    let mut out = json!({
        "apiHash": doc.hash,
        "method": m,
        "components": comps,
        "errorHints": hints,
        "related": related,
    });
    if !deferred.is_empty() {
        out["deferredSchemas"] = json!(deferred);
    }
    if !refs.is_empty() {
        out["schemaRefs"] = json!(refs);
    }
    fit_examples(&mut out, name, keep_one);
    note_omitted(&mut out, name, example_from, counts);
    Ok(out)
}

/// The schemas the answer references but does not embed — the bodies by type
/// (`catalog:organization`), the shared types left out by the budget (`schema:FieldMeta`) — as
/// they are passed to `api.schema {ref}` (api-gaps п. 4).
fn schema_refs(root: &Value, comps: &Value) -> Vec<String> {
    let embedded = &comps["schemas"];
    let mut out = BTreeSet::new();
    let mut visit = |v: &Value| {
        collect_refs(v, &mut |r| {
            // `catalog:organization/properties/data` — a part of a component: the component
            if let Some(name) = r.strip_prefix("#/components/schemas/")
                && let Some(name) = name.split('/').next()
                && embedded.get(name).is_none()
            {
                out.insert(if name.contains(':') {
                    name.to_string()
                } else {
                    format!("schema:{name}")
                });
            }
        })
    };
    visit(root);
    visit(embedded);
    out.into_iter().collect()
}

/// Drops the first `from` examples (successful, then errors, counted together in that order);
/// returns how many of each the method has.
fn skip_examples(m: &mut Value, from: usize) -> (usize, usize) {
    // saturate: a method without examples has none to skip
    let n = |m: &Value, k: &str| m[k].as_array().map_or(0, Vec::len);
    let counts = (n(m, "examples"), n(m, Ext::ErrorExamples.key()));
    if from > 0
        && let Some(o) = m.as_object_mut()
    {
        let ok_skip = from.min(counts.0);
        let err_skip = from.saturating_sub(counts.0).min(counts.1);
        if let Some(Value::Array(a)) = o.get_mut("examples") {
            a.drain(..ok_skip);
        }
        if let Some(Value::Array(a)) = o.get_mut(Ext::ErrorExamples.key()) {
            a.drain(..err_skip);
        }
    }
    counts
}

/// `examplesOmitted`: what [`fit_examples`] (or `exampleFrom`) left out of the answer and the
/// call that gives the rest.
fn note_omitted(out: &mut Value, name: &str, from: usize, (ok, err): (usize, usize)) {
    // saturate: a method without examples has none to note
    let n = |k: &str| out["method"][k].as_array().map_or(0, Vec::len);
    let shown = (n("examples"), n(Ext::ErrorExamples.key()));
    let (ok_from, err_from) = (from.min(ok), from.saturating_sub(ok).min(err));
    let omitted_ok = ok - ok_from - shown.0;
    let omitted_err = err - err_from - shown.1;
    if omitted_ok + omitted_err == 0 {
        return;
    }
    // The successful examples left out come first in the order of exampleFrom.
    let next = if omitted_ok > 0 {
        ok_from + shown.0
    } else {
        ok + err_from + shown.1
    };
    out["examplesOmitted"] = json!({
        "examples": omitted_ok,
        "errorExamples": omitted_err,
        "next": format!("api.method {{name: \"{name}\", exampleFrom: {next}}}"),
    });
}

/// The schemas an `api.method` answer gives at most: the rest of a big result (the metadata of
/// the forms, `FieldMeta` with what it references) comes from `api.schema {ref: "schema:<Name>"}`.
pub const METHOD_SCHEMAS_BUDGET: usize = 12 * 1024;

/// The schemas an `api.schema` answer gives at most with the schema itself (the answer stays
/// within 32 КБ); the rest come from further `api.schema` calls.
pub const SCHEMA_COMPONENTS_BUDGET: usize = 20 * 1024;

/// Keeps the components of an `api.method` or `api.schema` response within `budget`: if the schemas
/// reachable from the root (the method or the schema) are too big, only those it references itself
/// stay. Returns the names of the others (`deferredSchemas`) for `api.schema`.
fn defer_schemas(root: &Value, comps: &mut Value, budget: usize) -> Vec<String> {
    if size_of(&comps["schemas"]) <= budget {
        return Vec::new();
    }
    let mut direct = BTreeSet::new();
    collect_refs(root, &mut |r| {
        if let Some(name) = r.strip_prefix("#/components/schemas/") {
            direct.insert(name.to_string());
        }
    });
    let Some(schemas) = comps["schemas"].as_object_mut() else {
        return Vec::new();
    };
    let deferred: Vec<String> = schemas
        .keys()
        .filter(|k| !direct.contains(*k))
        .cloned()
        .collect();
    for k in &deferred {
        schemas.remove(k);
    }
    deferred
}

/// Removes from `comps` the components that are parts of schema `name` (`<name>.<part>`: the
/// sections `Policy.closing`, `Policy.payroll` of `schema:Policy`) and returns their names
/// (`deferredSchemas`). The `api.schema` response for the whole keeps the references, and each part
/// is read with `api.schema schema:<name>.<part>` within the budget of one schema: the accounting
/// policy schema grows with every option of every module, but a part grows only with its own (the
/// budgets of `schema:Policy`).
fn split_parts(name: &str, comps: &mut Value) -> Vec<String> {
    let prefix = format!("{name}.");
    let Some(schemas) = comps["schemas"].as_object_mut() else {
        return Vec::new();
    };
    let parts: Vec<String> = schemas
        .keys()
        .filter(|k| k.starts_with(&prefix))
        .cloned()
        .collect();
    for k in &parts {
        schemas.remove(k);
    }
    parts
}

/// The space [`fit_examples`] leaves for `examplesOmitted` (its counts and the `next` call).
const OMITTED_NOTE: usize = 256;

/// The budget of an `api.method` answer (24 КБ).
pub const METHOD_BUDGET: usize = 24 * 1024;

/// Keeps an `api.method` response within [`METHOD_BUDGET`]: drops embedded examples from the end
/// (error examples first, then successful ones down to one) and points to the file that has them
/// all (`x-examplesFile`). Otherwise a big result schema plus three examples of a big result (the
/// profit tax return) would not fit. With `keep_one` (an explicit `exampleFrom`) one example stays
/// even over the budget. Without it the last one is dropped too if the response is still over (a
/// result schema of 20 КБ, `policy.set`), and `examplesOmitted.next` returns it.
fn fit_examples(out: &mut Value, name: &str, keep_one: bool) {
    if size_of(out) <= METHOD_BUDGET {
        return;
    }
    // The pointer to the file counts too, so it goes in first; also leave room for
    // `examplesOmitted` ([`note_omitted`]), added later.
    if let Some(o) = out["method"].as_object_mut() {
        o.put(
            Ext::ExamplesFile,
            Value::String(format!("{}/{name}.json", super::examples::DIR)),
        );
    }
    while size_of(out) + OMITTED_NOTE > METHOD_BUDGET {
        let m = &mut out["method"];
        // With `keep_one` one example always stays: a success or, past the successes
        // (`exampleFrom`), an error, so that each response in the `examplesOmitted.next` chain adds
        // one more
        // saturate: a method without examples has none.
        let successes = m["examples"].as_array().map_or(0, Vec::len);
        let errors = m
            .get_mut(Ext::ErrorExamples.key())
            .and_then(Value::as_array_mut);
        if let Some(e) = errors.filter(|e| e.len() > usize::from(keep_one && successes == 0)) {
            e.pop();
        } else if let Some(s) = m
            .get_mut("examples")
            .and_then(Value::as_array_mut)
            .filter(|s| s.len() > usize::from(keep_one))
        {
            s.pop();
        } else {
            break;
        }
    }
    if let Some(o) = out["method"].as_object_mut() {
        o.retain(|k, v| {
            k != Ext::ErrorExamples.key() || v.as_array().is_some_and(|a| !a.is_empty())
        });
    }
}

/// `api.schema {ref, purpose}`: `doc:<type>`, `catalog:<type>`, `report:<code>`,
/// `schema:<Name>`, `error:<KEY>`.
pub fn schema(doc: &ApiDocument, reference: &str, purpose: Option<&str>) -> Result<Value> {
    let comps = &doc.openrpc["components"];
    // A part of the document root that is not a schema.
    if reference == "livr" {
        return Ok(json!({
            "apiHash": doc.hash,
            "ref": reference,
            "title": "Правила LIVR параметрів (x-livr): стандартні й власні правила сервера",
            "livr": doc.openrpc[Ext::Livr.key()],
        }));
    }
    // saturate: a reference without a kind is a schema
    let (kind, name) = reference.split_once(':').unwrap_or(("schema", reference));
    let (key, schema) = match kind {
        "doc" | "catalog" | "report" | "regform" | "calcRule" | "register" => {
            (reference.to_string(), comps["schemas"].get(reference))
        }
        "schema" => (name.to_string(), comps["schemas"].get(name)),
        "error" => {
            let data = error_data(doc, name);
            let Some(r) = data.and_then(|d| d["$ref"].as_str()) else {
                let keys = doc.openrpc[Ext::Errors.key()]
                    .as_object()
                    .map(|m| m.keys().map(String::as_str).collect::<Vec<_>>())
                    // saturate: the platform generates the API document, so a key it lacks has no entries
                    .unwrap_or_default();
                return Err(not_found(
                    "apiSchema",
                    "Схему",
                    reference,
                    suggestions(name, keys.into_iter()),
                ));
            };
            // saturate: a reference without a slash names the target itself
            let target = r.rsplit('/').next().unwrap_or_default();
            let mut out = json!({
                "apiHash": doc.hash,
                "ref": reference,
                "error": comps["errors"][name],
                "hint": error_hint(doc, name),
                "schema": comps["schemas"][target],
            });
            out["components"] = referenced(doc, &out["schema"]);
            return Ok(out);
        }
        _ => (reference.to_string(), None),
    };
    let Some(schema) = schema else {
        let keys: Vec<String> = comps["schemas"]
            .as_object()
            .map(|m| {
                m.keys()
                    .filter(|k| match kind {
                        "doc" | "catalog" | "report" | "regform" | "calcRule" | "register" => {
                            k.starts_with(&format!("{kind}:"))
                        }
                        _ => !k.contains(':'),
                    })
                    .map(|k| {
                        if k.contains(':') {
                            k.clone()
                        } else {
                            format!("schema:{k}")
                        }
                    })
                    .collect()
            })
            // saturate: the platform generates the API document, so a key it lacks has no entries
            .unwrap_or_default();
        return Err(not_found(
            "apiSchema",
            "Схему",
            reference,
            suggestions(reference, keys.iter().map(String::as_str)),
        ));
    };
    let schema = match purpose {
        Some(p) => bodies::for_purpose(schema.clone(), p),
        None => schema.clone(),
    };
    // The methods that take the body, and the commands of a document.
    let related: Vec<Value> = match kind {
        "doc" => {
            let mut v: Vec<Value> = [
                "doc.new",
                "doc.recalculate",
                "doc.save",
                "doc.post",
                "doc.movements.get",
            ]
            .iter()
            .filter_map(|n| methods(doc).iter().find(|m| m["name"] == *n))
            .map(brief)
            .collect();
            if let Some(commands) = schema[Ext::Commands.key()].as_array() {
                for c in commands {
                    if let Some(m) = methods(doc).iter().find(|m| m["name"] == c["method"]) {
                        v.push(brief(m));
                    }
                }
            }
            v
        }
        "catalog" => ["catalog.list", "catalog.get", "catalog.new", "catalog.save"]
            .iter()
            .filter_map(|n| methods(doc).iter().find(|m| m["name"] == *n))
            .map(brief)
            .collect(),
        "register" => ["meta.registers", "doc.movements.get"]
            .iter()
            .filter_map(|n| methods(doc).iter().find(|m| m["name"] == *n))
            .map(brief)
            .collect(),
        "report" => ["report.run"]
            .iter()
            .filter_map(|n| methods(doc).iter().find(|m| m["name"] == *n))
            .map(brief)
            .collect(),
        // The methods a regulated report names (registered by its crate, `x-methods`) and those a
        // module's component names (a calculation rule of another edition's explanations names
        // where they are read).
        "regform" | "calcRule" => schema[Ext::Methods.key()]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|n| methods(doc).iter().find(|m| m["name"] == *n))
            .map(brief)
            .collect(),
        _ => Vec::new(),
    };
    let mut components = referenced(doc, &schema);
    // Parts of a schema split by its owner (`Policy.<section>` of `schema:Policy`) are each read
    // with their own `api.schema` call and never inlined, so a new option counts against the budget
    // of its part.
    let mut deferred = split_parts(&key, &mut components);
    deferred.extend(defer_schemas(
        &schema,
        &mut components,
        SCHEMA_COMPONENTS_BUDGET,
    ));
    let mut out = json!({
        "apiHash": doc.hash,
        "ref": reference,
        "key": key,
        "title": schema["title"],
        // A regulated report keeps its module inside `x-form`.
        "module": if schema[Ext::Module.key()].is_null() { schema[Ext::Form.key()]["module"].clone() } else { schema[Ext::Module.key()].clone() },
        "schema": schema,
        "components": components,
        "related": related,
    });
    if !deferred.is_empty() {
        out["deferredSchemas"] = json!(deferred);
    }
    Ok(out)
}

/// The kind of an `api.search` hit: a part of the API description (a method, a document or catalog
/// type, a report, a regulated form, a calculation rule, a recipe) or a screen
/// ([`crate::platform::api::target::screens`]: a section, a processor, a setting, a help page).
/// JSON carries its code; the `kinds` input of `api.search` is parsed into it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, crate::CodeEnum)]
pub enum SearchKind {
    #[value(code = "METHOD")]
    Method,
    #[value(code = "DOCUMENT_TYPE")]
    DocumentType,
    #[value(code = "CATALOG_TYPE")]
    CatalogType,
    #[value(code = "REPORT")]
    Report,
    #[value(code = "REGFORM")]
    Regform,
    #[value(code = "CALC_RULE")]
    CalcRule,
    #[value(code = "GUIDE")]
    Guide,
    #[value(code = "SECTION")]
    Section,
    #[value(code = "PROCESSOR")]
    Processor,
    #[value(code = "SETTING")]
    Setting,
    #[value(code = "HELP_PAGE")]
    HelpPage,
}

impl SearchKind {
    /// Whether it is a screen rather than a part of the API description: its code is never matched
    /// as the whole query, and it is found only if every word of the query matches it.
    pub const fn is_screen(self) -> bool {
        match self {
            SearchKind::Section
            | SearchKind::Processor
            | SearchKind::Setting
            | SearchKind::HelpPage => true,
            SearchKind::Method
            | SearchKind::DocumentType
            | SearchKind::CatalogType
            | SearchKind::Report
            | SearchKind::Regform
            | SearchKind::CalcRule
            | SearchKind::Guide => false,
        }
    }

    /// The order of the kinds among equal hits: a recipe first, the things of an accountant
    /// next, the methods and the screens after them, the help last.
    const fn rank(self) -> u8 {
        match self {
            SearchKind::Guide => 0,
            SearchKind::DocumentType => 1,
            SearchKind::Report => 2,
            SearchKind::CatalogType => 3,
            SearchKind::Regform => 4,
            SearchKind::CalcRule => 5,
            SearchKind::Method => 6,
            SearchKind::Processor => 7,
            SearchKind::Section => 8,
            SearchKind::Setting => 9,
            SearchKind::HelpPage => 10,
        }
    }
}

impl std::fmt::Display for SearchKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.code())
    }
}

impl Serialize for SearchKind {
    fn serialize<S: Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        s.serialize_str(self.code())
    }
}

/// One hit of `api.search`.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct SearchItem {
    /// `METHOD`, `DOCUMENT_TYPE`, `CATALOG_TYPE`, `REPORT`, `REGFORM`, `CALC_RULE`, `GUIDE`; for
    /// screens, `SECTION`, `PROCESSOR`, `SETTING`, `HELP_PAGE`.
    // The codes of `SearchKind` (a plain comment: the doc comment is the description of the
    // schema).
    #[schemars(with = "String", extend("enum" = <SearchKind as crate::codes::CodeEnum>::CODES))]
    pub kind: SearchKind,
    /// What to pass on to `api.method {name}`, `api.schema {ref}` or `api.guide {topic}`; for a
    /// screen, its code (`section:cash`, `processor:closing.month`, `setting:<code>`,
    /// `policy:<section>.<option>`, `norm:<code>`, `help:<page>`).
    #[serde(rename = "ref")]
    pub reference: String,
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    pub module: String,
    /// A report's params for `report.run {code, params}`, in form order; `?` marks an optional one
    /// (`["org", "year"]`, `["org", "from", "to", "counterparty?"]`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub params: Option<Vec<String>>,
    /// How many words of the query the hit has (the first key of the order).
    pub matched: usize,
    /// Whether every query word is a word of the hit's name or of its BAS words, or a close form of
    /// one ([`words::close_match`]). Such a hit is about what was typed, not about a loose form of
    /// a word or a word from its description. The client's palette takes only such hits.
    pub whole: bool,
    pub score: u32,
    // `false` for a method or recipe the caller may not call or run (`api.method`, `api.guide` say
    // why)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub available: Option<bool>,
    /// The hit's screen (`Target`): a document type journal, a catalog list, a report, a section, a
    /// processor… `ui.target.resolve` gives its link. A recipe and a method without a screen have
    /// none.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<super::refs::Target>")]
    pub target: Option<Value>,
}

/// `api.search`.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SearchResult {
    pub api_hash: String,
    /// The words of the query the search looked for ([`words::query_words`]).
    pub words: Vec<String>,
    pub items: Vec<SearchItem>,
    pub total: usize,
    /// What the search covers and how to look up data in the database.
    pub hint: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub access_hash: Option<String>,
}

/// `api.search.hint`: the search is over the description of the API, not over the data.
pub const SEARCH_HINT: &str = "Пошук іде за описом API (методи, типи документів і довідників, звіти, форми ДПС, правила розрахунку, рецепти) і за екранами (розділи, обробки, налаштування, сторінки довідки; target — екран, посилання — ui.target.resolve), а не за даними бази: товар, контрагента чи працівника шукайте catalog.list {type, search} (типи довідників — meta.catalogTypes), документ — doc.list {org, types, search}. params звіту: «?» — необов'язковий; повна схема — api.schema {ref}";

/// The weights of a query word by where it matches: `(the same word, another form)`. A code
/// (`fop.limit_monitor`, `fop.incomeLimit.get`) names the thing itself and comes first, then the
/// label, then the module's keywords (`keywords`: accountants' words that the label lacks), and
/// last the summary or description.
const WEIGHT_CODE: (u32, u32) = (40, 30);
const WEIGHT_LABEL: (u32, u32) = (30, 24);
const WEIGHT_KEYWORDS: (u32, u32) = (26, 20);
const WEIGHT_TEXT: (u32, u32) = (10, 8);
/// The whole query is the code (`trial_balance`, `doc.save`): such a hit ranks first, whatever else
/// matches.
const WEIGHT_EXACT_CODE: u32 = 1000;

/// The rule all searches share: letter case and the apostrophe variant do not matter.
fn normalize(s: &str) -> String {
    kernel::search::fold(s)
}

/// The texts of one item that the search looks in.
struct Searched {
    code: Vec<String>,
    label: Vec<String>,
    keywords: Vec<String>,
    text: Vec<String>,
}

impl Searched {
    /// Whether every query word is a word of the name or of the BAS words, or a close form of one
    /// ([`SearchItem::whole`]).
    fn whole(&self, tokens: &[String]) -> bool {
        !tokens.is_empty()
            && tokens.iter().all(|t| {
                self.label
                    .iter()
                    .chain(&self.keywords)
                    .any(|w| words::close_match(t, w))
            })
    }

    fn of(code: &str, label: &str, keywords: &Value, text: &str) -> Self {
        let keywords = keywords
            .as_array()
            .map(|k| {
                k.iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            // saturate: the platform generates the API document, so a key it lacks has no entries
            .unwrap_or_default();
        Searched {
            code: words::words(code),
            label: words::words(label),
            keywords: words::words(&keywords),
            text: words::words(text),
        }
    }

    /// The weight of one query word: that of the best place where it matches.
    fn weight(&self, q: &str) -> u32 {
        [
            (&self.code, WEIGHT_CODE),
            (&self.label, WEIGHT_LABEL),
            (&self.keywords, WEIGHT_KEYWORDS),
            (&self.text, WEIGHT_TEXT),
        ]
        .into_iter()
        .map(|(ws, (same, form))| match words::best_match(q, ws) {
            words::Match::Same => same,
            words::Match::Form => form,
            words::Match::No => 0,
        })
        .max()
        // saturate: with no entries the maximum is 0
        .unwrap_or(0)
    }
}

/// The params of the report `code` as `api.search` and `api.module` name them: the order of the
/// form, `?` after an optional one (`["org", "year"]`).
pub fn report_params(doc: &ApiDocument, code: &str) -> Option<Vec<String>> {
    let schema = &doc.openrpc["components"]["schemas"][format!("report:{code}")];
    let props = schema["properties"].as_object()?;
    let required: BTreeSet<&str> = schema["required"]
        .as_array()
        .map(|r| r.iter().filter_map(Value::as_str).collect())
        // saturate: the platform generates the API document, so a key it lacks has no entries
        .unwrap_or_default();
    Some(
        props
            .keys()
            .map(|k| {
                if required.contains(k.as_str()) {
                    k.clone()
                } else {
                    format!("{k}?")
                }
            })
            .collect(),
    )
}

/// `api.search {query, limit, kinds, module}` (word matching: [`words`]) returns every item with at
/// least one word of the query. Ranking: the whole query as a code first, then the number of query
/// words matched, then the weight of the places where they match ([`WEIGHT_CODE`] …), then the name
/// with fewer words.
pub fn search(
    doc: &ApiDocument,
    query: &str,
    limit: usize,
    kinds: &[SearchKind],
    module: Option<&str>,
) -> SearchResult {
    let tokens = words::query_words(query);
    let whole = normalize(query.trim());
    let mut items = Vec::new();
    let mut client = BTreeSet::new();
    let mut push = |kind: SearchKind,
                    reference: &str,
                    label: &str,
                    summary: Option<String>,
                    module_of: &str,
                    searched: Searched| {
        if !kinds.is_empty() && !kinds.contains(&kind) {
            return;
        }
        if module.is_some_and(|m| m != module_of) {
            return;
        }
        // A screen is not part of the API description: its code is never matched as the whole
        // query, and it is found only if every query word matches (its label, its BAS words). So
        // screens do not disturb the hits from the description («кава в зернах» does not find a
        // norm for grain).
        let screen = kind.is_screen();
        let exact = !screen
            && !whole.is_empty()
            && (normalize(reference) == whole
                || reference
                    .split_once(':')
                    .is_some_and(|(_, code)| normalize(code) == whole));
        let mut score = if exact { WEIGHT_EXACT_CODE } else { 0 };
        let mut matched = 0;
        for t in &tokens {
            let w = searched.weight(t);
            if w > 0 {
                matched += 1;
                score += w;
            }
        }
        if score == 0 || (screen && matched < tokens.len()) {
            return;
        }
        let whole = searched.whole(&tokens);
        items.push(SearchItem {
            kind,
            reference: reference.to_string(),
            label: label.to_string(),
            summary,
            module: module_of.to_string(),
            params: None,
            matched,
            whole,
            score,
            available: None,
            target: None,
        });
    };
    for m in methods(doc) {
        let name = text(&m["name"]);
        if m[Ext::Audience.key()] == "CLIENT" {
            client.insert(name.clone());
        }
        let summary = text(&m["summary"]);
        let description = text(&m["description"]);
        push(
            SearchKind::Method,
            &name,
            &summary,
            None,
            &text(&m[Ext::Module.key()]),
            Searched::of(&name, &summary, &Value::Null, &description),
        );
    }
    let model = &doc.openrpc[Ext::Model.key()];
    for (key, kind, prefix) in [
        ("documentTypes", SearchKind::DocumentType, "doc"),
        ("catalogTypes", SearchKind::CatalogType, "catalog"),
        ("reports", SearchKind::Report, "report"),
        ("regforms", SearchKind::Regform, "regform"),
        ("calcRules", SearchKind::CalcRule, "calcRule"),
    ] {
        // saturate: the model of the API is generated by the platform: a key it lacks has no entries
        for x in model[key].as_array().map_or(&[][..], Vec::as_slice) {
            let code = text(&x["code"]);
            let reference = format!("{prefix}:{code}");
            let label = text(&x["label"]);
            push(
                kind,
                &reference,
                &label,
                None,
                &text(&x["module"]),
                Searched::of(&reference, &label, &x["keywords"], ""),
            );
        }
    }
    for g in root(doc, Ext::Guides.key()) {
        let topic = text(&g["topic"]);
        let label = text(&g["label"]);
        let summary = text(&g["summary"]);
        push(
            SearchKind::Guide,
            &topic,
            &label,
            Some(summary.clone()),
            &text(&g["module"]),
            Searched::of(&topic, &label, &g["keywords"], &summary),
        );
    }
    // Screens («де це в програмі») follow the same word rule, with the BAS words of the help as
    // their keywords; every query word must match.
    for e in &doc.screens.entries {
        push(
            e.kind,
            &e.reference,
            &e.label,
            None,
            &e.module,
            Searched {
                code: words::words(&e.reference),
                label: words::words(&e.label),
                keywords: words::words(&e.keywords.join(" ")),
                text: Vec::new(),
            },
        );
    }
    // The interface's internal methods come last among equals (`PUBLIC` first).
    let public = |i: &SearchItem| !(i.kind == SearchKind::Method && client.contains(&i.reference));
    let exact = |i: &SearchItem| i.score >= WEIGHT_EXACT_CODE;
    // Among equals the name with fewer words is the closer one: «ПН» finds «Податкова накладна»
    // before «Вхідна податкова накладна».
    let label_words = |i: &SearchItem| i.label.split_whitespace().count();
    items.sort_by(|a, b| {
        exact(b)
            .cmp(&exact(a))
            .then(b.matched.cmp(&a.matched))
            .then(b.score.cmp(&a.score))
            .then(label_words(a).cmp(&label_words(b)))
            .then(public(b).cmp(&public(a)))
            .then(a.kind.rank().cmp(&b.kind.rank()))
            .then(a.reference.cmp(&b.reference))
    });
    let total = items.len();
    items.truncate(limit);
    for i in &mut items {
        i.target = doc
            .screens
            .target_of(i.kind, &i.reference)
            .map(|t| t.to_json());
        if i.kind == SearchKind::Report {
            i.params = i
                .reference
                .strip_prefix("report:")
                .and_then(|code| report_params(doc, code));
        }
    }
    SearchResult {
        api_hash: doc.hash.clone(),
        words: tokens,
        items,
        total,
        hint: SEARCH_HINT.into(),
        access_hash: None,
    }
}

/// A recipe in one line (`api.guide` without a topic): what an accountant asks for, and the module.
/// `api.guide {topic}` gives the summary, the steps and the proof (so the list of all recipes stays
/// within 6 КБ).
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GuideBrief {
    pub topic: String,
    pub label: String,
    pub module: String,
    /// How many calls.
    pub steps: usize,
    /// Every step only reads ([`reads_only`]), so a read-only token can run the whole recipe.
    pub read_only: bool,
}

/// `api.guide` without a topic.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GuideList {
    pub api_hash: String,
    pub items: Vec<GuideBrief>,
    pub next: String,
}

/// `api.guide {topic}`.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GuideReply {
    pub api_hash: String,
    pub guide: Guide,
    /// Every step only reads ([`reads_only`]).
    pub read_only: bool,
    pub templates: String,
}

/// The recipes of the document.
pub fn guides(doc: &ApiDocument) -> Vec<Guide> {
    root(doc, Ext::Guides.key())
        .iter()
        // saturate: an entry of guides the platform wrote is always of its type; one that is not is skipped
        .filter_map(|g| serde_json::from_value(g.clone()).ok())
        .collect()
}

/// `api.guide {topic?}`.
pub fn guide(doc: &ApiDocument, topic: Option<&str>) -> Result<Value> {
    let all = guides(doc);
    let reading = reading_methods(doc);
    let Some(topic) = topic else {
        let list = GuideList {
            api_hash: doc.hash.clone(),
            items: all
                .iter()
                .map(|g| GuideBrief {
                    topic: g.topic.clone(),
                    label: g.label.clone(),
                    module: g.module.clone(),
                    steps: g.steps.len(),
                    read_only: reads_only_with(&reading, g),
                })
                .collect(),
            next: "api.guide {topic} — що робить рецепт, кроки з викликами й шаблонами параметрів, норми, доказ; readOnly: true — рецепт лише читає (досить токена READ)".into(),
        };
        return Ok(serde_json::to_value(list)?);
    };
    let Some(g) = all.iter().find(|g| g.topic == topic) else {
        let near = suggestions(topic, all.iter().map(|g| g.topic.as_str()));
        return Err(not_found("apiGuide", "Рецепт", topic, near));
    };
    Ok(serde_json::to_value(GuideReply {
        api_hash: doc.hash.clone(),
        guide: g.clone(),
        read_only: reads_only_with(&reading, g),
        templates: super::guides::TEMPLATES.into(),
    })?)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The kinds of a hit the schema of `api.search` lists are the codes of [`SearchKind`], in its
    /// order; each serializes as its code.
    #[test]
    fn the_kinds_of_a_hit_are_those_of_the_schema() {
        let schema = serde_json::to_value(schemars::schema_for!(SearchItem)).unwrap();
        let listed: Vec<&str> = schema["properties"]["kind"]["enum"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap())
            .collect();
        let codes: Vec<&str> = SearchKind::ALL.iter().map(|k| k.code()).collect();
        assert_eq!(listed, codes);
        for k in SearchKind::ALL {
            assert_eq!(serde_json::to_value(k).unwrap(), json!(k.code()));
        }
    }

    #[test]
    fn suggestions_are_near() {
        let s = suggestions("vatt", ["vat", "fop", "cash"].into_iter());
        assert_eq!(s.first().map(String::as_str), Some("vat"));
        assert_eq!(distance("kitten", "sitting"), 3);
        assert!(suggestions(&"v".repeat(10_000), ["vat"].into_iter()).is_empty());
        let label = Searched::of("x", "Податкова накладна", &Value::Null, "");
        assert_eq!(label.weight("накладн"), WEIGHT_LABEL.1);
        assert_eq!(label.weight("накладна"), WEIGHT_LABEL.0);
        let code = Searched::of("vat.taxInvoice.generate", "", &Value::Null, "");
        assert_eq!(code.weight("invoice"), WEIGHT_CODE.0);
    }

    /// A method whose result schema leaves no room for even one example (`policy.set`): the usual
    /// response has none and points to `exampleFrom: 0`, and the chain of calls gives every example
    /// once.
    #[test]
    fn a_method_whose_one_example_does_not_fit_gives_it_only_by_example_from() {
        let example = |n: usize| {
            json!({"name": format!("приклад {n}"), "params": [],
                   "result": {"name": "result", "value": "x".repeat(1500)}})
        };
        let openrpc = json!({
            "methods": [{
                "name": "big.set", "x-namespace": "big", "tags": [], "params": [],
                "result": {"name": "result", "schema": {"$ref": "#/components/schemas/Big"}},
                "examples": [example(0), example(1)],
            }],
            "components": {
                "schemas": {"Big": {"type": "object", "description": "я".repeat(11 * 1024)}},
                "errors": {},
                "tags": {},
            },
            "x-errors": {},
        });
        let doc = ApiDocument {
            openrpc,
            hash: "sha256:0".into(),
            findings: super::super::Findings::default(),
            published: std::sync::OnceLock::new(),
            screens: Default::default(),
            unpublished_notes: Vec::new(),
        };
        let next = |v: &Value| v["examplesOmitted"]["next"].clone();
        let shown = |v: &Value| v["method"]["examples"].as_array().map_or(0, Vec::len);
        let usual = method(&doc, "big.set").unwrap();
        assert!(size_of(&usual) <= METHOD_BUDGET, "{}", size_of(&usual));
        assert_eq!(shown(&usual), 0);
        assert_eq!(usual["examplesOmitted"]["examples"], json!(2));
        assert_eq!(
            next(&usual),
            json!("api.method {name: \"big.set\", exampleFrom: 0}")
        );
        // An explicit exampleFrom gives its example even over the budget.
        let first = method_from(&doc, "big.set", Some(0)).unwrap();
        assert_eq!(shown(&first), 1);
        assert_eq!(
            next(&first),
            json!("api.method {name: \"big.set\", exampleFrom: 1}")
        );
        let second = method_from(&doc, "big.set", Some(1)).unwrap();
        assert_eq!(shown(&second), 1);
        assert!(second.get("examplesOmitted").is_none());
    }
}
