//! Assembles the OpenRPC document from the registry of methods, the metadata and the
//! [`ApiCatalog`].

use crate::platform::api::openrpc::extensions::{Ext, PutExt};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

use super::components::{self, ERRORS, case_of};
use super::livr::{self, component};
use super::{ApiCatalog, ApiDocument, Findings, OPENRPC_VERSION, Published, bodies, examples};
use crate::app::App;
use crate::audit::AuditEntity;
use crate::usecase::{AuditPolicy, Effect, ErrorCode, MethodKind, common_label, rules::RULES};

/// One method as the generator sees it.
struct Entry<'a> {
    name: String,
    description: String,
    module: String,
    /// The description of the method, whichever service serves it.
    info: &'a Published,
    /// The LIVR schema of the params the document publishes ([`super::Publish::published_input`]).
    input: Value,
    /// The hints of the params the document publishes ([`super::Publish::published_hints`]).
    hints: Vec<(String, String)>,
    modes: Vec<String>,
    /// `x-access`.
    access: String,
    /// `x-agent`.
    agent: Option<&'static str>,
}

/// `{"$ref": "#/components/<kind>/<name>"}`.
fn reference(kind: &str, name: &str) -> Value {
    json!({ "$ref": format!("#/components/{kind}/{name}") })
}

/// Canonical JSON: sorted object keys, no whitespace. This is the core's single canonical form
/// (also used by `platform::review::identity` for the identities of «Перевірка обліку»).
pub use crate::platform::review::canonical_json;

/// `sha256:` + 16 hex digits of the canonical JSON of a document without its `x-apiHash`.
pub fn api_hash(doc: &Value) -> String {
    let mut v = doc.clone();
    if let Some(m) = v.as_object_mut() {
        m.remove(Ext::ApiHash.key());
    }
    let digest = Sha256::digest(canonical_json(&v).as_bytes());
    let hex: String = digest[..8].iter().map(|b| format!("{b:02x}")).collect();
    format!("sha256:{hex}")
}

struct Ctx<'a> {
    app: &'a App,
    catalog: &'a ApiCatalog,
    schemas: Map<String, Value>,
    findings: Findings,
    /// Form commands of the document types: method → the types.
    commands: BTreeMap<String, Vec<String>>,
    /// The recipes whose steps call a method: method → topics.
    guides: BTreeMap<String, Vec<String>>,
    /// The names of the build's methods.
    names: BTreeSet<String>,
}

pub(crate) fn build(app: &App, catalog: &ApiCatalog) -> ApiDocument {
    let entries = entries(app, catalog);
    let names: BTreeSet<&str> = entries.iter().map(|e| e.name.as_str()).collect();
    let mut ctx = Ctx {
        app,
        catalog,
        schemas: components::shared(),
        findings: Findings::default(),
        commands: BTreeMap::new(),
        guides: BTreeMap::new(),
        names: names.iter().map(|n| n.to_string()).collect(),
    };
    for g in &catalog.guides {
        for step in &g.steps {
            let topics = ctx.guides.entry(step.call.clone()).or_default();
            if !topics.contains(&g.topic) {
                topics.push(g.topic.clone());
            }
        }
    }
    for meta in app.document_metas() {
        for c in &meta.commands {
            ctx.commands
                .entry(c.method.clone())
                .or_default()
                .push(meta.code.clone());
        }
    }
    for method in catalog
        .effects
        .iter()
        .map(|(m, _)| m)
        .chain(catalog.modes.iter().map(|(m, _)| m))
    {
        if !names.contains(method.as_str()) {
            ctx.findings.unknown_overrides.push(method.clone());
        }
    }
    for (method, _) in &catalog.examples {
        if !names.contains(method.as_str()) {
            ctx.findings
                .example_problems
                .push(format!("{method}: no such method"));
        }
    }
    let mut methods: Vec<Value> = entries.iter().map(|e| method_object(e, &mut ctx)).collect();
    methods.sort_by(|a, b| a["name"].as_str().cmp(&b["name"].as_str()));

    // Bodies whose schema depends on the data.
    for meta in app.document_metas() {
        ctx.schemas
            .insert(format!("doc:{}", meta.code), bodies::document(meta));
    }
    // `DocumentInput` is discriminated by `type`: the body of each type applies (draft-07 has
    // `if/then`, not the `discriminator` of OpenAPI)
    let by_type: Vec<Value> = app
        .document_metas()
        .map(|meta| {
            json!({
                "if": {"properties": {"type": {"const": meta.code}}, "required": ["type"]},
                "then": component(&format!("doc:{}", meta.code)),
            })
        })
        .collect();
    if let Some(Value::Object(input)) = ctx.schemas.get_mut("DocumentInput") {
        input.insert("allOf".into(), Value::Array(by_type));
    }
    // Adds what modules contribute to the components and to the document bodies (the rules of
    // another edition's explanations: `x-calcRules` of `doc:<type>`, `calcRule:<code>`).
    super::contrib::schemas(app, &mut ctx.schemas);
    for meta in app.catalog_metas() {
        ctx.schemas
            .insert(format!("catalog:{}", meta.code), bodies::catalog(meta));
    }
    for meta in app.report_metas() {
        ctx.schemas
            .insert(format!("report:{}", meta.code), bodies::report(meta));
    }
    // api-gaps: the movements of the accumulation registers (`api.schema {ref: "register:<code>"}`)
    for def in app.register_defs() {
        // saturate: a register no module declares is of the core
        let module = app.register_module(&def.code).unwrap_or("engine");
        ctx.schemas.insert(
            format!("register:{}", def.code),
            bodies::register(def, module),
        );
    }
    // The named schemas of the layers above (`api.schema {ref: "schema:Policy"}`).
    for (name, build) in &catalog.schemas {
        let schema = take_definitions(build(app), &format!("schema:{name}"), &mut ctx);
        ctx.schemas.insert(name.clone(), schema);
    }
    // The envelope of the dispatcher around the answer of any method (`dryRun: true`).
    if let Some(schema) = crate::usecase::result_schema_of::<crate::rpc::dry_run::DryRunAnswer>() {
        let schema = take_definitions(schema, "schema:DryRunAnswer", &mut ctx);
        ctx.schemas.insert("DryRunAnswer".into(), schema);
    }
    // The core's object kinds in the change feed. `FeedChange.entity` stays an open string, since a
    // module announces its own kinds.
    ctx.schemas.insert(
        "AuditEntity".into(),
        crate::usecase::labelled_codes_schema(
            AuditEntity::ALL.iter().map(|e| (e.code(), e.label())),
        )
        .to_value(),
    );
    // The regulated reports the composition root registered (`regform:<code>`).
    for form in &catalog.regforms {
        ctx.schemas
            .insert(format!("regform:{}", form.code), form.schema.clone());
    }

    let guides = guides(catalog, &names, &mut ctx.findings);
    let modules = modules(&ctx, &entries);
    let namespaces = namespaces(app, &entries, &modules);
    let tags = tags(&modules, &namespaces);
    let mut doc = Map::new();
    doc.insert("openrpc".into(), json!(OPENRPC_VERSION));
    doc.insert("info".into(), info(app, catalog));
    doc.insert(
        "servers".into(),
        json!([
            {"name": "http", "url": "http://127.0.0.1:17380/rpc", "summary": "JSON-RPC 2.0: POST /rpc, один запит або пакет (адреса режиму app; у serve — та, що в --addr). Сервер нічого не шле сам: зміни інших — опитуванням changes.since"},
        ]),
    );
    doc.insert("methods".into(), Value::Array(methods));
    doc.insert(
        "components".into(),
        json!({
            "schemas": Value::Object(std::mem::take(&mut ctx.schemas)),
            "errors": Value::Object(components::errors()),
            "tags": tags,
        }),
    );
    doc.put(Ext::Livr, json!({"version": crate::usecase::LIVR_VERSION, "rules": crate::usecase::livr_rule_names(), "customRules": RULES}),
    );
    // A single error catalogue (in the extension registry): each key carries its data schema, the
    // next-step hint and the global flag together.
    doc.put(
        Ext::Errors,
        ERRORS
            .iter()
            .map(|e| {
                let mut x = json!({"code": e.code, "kind": e.kind, "next": e.next,
                                   "data": component(e.data_schema)});
                if e.global {
                    x["global"] = json!(true);
                }
                (e.key.to_string(), x)
            })
            .collect::<Map<_, _>>(),
    );
    doc.put(Ext::Concepts, concepts(catalog));
    doc.put(Ext::Conventions, conventions());
    doc.put(Ext::Modules, Value::Array(modules));
    doc.put(Ext::Namespaces, Value::Array(namespaces));
    doc.put(Ext::Model, model(app, catalog));
    doc.put(Ext::Guides, guides);
    let mut doc = Value::Object(doc);
    let hash = api_hash(&doc);
    if let Some(m) = doc.as_object_mut() {
        m.put(Ext::ApiHash, json!(hash));
    }
    ApiDocument {
        openrpc: doc,
        hash,
        findings: ctx.findings,
        published: OnceLock::new(),
        screens: crate::platform::api::target::screens::ScreenIndex::of(app),
        unpublished_notes: super::contrib::unpublished_notes(app),
    }
}

/// The engine's methods in registration order, then those of the catalogue (a catalogue method
/// replaces an engine method with the same name).
fn entries<'a>(app: &'a App, catalog: &'a ApiCatalog) -> Vec<Entry<'a>> {
    let extra: BTreeSet<&str> = catalog.extra.iter().map(|m| m.name.as_str()).collect();
    app.rpc_methods()
        .filter(|m| !extra.contains(m.name()))
        .map(|m| -> &Published { m.info() })
        .chain(catalog.extra.iter().copied())
        .map(|info| {
            let modes = info.ext.modes();
            Entry {
                name: info.name.clone(),
                description: info.description.clone(),
                module: info.ext.module().to_string(),
                input: info.ext.published_input(&info.input),
                hints: info.ext.published_hints(&info.hints),
                access: info.ext.x_access(),
                agent: info.ext.agent().x_agent(),
                modes: if modes.is_empty() {
                    mode_of(catalog, &info.name)
                } else {
                    modes
                },
                info,
            }
        })
        .collect()
}

fn mode_of(catalog: &ApiCatalog, name: &str) -> Vec<String> {
    catalog
        .modes
        .iter()
        .find(|(m, _)| m == name)
        .map(|(_, modes)| modes.clone())
        // saturate: a method without modes of a call has none
        .unwrap_or_default()
}

fn info(app: &App, catalog: &ApiCatalog) -> Value {
    let p = &catalog.product;
    let name = if p.name.is_empty() { "virno" } else { &p.name };
    let version = if p.version.is_empty() {
        app.version()
    } else {
        &p.version
    };
    let summary = if p.summary.is_empty() {
        "Бухгалтерський облік: довідники, первинні документи з проводками, регістри, звіти й закриття періодів."
    } else {
        &p.summary
    };
    json!({
        "title": format!("{name} — JSON-RPC API"),
        "version": version,
        "description": format!(
            "{summary}\n\nЗ чого почати: api.overview — поняття, конвенції, модулі й рецепти (кілька КБ); далі api.module {{code}}, api.method {{name}}, api.schema {{ref}}, api.search {{query}}, api.guide {{topic}}. Параметри — завжди об'єкт з іменованими полями; суми — рядки «1200.50»; дати — «РРРР-ММ-ДД»; тексти — українською."
        ),
    })
}

/// The effect of a method (`x-effect`).
fn effect_of(e: &Entry<'_>, info: &Published, ctx: &Ctx<'_>) -> Effect {
    effect_with(ctx.app, ctx.catalog, &e.name, info)
}

/// The effect of method `name` with `info`: the use case's own `EFFECT`, a catalogue override,
/// `NONE` for a method that is not journaled, otherwise by its journal group. Both the OpenRPC
/// document (`x-effect`) and the access check of agent tokens (`platform::api::access`) get it
/// here.
pub(crate) fn effect_with(app: &App, catalog: &ApiCatalog, name: &str, info: &Published) -> Effect {
    if let Some(effect) = info.ext.effect() {
        return effect;
    }
    if let Some((_, effect)) = catalog.effects.iter().find(|(m, _)| *m == name) {
        return *effect;
    }
    if info.ext.read_only() || info.ext.audit() == AuditPolicy::Skip {
        return Effect::None;
    }
    Effect::of_audit_kind(kind_of(info, app, name))
}

/// The journal group of method `name` (`x-audit.kind`): its own, or derived from its name.
fn kind_of(info: &Published, app: &App, name: &str) -> crate::audit::AuditKind {
    info.ext
        .audit_kind()
        .unwrap_or_else(|| app.audit_kind_of(name))
}

/// The engine's error codes that a method declares.
fn declared(info: &Published) -> impl Iterator<Item = ErrorCode> + '_ {
    info.errors.iter().filter_map(|d| ErrorCode::of(*d))
}

fn method_object(e: &Entry<'_>, ctx: &mut Ctx<'_>) -> Value {
    let mut m = Map::new();
    m.insert("name".into(), json!(e.name));
    m.insert("summary".into(), json!(e.description.trim()));
    if !e.info.details.trim().is_empty() {
        m.insert("description".into(), json!(e.info.details.trim()));
    }
    // saturate: a method name without a dot is its own prefix
    let prefix = e.name.split('.').next().unwrap_or_default().to_string();
    let mut tags = vec![reference("tags", &e.module)];
    if prefix != e.module {
        tags.push(reference("tags", &format!("ns.{prefix}")));
    }
    m.insert("tags".into(), Value::Array(tags));
    m.insert("paramStructure".into(), json!("by-name"));

    let info = e.info;
    let (params, conditional) = params(e, ctx);
    let has_params = !params.is_empty();
    m.insert("params".into(), Value::Array(params));
    if conditional && let Value::Object(fields) = &e.input {
        m.put(
            Ext::ParamsSchema,
            livr::params_schema_in(fields, &e.info.objects),
        );
    }
    if e.input.is_null() {
        m.put(Ext::ParamsFree, json!(true));
    }
    m.insert("result".into(), result(e, info, ctx));

    let effect = effect_of(e, info, ctx);
    let mut errors: Vec<ErrorCode> = Vec::new();
    if has_params {
        errors.push(ErrorCode::Validation);
    }
    errors.extend(declared(info));
    if effect == Effect::Ledger {
        errors.push(ErrorCode::Integrity);
    }
    let mut keys: Vec<&str> = Vec::new();
    for code in errors {
        let key = case_of(code).key;
        if !keys.contains(&key) {
            keys.push(key);
        }
    }
    keys.sort_by_key(|k| ERRORS.iter().position(|e| e.key == *k));
    m.insert(
        "errors".into(),
        keys.iter().map(|k| reference("errors", k)).collect(),
    );
    let refused: Vec<&str> = declared(info)
        .filter_map(|c| match c {
            ErrorCode::Refused(kind) => Some(kind),
            ErrorCode::Validation
            | ErrorCode::PeriodLocked
            | ErrorCode::InsufficientStock
            | ErrorCode::NotFound
            | ErrorCode::Conflict
            | ErrorCode::Business
            | ErrorCode::Integrity => None,
        })
        .collect();
    if !refused.is_empty() {
        m.put(Ext::Refusals, json!(refused));
    }

    m.put(Ext::Module, json!(e.module));
    m.put(Ext::Namespace, json!(prefix));
    // The model of a method: its kind, then the facts of that kind.
    let kind = MethodKind::of(effect, info.ext.job());
    m.put(Ext::Kind, json!(kind.code()));
    m.put(Ext::Effect, json!(effect.code()));
    if kind == MethodKind::Query {
        match info.ext.speed() {
            Some(speed) => {
                m.put(Ext::Speed, json!(speed.code()));
            }
            None => ctx
                .findings
                .workflow_problems
                .push(format!("{}: a query without x-speed", e.name)),
        }
        if let Some(rule) = info.ext.speed_rule() {
            m.put(Ext::SpeedRule, json!(rule));
        }
    }
    // The response is an unsaved document, and its description says so.
    if let Some(text) = returns_draft(&e.name, effect, ctx.commands.contains_key(&e.name), &m) {
        // saturate: a method without a description gets only the remark about the draft
        let details = m.get("description").and_then(Value::as_str).unwrap_or("");
        let description = if details.is_empty() {
            text.to_string()
        } else {
            format!("{details}\n\n{text}")
        };
        m.insert("description".into(), json!(description));
    }
    // A trial holds the database writer and yields to others (`platform::trial`).
    if let Some(class) = info.ext.holds_writer() {
        m.put(Ext::HoldsWriter, json!(class));
    }
    // Facts that only a writing method has, never a query.
    if kind != MethodKind::Query {
        let consent = info.ext.consent();
        if let Some(question) = consent.question() {
            m.put(Ext::ConfirmText, json!(question));
        }
        if let Some(why) = consent.irreversibility() {
            m.put(Ext::Irreversible, json!(why.code()));
        }
        if let Some(access) = info.ext.dry_run() {
            m.put(Ext::DryRun, json!(access));
        }
        if info.ext.blocks_others() {
            m.put(Ext::BlocksOthers, json!(true));
        }
        // The hold class, if it differs from the usual one.
        if let Some(hold) = info
            .ext
            .hold()
            .filter(|h| *h != crate::usecase::Hold::Click)
        {
            m.put(Ext::Hold, json!(hold.code()));
        }
    }
    // A method with no screen says so, and why (`Command::API_ONLY`)
    if let Some(why) = info.ext.api_only() {
        m.put(Ext::ApiOnly, json!(why));
    }
    if !info.ext.read_only() {
        m.put(
            Ext::Audit,
            json!({"policy": info.ext.audit(), "kind": kind_of(info, ctx.app, &e.name).code()}),
        );
    }
    m.put(Ext::Access, json!(e.access));
    if let Some(agent) = e.agent {
        m.put(Ext::Agent, json!(agent));
    }
    if let Some(receipt) = info.ext.receipt() {
        m.put(Ext::Receipt, json!(receipt));
    }
    if !e.modes.is_empty() {
        m.put(Ext::ServerModes, json!(e.modes));
    }
    m.put(Ext::Audience, json!(info.audience.code()));
    m.put(Ext::Stability, json!(info.stability.code()));
    m.put(Ext::Since, json!(info.since));
    let mut workflow = info.workflow.to_json();
    for method in info.workflow.methods() {
        if !ctx.names.contains(method) {
            ctx.findings.workflow_problems.push(format!(
                "{}: x-workflow names «{method}», which does not exist",
                e.name
            ));
        }
    }
    if let Some(topics) = ctx.guides.get(&e.name) {
        workflow.insert("guides".into(), json!(topics));
    }
    if !workflow.is_empty() {
        m.put(Ext::Workflow, Value::Object(workflow));
    }
    if let Some(paging) = &info.paging {
        m.put(Ext::Paging, paging.to_json());
    }
    if let Some(types) = ctx.commands.get(&e.name) {
        m.put(Ext::DocumentCommand, json!(types));
    }
    // What modules add to a method (from another edition's explanations: the calculation rules of
    // the numbers it computes, with names and norms).
    super::contrib::method(
        ctx.app,
        &e.name,
        &info.ext,
        &mut m,
        &mut ctx.findings.calc_rule_problems,
    );
    if let Some((_, file)) = ctx.catalog.examples.iter().find(|(n, _)| *n == e.name) {
        match examples::of_file(&e.name, file) {
            Ok(x) => {
                m.insert("examples".into(), Value::Array(x.examples));
                if !x.errors.is_empty() {
                    m.put(Ext::ErrorExamples, Value::Array(x.errors));
                }
                if x.more {
                    m.put(
                        Ext::ExamplesFile,
                        json!(format!("{}/{}.json", examples::DIR, e.name)),
                    );
                }
            }
            Err(problem) => ctx
                .findings
                .example_problems
                .push(format!("{}: {problem}", e.name)),
        }
    }
    Value::Object(m)
}

/// Engine params whose values are codes of the model, with the method that lists them
/// (`x-valuesFrom`): `(method, or a namespace prefix ending with a dot; param; source; what)`. The
/// first match wins. Methods of other layers register theirs in the [`ApiCatalog`]
/// (`ApiCatalog::values_from`). Core methods answer an unknown code with 1001 and the closest codes
/// (`usecase::codes`).
const VALUES_FROM: &[(&str, &str, &str, &str)] = &[
    (
        "doc.new",
        "type",
        "meta.documentTypes",
        "код типу документа (code)",
    ),
    (
        "doc.list",
        "types",
        "meta.documentTypes",
        "коди типів документів (code)",
    ),
    (
        "catalog.",
        "type",
        "meta.catalogTypes",
        "код типу довідника (code)",
    ),
    ("report.run", "code", "meta.reports", "код звіту (code)"),
    (
        "report.variant.",
        "report",
        "meta.reports",
        "код звіту (code)",
    ),
    ("norms.", "code", "norms.list", "код норми"),
    (
        "audit.",
        "entity",
        "audit.kind.list",
        "код виду об'єкта (entities[].code): ядра і модулів застосунку",
    ),
    (
        "api.module",
        "code",
        "api.overview",
        "код модуля (modules[].code) або простору (namespaces[].code)",
    ),
    (
        "api.method",
        "name",
        "api.search",
        "назва методу (items[].ref)",
    ),
    (
        "api.schema",
        "ref",
        "api.search",
        "посилання (items[].ref: doc:<type>, catalog:<type>, report:<code>, regform:<form>) або schema:<Name>, error:<KEY>, register:<code>",
    ),
    (
        "api.guide",
        "topic",
        "api.guide",
        "тема рецепта (items[].topic)",
    ),
];

/// Where the values of param `param` of method `method` come from (`x-valuesFrom`): the
/// engine's table, then what the layers above registered.
fn values_from(catalog: &ApiCatalog, method: &str, param: &str) -> Option<(String, String)> {
    let matches = |m: &str, p: &str| {
        p == param
            && if m.ends_with('.') {
                method.starts_with(m)
            } else {
                method == m
            }
    };
    VALUES_FROM
        .iter()
        .find(|(m, p, _, _)| matches(m, p))
        .map(|(_, _, source, what)| (source.to_string(), what.to_string()))
        .or_else(|| {
            catalog
                .values_from
                .iter()
                .find(|(m, p, _, _)| matches(m, p))
                .map(|(_, _, source, what)| (source.clone(), what.clone()))
        })
}

/// The methods that return a new unsaved document without receiving one (`doc.new`, `doc.copy`).
const NEW_DRAFTS: &[&str] = &["doc.new", "doc.copy"];

/// The note, for the description, on what happens to an unsaved document the server returns. It
/// applies to a method that changes nothing (`x-effect: NONE`) and returns a `Document` envelope
/// built from the document it was given (`doc`: `doc.recalculate`, the `fill` methods of the forms)
/// or created anew (`doc.new`, `doc.copy`). `None` if the response is not a draft. The text is
/// appended to the method's `description`.
fn returns_draft(
    name: &str,
    effect: Effect,
    command: bool,
    m: &Map<String, Value>,
) -> Option<&'static str> {
    if effect != Effect::None || m["result"]["schema"] != component("Document") {
        return None;
    }
    let takes_doc = m["params"]
        .as_array()
        .is_some_and(|ps| ps.iter().any(|p| p["name"] == "doc"));
    if command && takes_doc {
        Some(
            "Будує рядки документа з даних обліку, не зберігаючи; записати й провести — doc.save {doc, post: true}.",
        )
    } else if takes_doc || NEW_DRAFTS.contains(&name) {
        Some(
            "Документ не зберігається: записати — doc.save {doc}, записати й провести — doc.save {doc, post: true}.",
        )
    } else {
        None
    }
}

/// The Content Descriptors of the params: one per top-level field of the LIVR schema (by-name),
/// the required ones first. Returns whether a conditional rule was met.
fn params(e: &Entry<'_>, ctx: &mut Ctx<'_>) -> (Vec<Value>, bool) {
    let info = e.info;
    let Value::Object(fields) = &e.input else {
        return (Vec::new(), false);
    };
    let mut required = Vec::new();
    let mut optional = Vec::new();
    let mut conditional = false;
    let mut described = Vec::new();
    for (name, rules) in fields {
        let mut c = livr::field_schema_in(name, rules, &info.objects);
        for rule in &c.unknown {
            ctx.findings
                .unknown_rules
                .push((e.name.clone(), rule.clone()));
        }
        // The object fields: their types' components join the document; a field with the rule
        // `object` and no declared type is a defect of the description.
        add_components(std::mem::take(&mut c.components), &e.name, ctx);
        for path in &c.undeclared {
            ctx.findings
                .undeclared_objects
                .push(format!("{}: {path} — поле-об'єкт без типу", e.name));
        }
        described.append(&mut c.described);
        conditional |= c.conditional;
        let mut schema =
            // saturate: a parameter without a special schema takes the schema of its rules
            special_param(&e.name, name, rules, fields).unwrap_or(Value::Object(c.schema));
        let mut d = Map::new();
        d.insert("name".into(), json!(name));
        if let Some(label) = label(info, name) {
            d.insert("summary".into(), json!(label));
        }
        let hint = e.hints.iter().find(|(k, _)| k == name);
        // saturate: a parameter without a hint has no description of it
        let mut description = hint.map(|(_, h)| h.clone()).unwrap_or_default();
        // A code of the model: where its values come from (`x-valuesFrom`).
        if let Some((source, what)) = values_from(ctx.catalog, &e.name, name) {
            schema[Ext::ValuesFrom.key()] = json!({"method": source});
            let sentence = format!("Значення — {what} з {source}.");
            description = if description.is_empty() {
                sentence
            } else {
                format!("{description} {sentence}")
            };
        }
        // The transports of the agent instruction are those the build's channels provide, so the
        // document names no transport the build lacks.
        if e.name == super::prompt::METHOD && name == super::prompt::PARAM {
            super::prompt::publish(&mut schema, &mut description, &ctx.catalog.ways);
        }
        if !description.is_empty() {
            d.insert("description".into(), json!(description));
        }
        d.insert("required".into(), json!(c.required));
        d.insert("schema".into(), schema);
        d.put(Ext::Livr, rules.clone());
        if c.required {
            required.push(Value::Object(d));
        } else {
            optional.push(Value::Object(d));
        }
    }
    for object in &info.objects {
        if !described.iter().any(|p| p == object.path()) {
            ctx.findings.undeclared_objects.push(format!(
                "{}: {} — тип оголошено для поля, якого немає або яке не має правила object",
                e.name,
                object.path()
            ));
        }
    }
    required.extend(optional);
    (required, conditional)
}

/// A param's label: the use case's label, or else the one from the common dictionary.
fn label(info: &Published, name: &str) -> Option<String> {
    info.labels
        .iter()
        .find(|(k, _)| k == name)
        .map(|(_, l)| l.clone())
        .or_else(|| common_label(name).map(str::to_string))
}

/// Params whose body depends on the data (a document `doc`, a catalog item `item` next to `type`,
/// report `params` next to `code`) are references to their envelopes, which name the body
/// (`x-bodyRef`).
pub(super) fn special_param(
    method: &str,
    name: &str,
    rules: &Value,
    fields: &Map<String, Value>,
) -> Option<Value> {
    let text = rules.to_string();
    // The targets of the interface: a list of the tagged union `Target`, named by the method and
    // the param (`target::TARGET_PARAMS`), not by the name of a param alone.
    if crate::platform::api::target::TARGET_PARAMS.contains(&(method, name)) {
        return Some(
            json!({"type": "array", "items": component("Target"), "minItems": 1,
            "maxItems": crate::platform::api::target::MAX_TARGETS}),
        );
    }
    let object = text.contains("nested_object") || text.contains("any_object");
    if !object {
        return None;
    }
    match name {
        // The id of a saved document or its body (`{"or": ["uuid", {"nested_object": …}]}`,
        // `hr.timeSheetGrid.get`): both are the param.
        "doc"
            if rules
                .get("or")
                .and_then(Value::as_array)
                .is_some_and(|or| or.iter().any(|r| r == "uuid")) =>
        {
            Some(json!({"anyOf": [component("Id"), component("DocumentInput")]}))
        }
        "doc" => Some(component("DocumentInput")),
        "item" if fields.contains_key("type") => Some(component("CatalogItemInput")),
        _ => None,
    }
}

/// The Content Descriptor of the result.
fn result(e: &Entry<'_>, info: &Published, ctx: &mut Ctx<'_>) -> Value {
    let mut d = Map::new();
    d.insert("name".into(), json!("result"));
    let schema = match &info.result {
        Some(schema) => Some(take_definitions(schema.clone(), &e.name, ctx)),
        None if ctx.commands.contains_key(&e.name) => Some(component("Document")),
        None => None,
    };
    match schema.filter(|s| !is_any(s)) {
        Some(schema) => {
            d.insert("schema".into(), schema);
        }
        None => {
            d.insert("schema".into(), json!({}));
            d.put(Ext::Untyped, json!(true));
        }
    }
    if let Value::Object(out) = info.ext.output()
        && let Some(tables) = out.get("tables")
    {
        d.put(Ext::Tables, tables.clone());
    }
    Value::Object(d)
}

/// Whether the schema says nothing about the value: `true`, `{}` or annotations only.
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

/// The value types of the kernel: their `schemars` schemas are the shared components.
const KERNEL_TYPES: &[&str] = &["Id", "Amount", "Qty", "Price", "Rate", "Period", "Moment"];

/// Moves the definitions of a result schema (`components.schemas`, as
/// `usecase::result_schema_of` makes them) into the document; the same name must mean the same
/// schema everywhere.
fn take_definitions(mut schema: Value, method: &str, ctx: &mut Ctx<'_>) -> Value {
    if let Some(m) = schema.as_object_mut() {
        m.remove("$schema");
        if let Some(Value::Object(mut comps)) = m.remove("components")
            && let Some(Value::Object(defs)) = comps.remove("schemas")
        {
            add_components(defs, method, ctx);
        }
    }
    schema
}

/// Adds the definitions of a type's schema to the document; the same name must mean the same schema
/// everywhere.
fn add_components(defs: Map<String, Value>, method: &str, ctx: &mut Ctx<'_>) {
    for (name, def) in defs {
        match ctx.schemas.get(&name) {
            Some(existing) if *existing != def => {
                // The kernel types are described by the shared schemas themselves; any other type
                // must not take the name of a shared schema (`Account` of the chart is not the
                // account code).
                if !KERNEL_TYPES.contains(&name.as_str()) {
                    ctx.findings
                        .component_conflicts
                        .push(format!("{method}: {name}"));
                }
            }
            Some(_) => {}
            None => {
                ctx.schemas.insert(name, def);
            }
        }
    }
}

/// Whether a method is for everyone, not only the interface (`x-audience: PUBLIC`): the counts of
/// the modules and namespaces leave the plumbing of the interface out.
fn is_public(e: &Entry<'_>) -> bool {
    e.info.audience == crate::usecase::Audience::Public
}

/// `x-modules`: the modules of this build and what they own.
fn modules(ctx: &Ctx<'_>, entries: &[Entry<'_>]) -> Vec<Value> {
    let app = ctx.app;
    let mut infos: Vec<(String, String)> = app
        .modules()
        .iter()
        .map(|m| (m.code.clone(), m.label.clone()))
        .collect();
    for e in entries {
        if !infos.iter().any(|(c, _)| *c == e.module) {
            let label = if e.module == "server" {
                "Сервер".to_string()
            } else {
                e.module.clone()
            };
            infos.push((e.module.clone(), label));
        }
    }
    infos
        .into_iter()
        .map(|(code, label)| {
            let methods = entries
                .iter()
                .filter(|e| e.module == code && is_public(e))
                .count();
            let docs: Vec<&crate::meta::DocumentTypeMeta> = app
                .document_metas()
                .filter(|d| d.module == code && !d.system)
                .collect();
            let catalogs = app.catalog_metas().filter(|c| c.module == code).count();
            let reports: Vec<&crate::meta::ReportMeta> =
                app.report_metas().filter(|r| r.module == code).collect();
            let prefixes: BTreeSet<&str> = entries
                .iter()
                .filter(|e| e.module == code)
                .filter_map(|e| e.name.split('.').next())
                .collect();
            // The module provides it (`Manifest::summary`, which D13 requires of an application
            // module that an agent sees); for the core and the server level, the composition root
            // does; a test module gets its label.
            let summary = ctx
                .catalog
                .module_summaries
                .iter()
                .find(|(m, _)| *m == code)
                .map_or_else(|| label.clone(), |(_, s)| s.clone());
            let areas: Vec<Value> = app
                .manifest(&code)
                .map(|m| {
                    m.areas
                        .iter()
                        .map(|(c, l)| json!({"code": c, "label": l}))
                        .collect()
                })
                // saturate: the platform generates the API document, so a key it lacks has no
                // entries
                .unwrap_or_default();
            json!({
                "code": code,
                "label": label,
                "summary": summary,
                "prefixes": prefixes,
                "areas": areas,
                "methods": methods,
                "documentTypes": docs.len(),
                "catalogTypes": catalogs,
                "reports": reports.len(),
            })
        })
        .filter(|m| {
            // saturate: the API document is generated by the platform: a count it lacks is 0
            m["methods"].as_u64().unwrap_or(0) > 0 || m["documentTypes"].as_u64().unwrap_or(0) > 0
        })
        .collect()
}

/// `x-namespaces`: method name prefixes with their owners and counts. A namespace takes its label
/// from the first of these: the platform's own ([`namespace_label`]), the label a module gives its
/// namespace (`Manifest::rpc_label`), a module area (`Manifest::area`), the module with that code,
/// or the module whose manifest owns the prefix (`Manifest::owns_rpc_prefix`: `reportBuilder` of
/// the module `report_builder`).
fn namespaces(app: &App, entries: &[Entry<'_>], modules: &[Value]) -> Vec<Value> {
    let mut by_prefix: BTreeMap<String, (BTreeSet<String>, usize)> = BTreeMap::new();
    for e in entries {
        // saturate: a method name without a dot is its own prefix
        let prefix = e.name.split('.').next().unwrap_or_default().to_string();
        let slot = by_prefix.entry(prefix).or_default();
        slot.0.insert(e.module.clone());
        if is_public(e) {
            slot.1 += 1;
        }
    }
    let label_of = |code: &str| {
        modules
            .iter()
            .find(|m| m["code"] == code)
            .and_then(|m| m["label"].as_str())
            .map(str::to_string)
    };
    // A module area (`Manifest::area`): its module and label.
    let area_of = |code: &str| {
        modules.iter().find_map(|m| {
            m["areas"].as_array().and_then(|areas| {
                areas.iter().find(|a| a["code"] == code).map(|a| {
                    (
                        // saturate: the API document is generated by the platform: a code or label it lacks reads empty
                        m["code"].as_str().unwrap_or_default().to_string(),
                        // saturate: the API document is generated by the platform: a code or label it lacks reads empty
                        a["label"].as_str().unwrap_or_default().to_string(),
                    )
                })
            })
        })
    };
    // The label a module gives its own namespace.
    let module_label = |prefix: &str| {
        app.manifests()
            .iter()
            .find_map(|m| m.rpc_label_of(prefix))
            .map(str::to_string)
    };
    by_prefix
        .into_iter()
        .map(|(prefix, (owners, count))| {
            let area = area_of(&prefix);
            let label = namespace_label(&prefix)
                .map(str::to_string)
                .or_else(|| module_label(&prefix))
                .or_else(|| area.as_ref().map(|(_, l)| l.clone()))
                .or_else(|| label_of(&prefix))
                .or_else(|| {
                    app.manifests()
                        .iter()
                        .find(|m| m.rpc_prefixes.contains(&prefix))
                        .map(|m| m.label.to_string())
                });
            let mut ns = json!({
                "code": prefix,
                "label": label,
                "modules": owners,
                "methods": count,
            });
            if let Some((module, _)) = area {
                ns["areaOf"] = json!(module);
            }
            if namespace_own_level(&prefix) {
                ns["ownLevel"] = json!(true);
            }
            ns
        })
        .collect()
}

/// Platform namespaces with their own description level (`ownLevel` of `x-namespaces`): the owning
/// module names them in `api.module {code}` (`namespaces[].level`) and lists their methods and
/// settings (`<code>.<name>`) only in `api.module {code: "ns.<code>"}`. This is for the namespace
/// of a product area that grows step by step (`review`: «Перевірка обліку»), which grows within the
/// budget of a namespace, not of the engine (`server/tests/api_docs.rs`
/// `discovery_fits_the_budgets`); and for `analytics`, the analytics R of an organization (first
/// the rules and fields of the «Аналітика» block, then documents and reads by type).
fn namespace_own_level(prefix: &str) -> bool {
    matches!(prefix, "review" | "analytics")
}

/// The labels of the platform's own namespaces.
fn namespace_label(prefix: &str) -> Option<&'static str> {
    Some(match prefix {
        "api" => "Опис API",
        "rpc" => "Документ OpenRPC",
        "meta" => "Модель: типи, звіти, регістри, план рахунків",
        "doc" => "Документи",
        "catalog" => "Довідники",
        "report" => "Звіти",
        "period" => "Дата заборони змін",
        "norms" => "Норми законодавства з датою дії",
        // «Нумерація документів»: where the numbering of a document type starts each year
        "numbering" => "Нумерація документів",
        "settings" => "Налаштування програми",
        // the notice catalogue
        "notices" => "Попередження",
        // «Пов'язані документи»: the core's tree of document links (`engine::links`)
        "links" => "Пов'язані документи",
        "rates" => "Курси валют",
        "policy" => "Облікова політика",
        "org" => "Організація",
        // `ui.prefs.*` of the client and the targets of the interface (`ui.target.resolve`)
        "ui" => "Інтерфейс",
        "setup" => "Майстер початкового налаштування",
        "user" => "Користувачі",
        "access" => "Ролі й права",
        "audit" => "Журнал змін",
        // short: `api.overview` lists every namespace within its 16 КБ (`changes`)
        "attachment" => "Файли документів і довідників",
        "system" => "Система",
        "integrity" => "Перевірка цілісності обліку",
        // «Перевірка обліку»
        "review" => "Перевірка обліку",
        // The analytics R of an organization and the costs by elements (class 8).
        "analytics" => "Аналітика",
        "costs" => "Облік витрат",
        // The public reading of the books by a query plan (`ledger.query.run`).
        "ledger" => "Читання книги",
        "closing" => "Закриття місяця і року",
        "settlements" => "Розрахунки з контрагентами",
        "choice" => "Зв'язки полів форми",
        "print" => "Друк у PDF і XLSX",
        "regforms" => "Регламентована звітність (XML для ДПС)",
        "auth" => "Вхід і сеанс",
        // short: the room of `api.overview` paid for the namespace `help`;
        // the methods and their modes are in `api.module {code: "ns.<code>"}`, `x-serverModes`
        "session" => "Сеанси входу",
        "infobase" => "Бази даних",
        // Not «Сервер»: that is the module `server` next to it in the contents.
        "server" => "Керування сервером",
        "presence" => "Хто що відкрив",
        "changes" => "Стрічка змін бази",
        "bug" => "Повідомлення про проблему",
        "job" => "Довгі операції бази",
        "referenceData" => "Довідкові дані",
        "help" => "Довідка й книга правил",
        "helper" => "Помічник",
        _ => return None,
    })
}

fn tags(modules: &[Value], namespaces: &[Value]) -> Value {
    let mut m = Map::new();
    for module in modules {
        // saturate: the API document is generated by the platform: a code it lacks reads empty
        let code = module["code"].as_str().unwrap_or_default();
        m.insert(
            code.to_string(),
            json!({"name": code, "description": module["label"], (Ext::TagKind.key()): "MODULE"}),
        );
    }
    for ns in namespaces {
        // saturate: the API document is generated by the platform: a code it lacks reads empty
        let code = ns["code"].as_str().unwrap_or_default();
        // saturate: the API document is generated by the platform: a namespace without owners has none
        let owners = ns["modules"].as_array().cloned().unwrap_or_default();
        if owners.len() == 1 && owners[0] == code {
            continue;
        }
        let mut t = json!({"name": format!("{code}.*"), (Ext::TagKind.key()): "NAMESPACE"});
        if let Some(label) = ns["label"].as_str() {
            t["description"] = json!(label);
        }
        // A module area (`Manifest::area`): the tag says whose it is.
        if let Some(module) = ns["areaOf"].as_str() {
            t[Ext::TagKind.key()] = json!("AREA");
            t[Ext::Module.key()] = json!(module);
        }
        m.insert(format!("ns.{code}"), t);
    }
    Value::Object(m)
}

/// `x-model`: the document and catalog types and the reports in one line each (for search and
/// `api.module`).
fn model(app: &App, catalog: &ApiCatalog) -> Value {
    // The area of an object: the section of the menu it is placed in, when that section is an area
    // of its module (`Manifest::area`, `api.module {code: "<area>"}`).
    let area = |module: &str, placements: &[crate::meta::Placement]| -> Option<String> {
        let m = app.manifest(module)?;
        placements
            .iter()
            .find(|p| m.area_label(&p.section).is_some())
            .map(|p| p.section.clone())
    };
    // accountants' words for `api.search`, only where a module provides them
    let with_keywords = |mut v: Value, k: &[String]| {
        if !k.is_empty() {
            v["keywords"] = json!(k);
        }
        v
    };
    let with_area = |mut v: Value, a: Option<String>| {
        if let Some(a) = a {
            v["area"] = json!(a);
        }
        v
    };
    let docs: Vec<Value> = app
        .document_metas()
        .filter(|d| !d.system)
        .map(|d| {
            with_keywords(with_area(json!({"code": d.code, "label": d.label, "module": d.module, "postable": d.postable,
                   "commands": d.commands.iter().map(|c| json!({"method": c.method, "label": c.label})).collect::<Vec<_>>()}),
                   area(&d.module, &d.placements)), &d.keywords)
        })
        .collect();
    let catalogs: Vec<Value> = app
        .catalog_metas()
        .map(|c| {
            with_area(
                json!({"code": c.code, "label": c.label, "module": c.module}),
                area(&c.module, &c.placements),
            )
        })
        .collect();
    let reports: Vec<Value> = app
        .report_metas()
        .map(|r| {
            with_keywords(
                with_area(
                    json!({"code": r.code, "label": r.label, "module": r.module}),
                    area(&r.module, &r.placements),
                ),
                &r.keywords,
            )
        })
        .collect();
    let registers: Vec<Value> = app
        .register_defs()
        .map(|r| {
            // saturate: a register no module declares is of the core
            json!({"code": r.code, "label": r.label, "module": app.register_module(&r.code).unwrap_or("engine")})
        })
        .collect();
    let regforms: Vec<Value> = catalog
        .regforms
        .iter()
        .map(|f| json!({"code": f.code, "label": f.title, "module": f.module}))
        .collect();
    // The processors (обробки) of the sections that run a method: what a user runs there, and the
    // method an agent calls to do the same. A client screen without a method is not one
    // (`meta.sections` shows it).
    let mut processors: Vec<&crate::platform::meta::sections::ProcessorMeta> =
        app.processors().filter(|p| p.method.is_some()).collect();
    processors.sort_by(|a, b| (&a.section, a.order, &a.code).cmp(&(&b.section, b.order, &b.code)));
    let processors: Vec<Value> = processors
        .into_iter()
        .map(|p| {
            let mut v =
                json!({"code": p.code, "label": p.label, "module": p.module, "section": p.section});
            if let Some(m) = &p.method {
                v["method"] = json!(m);
            }
            with_area(
                v,
                app.manifest(&p.module)
                    .filter(|m| m.area_label(&p.section).is_some())
                    .map(|_| p.section.clone()),
            )
        })
        .collect();
    let sections = sections(app);
    let mut model = json!({"documentTypes": docs, "catalogTypes": catalogs, "reports": reports, "registers": registers, "regforms": regforms, "processors": processors, "sections": sections});
    // Adds what modules contribute to the model (the calculation rules of the explanations, for the
    // `CALC_RULE` search); there is no key if there is nothing.
    if let Value::Object(lines) = &mut model {
        super::contrib::model(app, lines);
    }
    // The program settings with their descriptions and defaults, which a module's search, reminders
    // and warnings follow; no key if there are none.
    let settings: Vec<Value> = app
        .setting_defs()
        .iter()
        .map(|d| {
            let mut v = json!(d);
            v["module"] = json!(app.setting_owner(d.code));
            v["unitLabel"] = json!(d.unit.label());
            v
        })
        .collect();
    if !settings.is_empty() {
        model["settings"] = json!(settings);
    }
    model
}

/// `x-model.sections`: the menu sections in order, each with the modules whose objects (document
/// and catalog types, reports) or processors are placed in it. This is where a user finds a module,
/// and what `api.module {code}` names as its `sections`.
fn sections(app: &App) -> Vec<Value> {
    let placements = app
        .document_metas()
        .filter(|d| !d.system)
        .flat_map(|d| d.placements.iter().map(move |p| (&p.section, &d.module)))
        .chain(
            app.catalog_metas()
                .flat_map(|c| c.placements.iter().map(move |p| (&p.section, &c.module))),
        )
        .chain(
            app.report_metas()
                .flat_map(|r| r.placements.iter().map(move |p| (&p.section, &r.module))),
        )
        .chain(app.processors().map(|p| (&p.section, &p.module)));
    let mut placed: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for (section, module) in placements {
        placed.entry(section).or_default().insert(module);
    }
    app.sections()
        .into_iter()
        .map(|s| {
            let modules: Vec<&str> = placed
                .get(s.code.as_str())
                .into_iter()
                .flatten()
                .copied()
                .collect();
            json!({"code": s.code, "label": s.label, "modules": modules})
        })
        .collect()
}

/// The platform's concepts, then those of the product ([`ApiCatalog::concept`]).
fn concepts(catalog: &ApiCatalog) -> Value {
    let mut out = vec![
        json!({"code": "organization", "label": "Організація", "text": "Майже кожен метод приймає org — id організації: catalog.list {type: \"organization\"}; нова — org.create."}),
        json!({"code": "catalog", "label": "Довідники", "text": "Контрагенти, договори, номенклатура…: catalog.list {type, search} → catalog.get → catalog.save {type, item}; поля — api.schema {ref: \"catalog:<type>\"}."}),
        json!({"code": "document", "label": "Документи", "text": "DRAFT → POSTED: doc.new {type, org, date} — заготовка; doc.save {doc, post: true} — записати й провести; doc.unpost {id} — скасувати проведення; поля — api.schema {ref: \"doc:<type>\", purpose: \"POST\"}."}),
        json!({"code": "posting", "label": "Проведення", "text": "Проводки Дт/Кт і рухи регістрів пишуться однією транзакцією: doc.movements.get {id}. Нестача залишку — 1003."}),
        json!({"code": "period", "label": "Періоди", "text": "Дата заборони змін (period.lock.get {org}) захищає закриті місяці: зміна — 1002."}),
        json!({"code": "report", "label": "Звіти", "text": "report.run {code, params}: ОСВ trial_balance, картка рахунку account_card і звіти модулів; параметри — api.schema {ref: \"report:<code>\"}."}),
        json!({"code": "norms", "label": "Норми законодавства", "text": "Ставки, мінімальна зарплата — дані з датою дії: norms.versions.list {date}; курси валют — rates.get."}),
    ];
    out.extend(
        catalog
            .concepts
            .iter()
            // saturate: a concept always serializes (its own struct of strings)
            .map(|c| serde_json::to_value(c).unwrap_or(Value::Null)),
    );
    Value::Array(out)
}

fn conventions() -> Value {
    let mut all = vec![
        json!({"code": "params_by_name", "text": "params — об'єкт з іменованими полями; невідоме поле з токеном агента — 1001, без токена відкидається."}),
        json!({"code": "decimals", "text": "Суми, кількості, ціни — рядки з крапкою: \"1200.50\", не числа."}),
        json!({"code": "dates", "text": "Дата \"РРРР-ММ-ДД\", місяць \"РРРР-ММ\"; робоча дата — today з system.info.get."}),
        json!({"code": "references", "text": "Посилання — id (UUID); відповідь додає текст \"<поле>$\", у запиті він зайвий."}),
        json!({"code": "parties", "text": "Поле-сторона має x-party; відповідь додає \"<поле>$role\" і parties; документи особи — doc.list {party}."}),
        json!({"code": "composite", "text": "Поле COMPOSITE (адреса): відповідь — об'єкт частин і presentation; запит — рядок або об'єкт частин."}),
        json!({"code": "versions", "text": "*.save приймає version з останнього get; інша версія в базі — 1005."}),
        json!({"code": "batch", "text": "Пакет — не транзакція: кожен запит записується окремо."}),
        json!({"code": "effects", "text": "x-kind QUERY лише читає; x-effect NONE нічого не записує, LEDGER пише проводки; x-confirmText — спершу спитайте людину, x-irreversible — не відкотити; коди — x-conventions у rpc.discover."}),
        json!({"code": "language", "text": "Тексти — українською; коди й імена — англійською."}),
    ];
    all.extend(method_model());
    Value::Array(all)
}

/// The codes of the method model, each with a short Ukrainian explanation, from the extension
/// registry: the same names as in Rust ([`MethodKind`], [`crate::usecase::Speed`], [`Effect`], the
/// receipts, [`crate::usecase::Irreversibility`]).
fn method_model() -> Vec<Value> {
    [
        Ext::Kind,
        Ext::Speed,
        Ext::SpeedRule,
        Ext::Effect,
        Ext::Receipt,
        Ext::ConfirmText,
        Ext::Irreversible,
        Ext::DryRun,
        Ext::HoldsWriter,
        Ext::BlocksOthers,
        Ext::Hold,
    ]
    .iter()
    .map(|e| {
        let mut c = json!({"code": e.key(), "text": e.def().text});
        if let Some(codes) = e.codes() {
            c["values"] = Value::Object(
                codes
                    .into_iter()
                    .map(|(code, text)| (code.to_string(), json!(text)))
                    .collect(),
            );
        }
        c
    })
    .collect()
}

/// `x-guides`: the recipes; a step that calls a method that does not exist is a finding.
fn guides(catalog: &ApiCatalog, names: &BTreeSet<&str>, findings: &mut Findings) -> Value {
    let mut out = Vec::new();
    for g in &catalog.guides {
        for s in &g.steps {
            if !names.contains(s.call.as_str()) {
                findings
                    .guide_problems
                    .push((g.topic.clone(), format!("метод «{}» не існує", s.call)));
            }
        }
        // saturate: a guide always serializes (its own struct of strings and JSON)
        out.push(serde_json::to_value(g).unwrap_or(Value::Null));
    }
    Value::Array(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_ignores_key_order_and_itself() {
        let a = json!({"b": 1, "a": [{"y": 1, "x": 2}]});
        let b = json!({"a": [{"x": 2, "y": 1}], "b": 1, "x-apiHash": "sha256:old"});
        assert_eq!(api_hash(&a), api_hash(&b));
        assert!(api_hash(&a).starts_with("sha256:"));
        assert_eq!(api_hash(&a).len(), "sha256:".len() + 16);
    }
}
