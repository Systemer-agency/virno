//! API v2 on the full `ledgerd` build:
//!
//! * the committed `engine/docs/api/` equals what `ledgerd api-docs` generates (freshness);
//! * the OpenRPC document passes the official OpenRPC 1.4 meta-schema (vendored in
//!   `tests/data/openrpc/`, sources in its README), and the generator has no findings (unknown LIVR
//!   rules, conflicting components, broken recipes, overrides of missing methods);
//! * every result has a schema, and the schemas match what the methods return: the examples of the
//!   accounting scenarios, the reads of a demo database, the methods of the server level;
//! * the levels of discovery fit their budgets and work through the dispatcher, also in the app
//!   mode without an open database and without a session;
//! * every recipe of `api.guide` runs on a demo database through the JSON-RPC dispatcher, and the
//!   results of the typed methods it calls match their schemas;
//! * every method has examples from the accounting scenarios
//!   (`engine/docs/api/examples/<method>.json`) or is listed in `MISSING.txt`, whose length only
//!   goes down; the binary embeds exactly these files, and the document includes them
//!   (`api_examples_inventory`);
//! * the code of the extension readers reads what the registry says, and no retired key is named in
//!   the program (in its living docs and the code of the readers).
//!
//! Every file these tests read is a file of the program (`ce/` in the monorepo, the root of its own
//! repository): [`program`]. The golden tests `api_docs_repo` apply the same rules to the documents
//! of the monorepo (a method name in the hand-written `docs/`, §8.3; a retired key there).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::as_conversions,
    clippy::wildcard_enum_match_arm,
    clippy::string_slice,
    clippy::let_underscore_must_use,
    reason = "test code: a failed step stops the test with its message; the rules guard \
              the production code"
)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use engine::platform::api::openrpc::{
    self, ApiDocument, discovery, extensions,
    guides::{Vars, unmet},
    prompt,
};
use serde_json::{Value, json};

/// Methods of `rpc.discover` without a successful example from the accounting scenarios or the
/// server-level script (`engine/docs/api/examples/MISSING.txt`). The number may only go down: add a
/// case step that calls the method, regenerate the examples and lower it. Two are left:
/// `print.catalogItem`, because no catalog of the build has a print form yet (its example is the
/// 1004), and `support.identity.get`, because the scenarios run without the extensions of a server
/// (its answer is checked in `edition/tests/app_process.rs`).
/// `settings.set` and `settings.reset` have their examples, because the cases of the first settings
/// of `ledgerd` set and reset them.
const MAX_MISSING: usize = 2;

/// What `ledgerd` is built of (`edition/src/main.rs`): `engine/docs/api` describes its
/// `rpc.discover`, with the methods of its extensions.
fn open_build() -> server::Composition {
    server::Composition::of(&edition_community::EDITION)
        .with_extension(&edition_support::Extension)
        .with_extension(&helper::Extension)
}

fn app() -> engine::App {
    app_of(&open_build())
}

/// Builds the application of a composition, with today set to the date of the snapshots.
fn app_of(composition: &server::Composition) -> engine::App {
    composition
        .app_builder()
        .expect("a composition")
        .today(chrono::NaiveDate::from_ymd_opt(2027, 1, 15).unwrap())
        .build()
        .expect("the application builds")
}

/// The root of the program: `ce/` in the monorepo, the root of its own repository.
fn program() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../..")
        .canonicalize()
        .unwrap()
}

/// A path of the program as the registries name it, from its root (`engine/app/lib`).
fn in_program(path: &str) -> PathBuf {
    program().join(path)
}

/// The path of a file of the program as the registries name it (from its root).
fn named(f: &Path) -> String {
    f.strip_prefix(program())
        .unwrap_or(f)
        .to_string_lossy()
        .replace('\\', "/")
}

/// The examples of the methods (`engine/docs/api/examples`), from this crate: inside ce/, so the
/// export of ce/ alone has them.
fn examples_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/api/examples")
}

fn size(v: &Value) -> usize {
    serde_json::to_string(v).unwrap().len()
}

/// The bytes of the text an agent reads of an answer through a channel: the pretty JSON (the
/// text a channel of agents of another edition measures against its limit).
fn channel_text(v: &Value) -> usize {
    format!("{v:#}").len()
}

/// The maximum size in bytes of the text of one response a channel gives a model: the limit of the
/// agent channel of another edition (256 KB; that edition keeps its constant equal to this one),
/// which reads the discovery levels of this program as they are.
const CHANNEL_TEXT_LIMIT: usize = 256 * 1024;

#[test]
fn generated_docs_are_fresh() {
    let app = app();
    let diffs = server::api_docs::check(&app, &program().join("engine/docs/api")).unwrap();
    assert!(
        diffs.is_empty(),
        "engine/docs/api застаріла — оновіть: cargo run -p edition-community --bin ledgerd -- api-docs --out engine/docs/api\n{}",
        diffs
            .iter()
            .take(10)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}

/// Serves the vendored meta-schemas, so validation needs no network.
struct Vendored;

impl jsonschema::Retrieve for Vendored {
    fn retrieve(
        &self,
        uri: &jsonschema::Uri<String>,
    ) -> Result<Value, Box<dyn std::error::Error + Send + Sync>> {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/openrpc");
        let file = match uri.as_str().trim_end_matches('/') {
            "https://meta.json-schema.tools" => "meta.json-schema.tools.json",
            "https://meta.open-rpc.org" => "openrpc-1.4.schema.json",
            other => return Err(format!("no vendored schema for {other}").into()),
        };
        Ok(serde_json::from_str(&std::fs::read_to_string(
            dir.join(file),
        )?)?)
    }
}

fn meta_schema() -> Value {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/openrpc/openrpc-1.4.schema.json");
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

#[test]
fn openrpc_document_passes_the_meta_schema() {
    let app = app();
    let doc = openrpc::document(&app);
    let validator = jsonschema::options()
        .with_draft(jsonschema::Draft::Draft7)
        .with_retriever(Vendored)
        .build(&meta_schema())
        .expect("the OpenRPC 1.4 meta-schema compiles");
    // The full document and its published form (`rpc.discover`, `docs/api/openrpc.json`).
    for (what, d) in [("full", &doc.openrpc), ("published", doc.published())] {
        let errors: Vec<String> = validator
            .iter_errors(d)
            .take(20)
            .map(|e| format!("{} at {}", e, e.instance_path()))
            .collect();
        assert!(errors.is_empty(), "{what}: {}", errors.join("\n"));
    }
    assert_eq!(doc.openrpc["openrpc"], "1.4.1");
    assert_eq!(doc.openrpc["info"]["version"], env!("CARGO_PKG_VERSION"));
    // The meta-schema rejects a broken document: the check is real.
    let mut broken = doc.openrpc.clone();
    broken["methods"][0]["paramStructure"] = json!("by-magic");
    assert!(!validator.is_valid(&broken));
}

/// `rpc.discover` and `docs/api/openrpc.json` give the document with each repeating schema once
/// (`openrpc::compact`). With the `$ref`s to the shared schemas expanded, it is the full document
/// that `api.*` serve. Everything except the places of schemas stays as it is: the Method Objects
/// with their params (`name`, `summary`, `x-livr` that the client reads), the extensions, the
/// examples and the root. No component of the full document has a shared name. Only the full
/// document has the recipes (`x-guides`, `openrpc::UNPUBLISHED`): the budget of the published form
/// goes to `x-access`, `api.guide` serves the recipes, and the root of the published form says so
/// (`x-unpublished`).
#[test]
fn the_published_document_keeps_the_content() {
    let app = app();
    let doc = openrpc::document(&app);
    let published = doc.published();
    let expanded = openrpc::compact::expand(published);
    let content = openrpc::published_content(&doc.openrpc);
    assert_eq!(expanded, content);
    // Key for key, in the same order: whatever reads the expanded document reads the full one.
    assert_eq!(expanded.to_string(), content.to_string());
    for key in openrpc::UNPUBLISHED {
        assert!(
            doc.openrpc.get(*key).is_some(),
            "the full document has {key}"
        );
        assert!(
            published.get(*key).is_none(),
            "the published form has no {key}"
        );
        assert!(
            published[openrpc::UNPUBLISHED_NOTE_KEY]
                .as_str()
                .is_some_and(|note| note.contains(key)),
            "x-unpublished names {key}"
        );
    }
    // A module of another edition adds components that the published form leaves out
    // (`openrpc::UNPUBLISHED_SCHEMAS`, the calculation rules of the explanations). The open build
    // has none, so their test belongs to that module (the Enterprise module `explanations`).
    let published_text = published.to_string();
    for prefix in openrpc::UNPUBLISHED_SCHEMAS {
        assert!(
            !published_text.contains(&format!("\"#/components/schemas/{prefix}")),
            "the published form refers to {prefix}…"
        );
    }
    let shared: Vec<&String> = published["components"]["schemas"]
        .as_object()
        .unwrap()
        .keys()
        .filter(|k| openrpc::compact::is_shared(k))
        .collect();
    assert!(!shared.is_empty());
    assert!(
        doc.openrpc["components"]["schemas"]
            .as_object()
            .unwrap()
            .keys()
            .all(|k| !openrpc::compact::is_shared(k))
    );
    for (key, value) in content.as_object().unwrap() {
        if key != "methods" && key != "components" {
            assert_eq!(&published[key], value, "{key}");
        }
    }
    for key in ["errors", "tags"] {
        assert_eq!(
            published["components"][key], doc.openrpc["components"][key],
            "components.{key}"
        );
    }
    let methods = |d: &Value| d["methods"].as_array().unwrap().clone();
    for (p, f) in methods(published).iter().zip(methods(&doc.openrpc)) {
        let name = f["name"].as_str().unwrap();
        for (key, value) in f.as_object().unwrap() {
            match key.as_str() {
                "params" => {
                    for (pp, fp) in p[key]
                        .as_array()
                        .unwrap()
                        .iter()
                        .zip(value.as_array().unwrap())
                    {
                        for (k, v) in fp.as_object().unwrap() {
                            if k != "schema" {
                                assert_eq!(&pp[k], v, "{name}: params[].{k}");
                            }
                        }
                    }
                }
                "result" => assert_eq!(p[key]["name"], value["name"], "{name}: result.name"),
                _ => assert_eq!(&p[key], value, "{name}: {key}"),
            }
        }
    }
    eprintln!(
        "shared schemas: {}; published {} B, full {} B",
        shared.len(),
        size(published),
        size(&doc.openrpc)
    );
}

#[test]
fn generator_has_no_findings() {
    let app = app();
    let doc = openrpc::document(&app);
    assert_eq!(doc.findings, openrpc::Findings::default());
    // Every recipe parses, and the module that provides it is its `module` (the server level
    // provides the recipes that start from nothing).
    let mut topics = BTreeSet::new();
    for (module, guide) in server::api::parsed_guides(&app) {
        let guide = guide.unwrap_or_else(|e| panic!("рецепт модуля {module}: {e}"));
        let topic = &guide.topic;
        assert!(topics.insert(topic.clone()), "рецепт {topic} двічі");
        assert!(
            module == "server" || guide.module == module,
            "рецепт {topic}: module {} — його дає модуль {module}",
            guide.module
        );
    }
    // `api.guide` lists them by `order`, everyday tasks first.
    let orders: Vec<u32> = discovery::guides(&doc).iter().map(|g| g.order).collect();
    assert!(orders.windows(2).all(|w| w[0] < w[1]), "{orders:?}");
    // Every method of the build and of the server level is in the document exactly once.
    let methods = doc.openrpc["methods"].as_array().unwrap();
    let mut names: Vec<&str> = methods
        .iter()
        .map(|m| m["name"].as_str().unwrap())
        .collect();
    let count = names.len();
    names.dedup();
    assert_eq!(names.len(), count, "methods are sorted and unique");
    for m in app.rpc_methods() {
        assert!(names.contains(&m.name()), "{}", m.name());
    }
    for m in server::usecases::methods() {
        assert!(names.contains(&m.name()), "{}", m.name());
    }
    // Every Content Descriptor has a schema and the LIVR rules of its field.
    for m in methods {
        for p in m["params"].as_array().unwrap() {
            assert!(
                p.get("schema").is_some() && p.get("x-livr").is_some(),
                "{}",
                m["name"]
            );
        }
    }
}

#[test]
fn every_result_is_typed() {
    let app = app();
    let doc = openrpc::document(&app);
    let methods = doc.openrpc["methods"].as_array().unwrap();
    // A result without a schema is `{}` with `x-untyped: true`: a new method brings the type of its
    // output (`Query::result_schema` / `Command::result_schema`).
    let untyped: Vec<&str> = methods
        .iter()
        .filter(|m| m["result"]["x-untyped"] == true)
        .map(|m| m["name"].as_str().unwrap())
        .collect();
    eprintln!(
        "typed results: {} of {}",
        methods.len() - untyped.len(),
        methods.len()
    );
    assert!(untyped.is_empty(), "результат без схеми: {untyped:?}");
}

/// The minimal document of `rpc-kit` (for a service without its own generator) says part of what
/// the generator of the program says about a method: for every method of both registries and of the
/// extensions of the server, its method object is a subset of the published one. Two places are
/// compared by meaning, not byte for byte: the errors (the kit names them by code, the program by
/// its catalogue, and adds 1008 for a method of the books) and a param whose body the program
/// describes with its own envelope (`doc`, `item`, `params`; `x-bodyRef`).
#[test]
fn the_method_objects_of_the_kit_are_parts_of_the_published_ones() {
    let app = app();
    let doc = openrpc::document(&app);
    let inputs = &engine::usecase::rules::INPUTS;
    let codes = |document: &Value, method: &Value| -> BTreeSet<i64> {
        method["errors"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| {
                let key = r["$ref"].as_str().unwrap().rsplit('/').next().unwrap();
                document["components"]["errors"][key]["code"]
                    .as_i64()
                    .unwrap()
            })
            .collect()
    };
    let kit_errors = |method: &Value| -> BTreeSet<i64> {
        method["errors"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| {
                let key = r["$ref"].as_str().unwrap().rsplit('/').next().unwrap();
                key.split('_').next().unwrap().parse::<i64>().unwrap()
            })
            .collect()
    };
    let infos = app
        .rpc_methods()
        .filter(|m| server::usecases::registry().get(m.name()).is_none())
        .map(|m| rpc_kit::openrpc::method_object(m.info(), inputs))
        .chain(
            server::usecases::methods().map(|m| rpc_kit::openrpc::method_object(m.info(), inputs)),
        )
        .chain(
            open_build()
                .extension_methods()
                .into_iter()
                .map(|m| rpc_kit::openrpc::method_object(m.info(), inputs)),
        );
    let mut checked = 0;
    for kit in infos {
        let name = kit["name"].as_str().unwrap();
        let full = method_of(&doc, name);
        let mut problems = Vec::new();
        for (key, value) in kit.as_object().unwrap() {
            match key.as_str() {
                "errors" => {
                    let (k, f) = (kit_errors(&kit), codes(&doc.openrpc, full));
                    if !k.is_subset(&f) {
                        problems.push(format!("errors {k:?} ⊄ {f:?}"));
                    }
                }
                "params" => {
                    for p in value.as_array().unwrap() {
                        let published = full["params"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .find(|f| f["name"] == p["name"]);
                        let Some(published) = published else {
                            problems.push(format!("param {} absent", p["name"]));
                            continue;
                        };
                        for (k, v) in p.as_object().unwrap() {
                            let is_envelope = |s: &Value| {
                                s["$ref"].as_str().is_some_and(|r| {
                                    ["DocumentInput", "CatalogItemInput", "ReportParams"]
                                        .iter()
                                        .any(|c| r.ends_with(c))
                                })
                            };
                            // An envelope, or the id of a saved document or its envelope
                            // (`anyOf: [Id, DocumentInput]`, hr.timeSheetGrid.get).
                            let envelope = k == "schema"
                                && (is_envelope(&published["schema"])
                                    || published["schema"]["anyOf"]
                                        .as_array()
                                        .is_some_and(|any| any.iter().any(is_envelope)));
                            if !envelope && !part_of(v, &published[k.as_str()]) {
                                problems.push(format!(
                                    "param {}.{k}: {v} ⊄ {}",
                                    p["name"],
                                    published[k.as_str()]
                                ));
                            }
                        }
                    }
                }
                _ => {
                    if !part_of(value, &full[key.as_str()]) {
                        problems.push(format!("{key}: {value} ⊄ {}", full[key.as_str()]));
                    }
                }
            }
        }
        assert!(problems.is_empty(), "{name}: {problems:#?}");
        checked += 1;
    }
    assert_eq!(checked, doc.openrpc["methods"].as_array().unwrap().len());
}

/// Whether `part` says nothing that `whole` does not: every key of an object with a part of its
/// value, arrays of the same length element by element, any other value equal.
fn part_of(part: &Value, whole: &Value) -> bool {
    match (part, whole) {
        (Value::Object(p), Value::Object(w)) => p
            .iter()
            .all(|(k, v)| w.get(k).is_some_and(|wv| part_of(v, wv))),
        (Value::Array(p), Value::Array(w)) => {
            p.len() == w.len() && p.iter().zip(w).all(|(a, b)| part_of(a, b))
        }
        _ => part == whole,
    }
}

/// Every `summary` is one sentence: what the method does, without the params (the schema describes
/// them) or the result, at most 120 characters, with no full stop. Details, norms and limits are in
/// `DETAILS` (`description`).
#[test]
fn descriptions_are_summaries() {
    let app = app();
    let doc = openrpc::document(&app);
    let mut bad = Vec::new();
    for m in doc.openrpc["methods"].as_array().unwrap() {
        let name = m["name"].as_str().unwrap();
        let s = m["summary"].as_str().unwrap_or_default();
        let mut problems = Vec::new();
        if s.chars().count() > 120 {
            problems.push(format!("{} символів > 120", s.chars().count()));
        }
        if s.contains('{') || s.contains('→') {
            problems.push("параметри або результат у назві (`{`, `→`)".to_string());
        }
        if s.ends_with(['.', ';', ',', ':']) {
            problems.push("розділовий знак у кінці".to_string());
        }
        if !s.chars().next().is_some_and(char::is_uppercase) {
            problems.push("не з великої літери".to_string());
        }
        if s != s.trim() || s.contains("  ") {
            problems.push("зайві пробіли".to_string());
        }
        if let Some(d) = m["description"].as_str()
            && d.trim() == s
        {
            problems.push("DETAILS повторює DESCRIPTION".to_string());
        }
        if !problems.is_empty() {
            bad.push(format!("{name}: «{s}» — {}", problems.join(", ")));
        }
    }
    assert!(
        bad.is_empty(),
        "DESCRIPTION — одне речення:\n{}",
        bad.join("\n")
    );
}

/// Checks the line and the label of every module of the build, including the core and the server
/// level (`CORE_SUMMARIES` and the label of `server`, which D13 of the manifests does not see), by
/// the same rule D13 reads (`engine::module_line_problem`, `engine::module_label_problem`): the
/// line says what the module does, not its name or the name of its area, because the name is shown
/// next to it in `api.overview.modules` and in the contents of the client's «Опис API».
#[test]
fn module_lines_do_not_repeat_the_name() {
    let app = app();
    let doc = openrpc::document(&app);
    let mut bad = Vec::new();
    for m in doc.openrpc["x-modules"].as_array().unwrap() {
        let code = m["code"].as_str().unwrap();
        let label = m["label"].as_str().unwrap();
        let summary = m["summary"].as_str();
        let problems = [
            engine::module_line_problem(label, summary),
            engine::module_label_problem(label),
            (!summary.is_some_and(|s| s.chars().next().is_some_and(char::is_uppercase)))
                .then(|| format!("рядок «{summary:?}» не з великої літери")),
        ];
        for problem in problems.into_iter().flatten() {
            bad.push(format!("{code}: {problem}"));
        }
    }
    assert!(
        bad.is_empty(),
        "рядок чи назва модуля не за правилом:\n{}",
        bad.join("\n")
    );
}

/// A use case lives where its name says: the method `<prefix>.<entity>.<verb>` is the type
/// `<Entity><Verb>` (or `<Prefix><Entity><Verb>`) in `<entity>_<verb>.rs`, and `<prefix>.<verb>` is
/// `<Verb>` (or `<Prefix><Verb>`) in `<verb>.rs`.
#[test]
fn usecase_files_follow_the_grammar() {
    fn snake(s: &str) -> String {
        let mut out = String::new();
        for (i, c) in s.chars().enumerate() {
            if c.is_uppercase() && i > 0 {
                out.push('_');
            }
            out.extend(c.to_lowercase());
        }
        out
    }
    fn upper(s: &str) -> String {
        let mut c = s.chars();
        c.next()
            .map(|f| f.to_uppercase().chain(c).collect())
            .unwrap_or_default()
    }
    let mut files: std::collections::BTreeMap<String, Vec<String>> = Default::default();
    fn walk(dir: &Path, out: &mut std::collections::BTreeMap<String, Vec<String>>) {
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(&p, out);
            } else if p.extension().is_some_and(|x| x == "rs") {
                let name = p.file_name().unwrap().to_string_lossy().to_string();
                out.entry(name)
                    .or_default()
                    .push(std::fs::read_to_string(&p).unwrap());
            }
        }
    }
    // The crates of the engine and the modules: the methods of this build are theirs.
    for dir in ["engine/crates", "modules"] {
        walk(&program().join(dir), &mut files);
    }
    let app = app();
    let names: BTreeSet<String> = app
        .rpc_methods()
        .map(|m| m.name().to_string())
        .chain(server::usecases::methods().map(|m| m.name().to_string()))
        .collect();
    let mut bad = Vec::new();
    for name in &names {
        let segs: Vec<&str> = name.split('.').collect();
        let tail = &segs[1..];
        let file = format!(
            "{}.rs",
            tail.iter().map(|s| snake(s)).collect::<Vec<_>>().join("_")
        );
        let plain: String = tail.iter().map(|s| upper(s)).collect();
        let types = [plain.clone(), format!("{}{plain}", upper(segs[0]))];
        let found = files.get(&file).is_some_and(|sources| {
            sources.iter().any(|src| {
                types.iter().any(|t| {
                    [
                        "Trial",
                        "Computation",
                        "Query",
                        "Command",
                        "Job",
                        "Admin",
                        "ServerUseCase",
                        "Artifact",
                    ] // `ServerUseCase`
                    .iter()
                    .any(|k| src.contains(&format!("{k} for {t} {{")))
                })
            })
        });
        if !found {
            bad.push(format!("{name}: {file}, {} або {}", types[0], types[1]));
        }
    }
    assert!(
        bad.is_empty(),
        "файл і тип use case — за назвою методу:\n{}",
        bad.join("\n")
    );
}

/// The interface plumbing of `x-audience: CLIENT`: the methods only the interface calls.
const CLIENT_METHODS: &[&str] = &[
    "choice.links.calculate",
    "presence.set",
    "setup.draft.get",
    "setup.profileDefault.get",
    "setup.draft.set",
    // «Підсумок» and the control of 00 of the wizard: the dry run of `org.create`
    "setup.preview",
    "setup.taxOption.list",
    // The balance tables of the wizard: accounts, sides and the rows a module requests.
    "setup.balanceTables.get",
    "ui.prefs.get",
    "ui.prefs.set",
    // The step of a long write: the queue of the server and the engine drive it; a caller starts
    // the task by its method and follows it by `job.get`.
    "job.step",
];

/// The extensions of every Method Object have sensible values: `x-audience`, `x-stability` and
/// `x-since` are everywhere; `x-paging` is exactly on the methods that page and names their params
/// and result fields; `x-workflow` names methods of the build, with symmetric inverses and
/// read-only previews, and every `*.preview` is the preview of some action; the title templates of
/// long calls name params of their methods.
#[test]
fn extensions_are_sensible() {
    use engine::usecase::{API_BASELINE, API_NEXT, describe};
    let app = app();
    let doc = openrpc::document(&app);
    let methods = doc.openrpc["methods"].as_array().unwrap();
    let by_name = |n: &str| methods.iter().find(|m| m["name"] == n);
    let guides: BTreeSet<String> = discovery::guides(&doc)
        .iter()
        .map(|g| g.topic.clone())
        .collect();
    let mut bad = Vec::new();
    let mut previews_of = BTreeSet::new();
    for m in methods {
        let name = m["name"].as_str().unwrap();
        let audience = m["x-audience"].as_str().unwrap_or_default();
        let client = CLIENT_METHODS.contains(&name);
        if audience != if client { "CLIENT" } else { "PUBLIC" } {
            bad.push(format!("{name}: x-audience {audience}"));
        }
        let stability = m["x-stability"].as_str().unwrap_or_default();
        // The simulator of the tax invoice register stands in for the real ЄРПН.
        let beta = name.contains("erpn");
        if stability != if beta { "BETA" } else { "STABLE" } {
            bad.push(format!("{name}: x-stability {stability}"));
        }
        let since = m["x-since"].as_str().unwrap_or_default();
        if since != API_BASELINE && since != API_NEXT {
            bad.push(format!("{name}: x-since {since}"));
        }
        let params: BTreeSet<&str> = m["params"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|p| p["name"].as_str())
            .collect();
        let pages = params.contains("limit")
            && ["offset", "cursor", "fromId"]
                .iter()
                .any(|p| params.contains(p));
        match (&m["x-paging"], pages) {
            (Value::Null, false) => {}
            (Value::Null, true) => bad.push(format!("{name}: сторінки без x-paging")),
            (paging, _) => {
                let cursor = paging["cursor"].as_str().unwrap_or("offset");
                for p in ["limit", cursor] {
                    if !params.contains(p) {
                        bad.push(format!("{name}: x-paging без параметра {p}"));
                    }
                }
                let field = paging["next"]
                    .as_str()
                    .or(paging["total"].as_str())
                    .unwrap_or_default();
                if m["result"]["schema"]["properties"].get(field).is_none() {
                    bad.push(format!("{name}: x-paging — результат без поля {field}"));
                }
            }
        }
        let w = &m["x-workflow"];
        let named = ["requires", "next"]
            .iter()
            .flat_map(|k| w[*k].as_array().cloned().unwrap_or_default())
            .chain(["inverse", "preview"].iter().map(|k| w[*k].clone()))
            .filter_map(|v| v.as_str().map(str::to_string));
        for other in named {
            if by_name(&other).is_none() {
                bad.push(format!("{name}: x-workflow — немає методу {other}"));
            }
        }
        if let Some(inverse) = w["inverse"].as_str()
            && by_name(inverse).is_some_and(|i| i["x-workflow"]["inverse"] != name)
        {
            bad.push(format!("{name}: зворотний {inverse} не називає {name}"));
        }
        if let Some(preview) = w["preview"].as_str() {
            previews_of.insert(preview.to_string());
            if by_name(preview).is_some_and(|p| p["x-kind"] != "QUERY") {
                bad.push(format!("{name}: перегляд {preview} щось записує"));
            }
        }
        for g in w["guides"].as_array().into_iter().flatten() {
            if !g.as_str().is_some_and(|g| guides.contains(g)) {
                bad.push(format!("{name}: x-workflow.guides — немає рецепта {g}"));
            }
        }
    }
    for m in methods {
        let name = m["name"].as_str().unwrap();
        if name.ends_with(".preview")
            && !previews_of.contains(name)
            && m["x-workflow"]["next"].as_array().is_none_or(Vec::is_empty)
        {
            bad.push(format!(
                "{name}: перегляд без дії (preview іншого методу або next)"
            ));
        }
    }
    // The titles of long calls («Сервер виконує: …») name params of their methods.
    let titles = app
        .rpc_methods()
        .filter_map(|m| Some((m.name().to_string(), m.info().title.clone()?)))
        .chain(
            server::usecases::methods()
                .filter_map(|m| Some((m.name().to_string(), m.info().title.clone()?))),
        );
    let mut titled = 0;
    for (name, template) in titles {
        titled += 1;
        let params: BTreeSet<&str> = by_name(&name)
            .and_then(|m| m["params"].as_array())
            .into_iter()
            .flatten()
            .filter_map(|p| p["name"].as_str())
            .collect();
        for (param, format) in describe::title_placeholders(&template) {
            if !params.contains(param.as_str()) {
                bad.push(format!("{name}: TITLE — немає параметра {param}"));
            }
            if !describe::TITLE_FORMATS.contains(&format.as_str()) {
                bad.push(format!("{name}: TITLE — невідомий формат {format}"));
            }
        }
    }
    assert!(titled >= 15, "titles: {titled}");
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// Checks the model of a method over the whole `rpc.discover` of the build, with no list of
/// exceptions. `x-kind` is one of the four; `QUERY` ⇔ `x-effect: NONE`, and then `x-speed` is there
/// (`x-speedRule` exactly with `DEPENDS_ON_PARAMS`). Every method that writes says who may dry-run
/// it (`x-dryRun`) and what it returns (`x-receipt`; the engine by `Command`, the server by
/// `ServerUseCase::RECEIPT`). `x-dryRun`, `x-confirmText`, `x-irreversible`, `x-blocksOthers` and
/// `x-hold` appear only on a method that writes; `x-blocksOthers` exactly with a long `x-hold`
/// (M6); a `JOB` is never run dry. `x-irreversible` (only for what cannot be undone the ordinary
/// way) is a reason from the closed set, always with its question, and only where the database or
/// the server as a whole, the access or the outside world changes (`x-effect` `ADMIN`, `ACCESS`,
/// `EXTERNAL`): unposting, closing a month and marking for deletion are undone by another call and
/// have only the question. `ADMIN` ⇔ `x-effect: ADMIN`; every code is explained in `x-conventions`;
/// the removed extensions are gone, and the tags say `x-tagKind`.
#[test]
fn the_method_model_is_consistent() {
    let app = app();
    let doc = openrpc::document(&app);
    let d = &doc.openrpc;
    let explained = |ext: &str, code: &str| {
        d["x-conventions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["code"] == ext && c["values"][code].is_string())
    };
    let mut bad = Vec::new();
    let mut kinds = BTreeMap::<String, usize>::new();
    for m in d["methods"].as_array().unwrap() {
        let name = m["name"].as_str().unwrap();
        let kind = m["x-kind"].as_str().unwrap_or("");
        let effect = m["x-effect"].as_str().unwrap_or("");
        *kinds.entry(kind.to_string()).or_default() += 1;
        if !["QUERY", "COMMAND", "JOB", "ADMIN"].contains(&kind) {
            bad.push(format!("{name}: x-kind «{kind}»"));
        }
        if !explained("x-kind", kind) || !explained("x-effect", effect) {
            bad.push(format!(
                "{name}: x-kind {kind} чи x-effect {effect} без пояснення"
            ));
        }
        // A query changes nothing, and whatever changes nothing is a query or a computation in
        // parts (a task that holds the writer as a computation).
        let computes = kind == "JOB" && m["x-holdsWriter"] == "COMPUTATION";
        if (kind == "QUERY") != (effect == "NONE" && !computes) {
            bad.push(format!("{name}: x-kind {kind} і x-effect {effect}"));
        }
        if (kind == "ADMIN") != (effect == "ADMIN") {
            bad.push(format!("{name}: x-kind {kind} і x-effect {effect}"));
        }
        let speed = m["x-speed"].as_str();
        match (kind == "QUERY", speed) {
            (true, Some(s)) if explained("x-speed", s) => {}
            (true, s) => bad.push(format!("{name}: запит з x-speed {s:?}")),
            (false, Some(s)) => bad.push(format!("{name}: x-speed {s} у методу, що записує")),
            (false, None) => {}
        }
        if m.get("x-speedRule").is_some() != (speed == Some("DEPENDS_ON_PARAMS")) {
            bad.push(format!("{name}: x-speedRule і x-speed {speed:?}"));
        }
        for ext in [
            "x-dryRun",
            "x-irreversible",
            "x-confirmText",
            "x-blocksOthers",
            "x-hold",
        ] {
            if kind == "QUERY" && m.get(ext).is_some() {
                bad.push(format!("{name}: {ext} у запиту"));
            }
        }
        // Both have one source (M6): a long hold class blocks others.
        let long = m["x-hold"].as_str().is_some_and(|h| h.starts_with("LONG_"));
        if long != (m["x-blocksOthers"] == true) {
            bad.push(format!("{name}: x-blocksOthers і x-hold {}", m["x-hold"]));
        }
        if kind == "JOB" && m["x-dryRun"] != "NEVER" {
            bad.push(format!(
                "{name}: довга операція з пробним запуском {}",
                m["x-dryRun"]
            ));
        }
        for ext in ["x-dryRun", "x-receipt"] {
            if kind != "QUERY" && m.get(ext).is_none() {
                bad.push(format!("{name}: {ext} немає, а метод записує"));
            }
        }
        if let Some(why) = m.get("x-irreversible") {
            if !m["x-confirmText"].is_string() {
                bad.push(format!("{name}: x-irreversible без x-confirmText"));
            }
            if !why.as_str().is_some_and(|c| explained("x-irreversible", c)) {
                bad.push(format!("{name}: x-irreversible {why} без пояснення"));
            }
            if !["ADMIN", "ACCESS", "EXTERNAL"].contains(&effect) {
                bad.push(format!(
                    "{name}: x-irreversible з x-effect {effect} — зміну даних відкочує інший виклик"
                ));
            }
        }
        if let Some(dry) = m.get("x-dryRun")
            && !dry.as_str().is_some_and(|c| explained("x-dryRun", c))
        {
            bad.push(format!("{name}: x-dryRun {dry}"));
        }
        if let Some(receipt) = m.get("x-receipt") {
            let code = receipt.as_str().unwrap_or("");
            if !explained("x-receipt", code) || (kind == "QUERY") != (code == "FILE") {
                bad.push(format!("{name}: x-kind {kind} і x-receipt {receipt}"));
            }
        }
        for gone in [
            "x-readOnly",
            "x-returnsDraft",
            "x-class",
            "x-confirm",
            "x-dryRunAccess",
        ] {
            if m.get(gone).is_some() {
                bad.push(format!("{name}: вилучене розширення {gone}"));
            }
        }
    }
    for t in d["components"]["tags"]
        .as_object()
        .into_iter()
        .flat_map(|t| t.values())
    {
        if t.get("x-kind").is_some() || !t["x-tagKind"].is_string() {
            bad.push(format!("тег {}: x-kind замість x-tagKind", t["name"]));
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
    assert!(
        kinds["QUERY"] > 100 && kinds["COMMAND"] > 50 && kinds["ADMIN"] > 3,
        "{kinds:?}"
    );
}

/// The registry of the extensions: every `x-*` of the document of the build, full and published, is
/// registered, is on its level and has a value of its shape, with no list of exceptions. (The table
/// of the extensions is the registry's own.)
#[test]
fn the_extensions_are_registered() {
    let app = app();
    let doc = openrpc::document(&app);
    let mut bad = extensions::problems(&doc.openrpc);
    bad.extend(extensions::problems(doc.published()));
    bad.sort();
    bad.dedup();
    assert!(bad.is_empty(), "{}", bad.join("\n"));

    // The crates that write a key as text (`kernel` and `regforms`, below `engine`, so without
    // `Ext`): every `"x-…"` in their code is a registered key, also on a path the build does not
    // take. `rpc-kit` writes its keys through `Kit`.
    let literal = regex::Regex::new(r#""(x-[A-Za-z]+)""#).unwrap();
    for krate in ["kernel", "regforms"] {
        let mut files = Vec::new();
        rust_files(
            &program().join("engine/crates").join(krate).join("src"),
            &mut files,
        );
        assert!(!files.is_empty(), "{krate}: no sources");
        for f in files {
            let text = std::fs::read_to_string(&f).unwrap();
            for c in literal.captures_iter(&text) {
                if extensions::Ext::of_key(&c[1]).is_none() {
                    bad.push(format!(
                        "{}: розширення {} не зареєстровано (openrpc/extensions.rs)",
                        named(&f),
                        &c[1]
                    ));
                }
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// The «Хто читає» column of the registry matches the code: every named reader reads the key, and
/// every key a reader reads names that reader. A key is read where the code of the reader names it:
/// its text in quotes (`"x-effect"`, `'x-effect'`) or, in Rust over the engine, its variant
/// (`Ext::Effect`). These do not count as code: comments, the `#[cfg(test)]` tail of a Rust file,
/// the folders `test`/`tests` and the registry files `extensions.rs` (they declare, not read). An
/// `x-…` text that the code of a reader names is a registered key (the client and the assistant
/// read only the keys of the registry), except where the reader speaks HTTP too
/// ([`extensions::Code::http`]: the server's content coding `x-gzip`).
#[test]
fn the_readers_of_the_extensions_read_them() {
    use extensions::{Consumer, Ext};
    let quoted = regex::Regex::new(r#"["'](x-[A-Za-z]+)["']"#).unwrap();
    let typed = regex::Regex::new(r"\bExt::([A-Z][A-Za-z]+)\b").unwrap();
    let owners: Vec<(Consumer, &str)> = Consumer::ALL
        .iter()
        .filter_map(|c| c.code().map(|code| (*c, code)))
        .flat_map(|(c, code)| code.paths.iter().map(move |p| (c, *p)))
        .collect();
    let mut reads: Vec<(Consumer, Vec<Ext>)> = Consumer::ALL
        .iter()
        .filter(|c| c.code().is_some())
        .map(|c| (*c, Vec::new()))
        .collect();
    let mut unknown = Vec::new();
    let mut files = BTreeSet::new();
    for (_, path) in &owners {
        let mut found = Vec::new();
        code_files(&in_program(path), &mut found);
        assert!(!found.is_empty(), "{path}: no code");
        files.extend(found);
    }
    for f in files {
        let rel = named(&f);
        // A file belongs to the reader whose path is its longest prefix.
        let owner = owners
            .iter()
            .filter(|(_, p)| rel.starts_with(*p))
            .max_by_key(|(_, p)| p.len())
            .map(|(c, _)| *c)
            .unwrap();
        let text = std::fs::read_to_string(&f).unwrap();
        let text = match text.find("#[cfg(test)]") {
            Some(i) if rel.ends_with(".rs") => &text[..i],
            _ => &text[..],
        };
        let code_of = owner.code().unwrap();
        let keys = &mut reads.iter_mut().find(|(c, _)| *c == owner).unwrap().1;
        for (n, line) in text.lines().enumerate() {
            let t = line.trim_start();
            if t.starts_with("//") || t.starts_with('*') || t.starts_with("/*") {
                continue;
            }
            for c in quoted.captures_iter(line) {
                match Ext::of_key(&c[1]) {
                    Some(e) => keys.push(e),
                    // The document does not have this key, so the reader would look for nothing. A
                    // key in the description of the assistant service is named through its type
                    // `Extension`, never as text.
                    None if !code_of.http => unknown.push(format!(
                        "{rel}:{}: читає {}, а його не зареєстровано (openrpc/extensions.rs)",
                        n + 1,
                        &c[1]
                    )),
                    None => {}
                }
            }
            if code_of.typed {
                for c in typed.captures_iter(line) {
                    keys.extend(Ext::ALL.iter().copied().find(|e| e.variant() == &c[1]));
                }
            }
        }
    }
    let mut bad = extensions::reader_problems(&reads);
    bad.extend(unknown);
    assert!(
        bad.is_empty(),
        "«Хто читає» реєстру (openrpc/extensions.rs) розходиться з кодом:\n{}",
        bad.join("\n")
    );
}

/// A retired key (`extensions::RETIRED`) is named neither in the living documentation of the
/// program (every `README.md` and `AGENTS.md` in its tree, `rpc_kit::extensions::living_docs`) nor
/// in the code of the readers and the generator, so that whoever reads them as current does not
/// look for it. There is no list of exceptions: a record keeps the old name by being a record. The
/// golden test `api_docs_repo::the_retired_extensions_are_named_in_no_document` covers the living
/// documents of the monorepo outside the program.
#[test]
fn the_retired_extensions_are_named_nowhere() {
    use extensions::Consumer;
    let root = program();
    let mut files = rpc_kit::extensions::living_docs(&root);
    assert!(files.len() > 20, "living docs: {}", files.len());
    let mut code = Vec::new();
    for path in Consumer::ALL
        .iter()
        .filter_map(|c| c.code())
        .flat_map(|c| c.paths.iter().copied())
        .chain([
            "engine/crates/engine/src/platform/api",
            "engine/crates/rpc-kit/src",
            "engine/crates/kernel/src",
            "engine/crates/regforms/src",
        ])
    {
        let before = code.len();
        code_files(&in_program(path), &mut code);
        assert!(code.len() > before, "{path}: no code");
    }
    code.sort();
    code.dedup();
    files.extend(code);
    let bad = rpc_kit::extensions::retired_problems(&root, &files, extensions::RETIRED);
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// The `.rs` files under `dir`.
fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() {
            rust_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

/// The code files (`.rs`, `.dart`, `.js`) of `dir` (or `dir` itself), without the folders
/// `test`, `tests`, `node_modules` and the registry files `extensions.rs`.
fn code_files(dir: &Path, out: &mut Vec<PathBuf>) {
    if dir.is_file() {
        out.push(dir.to_path_buf());
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        let p = e.path();
        let name = e.file_name().to_string_lossy().into_owned();
        if p.is_dir() {
            if !matches!(name.as_str(), "test" | "tests" | "node_modules" | "target") {
                code_files(&p, out);
            }
        } else if name != "extensions.rs"
            && p.extension()
                .is_some_and(|x| x == "rs" || x == "dart" || x == "js")
        {
            out.push(p);
        }
    }
}

/// The budgets of the API levels hold for the composition of an edition, not only for the open
/// build: this runs the open build and the open build with `mod-template`, a regulated module of
/// another edition.
#[test]
fn discovery_fits_the_budgets() {
    let edition = server::Composition::of(&edition_community::EDITION)
        .with_module("mod-template", &mod_template::TemplateModule);
    for (name, composition) in [("open", open_build()), ("open + mod-template", edition)] {
        eprintln!("the composition: {name}");
        fits_the_budgets(&app_of(&composition));
    }
}

fn fits_the_budgets(app: &engine::App) {
    let doc = openrpc::document(app);
    let d = &doc.openrpc;
    let total = size(doc.published());
    let overview = serde_json::to_value(discovery::overview(&doc)).unwrap();
    // The largest text of a level as the agent reads it through a channel: never over the limit of
    // the channel, which is for the answers of the data.
    let mut texts = vec![(channel_text(&overview), "api.overview".to_string())];
    eprintln!(
        "rpc.discover: {total} B compact (full, without the shared schemas: {} B); api.overview: {} B",
        size(d),
        size(&overview)
    );
    // The full document has the schema of every result, the bodies by type, the regulated reports
    // and the examples. 4 МБ is only a ceiling against runaway growth: agents read the document by
    // levels (api.overview, api.module, api.method; the budgets below are the contract). The
    // calculation rules are not in the published form (`openrpc::UNPUBLISHED_SCHEMAS`):
    // `api.schema` serves each one, and `x-model.calcRules` lists them.
    assert!(total <= 4096 * 1024, "rpc.discover ≤ 4 МБ: {total}");
    // The overview: the modules and namespaces with their short names, the conventions, the errors,
    // the counts of the methods and the recipes that only read first.
    assert!(
        size(&overview) <= 16 * 1024 + 832,
        "api.overview ≤ 16,8125 КБ: {}",
        size(&overview)
    );
    // Every module and every namespace answers within its budgets for SUMMARY and FULL (FULL ≤ 96
    // КБ; the engine is bigger than that, so it answers FULL namespace by namespace).
    let mut worst = Vec::new();
    let codes = d["x-modules"]
        .as_array()
        .unwrap()
        .iter()
        .chain(d["x-namespaces"].as_array().unwrap())
        .map(|m| m["code"].as_str().unwrap().to_string())
        .collect::<BTreeSet<_>>();
    for code in &codes {
        let summary = discovery::module(&doc, code, false).unwrap();
        texts.push((channel_text(&summary), format!("api.module {code}")));
        // The SUMMARY of a module lists its methods, one line each; the engine's is the largest.
        // The budget is raised only by the measured new surface, and the summaries for the
        // developer are shortened first.
        assert!(
            size(&summary) <= 29 * 1024 + 1408,
            "api.module {code} SUMMARY: {}",
            size(&summary)
        );
        let full = discovery::module(&doc, code, true).unwrap();
        texts.push((channel_text(&full), format!("api.module {code} FULL")));
        assert!(
            size(&full) <= discovery::MODULE_FULL_BUDGET,
            "api.module {code} FULL: {}",
            size(&full)
        );
        if full["fullByNamespace"] == true {
            // The namespaces it points to give the Method Objects, and together they are all of its
            // methods.
            let mut methods = 0;
            let mut apart = 0;
            // A namespace opens as `ns.<code>`: the bare `closing` is the module of the profit tax.
            for ns in full["namespaces"].as_array().unwrap() {
                let ns_code = format!("ns.{}", ns["code"].as_str().unwrap());
                // A namespace with its own level: its methods are not in the module's list.
                if ns["level"].as_str() == Some(ns_code.as_str()) {
                    apart += ns["methods"].as_u64().unwrap() as usize;
                }
                let part = discovery::module(&doc, &ns_code, true).unwrap();
                methods += part["openrpc"]["methods"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter(|m| m["x-module"] == code.as_str())
                    .count();
            }
            assert_eq!(
                methods,
                full["methods"].as_array().unwrap().len() + apart,
                "{code}"
            );
        } else {
            assert!(
                full["openrpc"]["methods"].is_array(),
                "api.module {code} FULL"
            );
        }
        worst.push((size(&full), code.clone()));
    }
    worst.sort();
    eprintln!(
        "api.module FULL, largest: {:?}",
        worst.iter().rev().take(3).collect::<Vec<_>>()
    );
    // The engine is split: the overview lists its namespaces with their owners.
    let engine = discovery::module(&doc, "engine", true).unwrap();
    assert_eq!(engine["fullByNamespace"], true, "{}", engine["next"]);
    let listed: BTreeSet<&str> = overview["namespaces"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n["code"].as_str().unwrap())
        .collect();
    for ns in [
        "doc",
        "catalog",
        "report",
        "integrity",
        "closing",
        "meta",
        "period",
    ] {
        assert!(listed.contains(ns), "api.overview.namespaces: {ns}");
        assert!(
            d["components"]["tags"][format!("ns.{ns}")]["description"].is_string(),
            "tag ns.{ns}"
        );
    }
    for m in d["methods"].as_array().unwrap() {
        let name = m["name"].as_str().unwrap();
        let v = discovery::method(&doc, name).unwrap();
        texts.push((channel_text(&v), format!("api.method {name}")));
        // `policy.set` and `policy.get` include the schema of every option of the accounting
        // policy, with the metadata of every key and the labels and hints of the form.
        let budget = if matches!(name, "policy.set" | "policy.get") {
            30
        } else {
            24
        };
        assert!(size(&v) <= budget * 1024, "api.method {name}: {}", size(&v));
    }
    for key in d["components"]["schemas"].as_object().unwrap().keys() {
        let reference = if key.contains(':') {
            key.clone()
        } else {
            format!("schema:{key}")
        };
        let v = discovery::schema(&doc, &reference, Some("POST")).unwrap();
        texts.push((channel_text(&v), format!("api.schema {reference}")));
        // The draft of a new organization and the policy include every option of the accounting
        // policy with its labels and hints; the profit tax declaration includes the «у тому числі»
        // rows of the appendix ДІЯ, with the services of non-residents and the interest to other
        // persons (пп. 135.2.1.4 and 135.2.1.9.4 ПКУ; measured 42 927 bytes); the calculation rule
        // of the indexation includes the schema of a trace with every kind of source.
        let budget = match reference.as_str() {
            "schema:OrgSetupDraft" => 37,
            "schema:Policy" => 40,
            "regform:J0100130" => 42,
            "calcRule:payroll.indexation" => 33,
            _ => 32,
        };
        assert!(
            size(&v) <= budget * 1024,
            "api.schema {reference}: {}",
            size(&v)
        );
    }
    // The limit is 6 КБ at limit 10, for an accountant's question too: recipes come with their
    // summaries, reports with their params, and every response with the hint about the data.
    for query in [
        "податкова накладна",
        "Який у мене дохід з початку 2026 року для ліміту єдиного податку?",
        "Скільки грошей нам заплатив ТОВ «Альфа-Маркет» з початку 2026 року?",
        "сальдо рахунку",
        "зарплата",
    ] {
        let search = discovery::search(&doc, query, 10, &[], None);
        let found = serde_json::to_value(&search).unwrap();
        texts.push((channel_text(&found), format!("api.search «{query}»")));
        let bytes = size(&found);
        eprintln!("api.search «{query}»: {bytes} B");
        assert!(bytes <= 6 * 1024, "api.search «{query}» ≤ 6 КБ: {bytes}");
    }
    let list = discovery::guide(&doc, None).unwrap();
    assert!(size(&list) <= 6 * 1024, "api.guide: {}", size(&list));
    // The instruction for an agent goes into its context whole, so it is limited to 6 КБ (the
    // connection methods of the channels of another edition are covered by its own tests).
    {
        let transport = prompt::Transport::Http;
        let p = serde_json::to_value(prompt::prompt(&doc, transport)).unwrap();
        eprintln!("api.prompt {transport:?}: {} B", size(&p));
        assert!(
            size(&p) <= PROMPT_BUDGET,
            "api.prompt {transport:?} ≤ 6 КБ: {}",
            size(&p)
        );
    }
    texts.push((channel_text(&list), "api.guide".to_string()));
    for g in discovery::guides(&doc) {
        let v = discovery::guide(&doc, Some(&g.topic)).unwrap();
        assert!(size(&v) <= 16 * 1024, "api.guide {}: {}", g.topic, size(&v));
        texts.push((channel_text(&v), format!("api.guide {}", g.topic)));
    }
    texts.sort();
    let largest = texts.iter().rev().take(3).collect::<Vec<_>>();
    eprintln!(
        "the text through a channel, largest: {largest:?} (the limit {CHANNEL_TEXT_LIMIT} B)"
    );
    let (bytes, what) = texts.last().unwrap();
    assert!(
        *bytes <= CHANNEL_TEXT_LIMIT,
        "{what}: {bytes} B of text through a channel, over the limit of the channel {CHANNEL_TEXT_LIMIT} B"
    );
}

/// The budget of an `api.prompt` answer (6 КБ of compact JSON).
const PROMPT_BUDGET: usize = 6 * 1024;

/// A validator for `schema`, whose `$ref`s point into the components of the document.
fn validator(doc: &ApiDocument, schema: &Value) -> jsonschema::Validator {
    let root =
        json!({"allOf": [schema], "components": {"schemas": doc.openrpc["components"]["schemas"]}});
    jsonschema::options()
        .with_draft(jsonschema::Draft::Draft7)
        .build(&root)
        .unwrap_or_else(|e| panic!("schema compiles: {e}"))
}

#[track_caller]
fn assert_matches(doc: &ApiDocument, schema: &Value, value: &Value, what: &str) {
    let v = validator(doc, schema);
    let errors: Vec<String> = v
        .iter_errors(value)
        .take(5)
        .map(|e| format!("{e} at {}", e.instance_path()))
        .collect();
    assert!(errors.is_empty(), "{what}: {}", errors.join("; "));
}

/// One JSON-RPC call through the engine's dispatcher.
fn call(
    app: &engine::App,
    conn: &mut rusqlite::Connection,
    method: &str,
    params: Value,
) -> Result<Value, Value> {
    let out = app.handle_value(
        conn,
        json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}),
    );
    let response = out.response.expect("a response");
    match response.get("error") {
        Some(e) => Err(e.clone()),
        None => Ok(response["result"].clone()),
    }
}

/// The params of a Method Object as one object: its Content Descriptors (by-name).
fn params_schema(method: &Value) -> Value {
    let mut properties = serde_json::Map::new();
    let mut required = Vec::new();
    for p in method["params"].as_array().unwrap() {
        let name = p["name"].as_str().unwrap().to_string();
        if p["required"] == true {
            required.push(json!(name));
        }
        properties.insert(name, p["schema"].clone());
    }
    json!({"type": "object", "properties": properties, "required": required})
}

fn method_of<'a>(doc: &'a ApiDocument, name: &str) -> &'a Value {
    doc.openrpc["methods"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["name"] == name)
        .unwrap_or_else(|| panic!("{name} in the document"))
}

#[test]
fn discovery_through_the_dispatcher() {
    let app = app();
    let doc = openrpc::document(&app);
    let mut conn = app.open_in_memory().unwrap();
    let mut c = |m: &str, p: Value| call(&app, &mut conn, m, p);
    let overview = c("api.overview", json!({})).unwrap();
    assert_eq!(overview["apiHash"], json!(doc.hash));
    assert_eq!(overview["system"]["name"], "virno");
    assert!(
        overview["modules"]
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m["code"] == "vat")
    );
    // An artifact (`engine::artifacts`): the tag of the answer, not `apiHash`, is «not modified».
    let tagged = c("api.overview", json!({"ifNoneMatch": doc.hash})).unwrap();
    assert_eq!(tagged["value"], overview, "apiHash is no tag of the answer");
    let tag = tagged["etag"].clone();
    assert_eq!(
        c("api.overview", json!({"ifNoneMatch": tag})).unwrap(),
        json!({"notModified": true, "etag": tag})
    );
    let vat = c("api.module", json!({"code": "vat"})).unwrap();
    assert_eq!(vat["kind"], "MODULE");
    assert!(
        vat["methods"]
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m["name"] == "vat.taxInvoice.generate")
    );
    let docs = c("api.module", json!({"code": "doc", "detail": "FULL"})).unwrap();
    assert_eq!(docs["kind"], "NAMESPACE");
    // An area of a module (`Manifest::area`): «Кадри» of `payroll`.
    let hr = c("api.module", json!({"code": "hr"})).unwrap();
    assert_eq!(hr["kind"], "AREA");
    assert_eq!(hr["label"], "Кадри");
    let hr_methods = hr["methods"].as_array().unwrap();
    assert!(!hr_methods.is_empty());
    assert!(
        hr_methods
            .iter()
            .all(|m| m["name"].as_str().unwrap().starts_with("hr."))
    );
    let hr_docs = hr["model"]["documentTypes"].as_array().unwrap();
    assert!(hr_docs.iter().any(|d| d["code"] == "hr.hire"), "{hr:#}");
    assert!(!hr_docs.iter().any(|d| d["code"] == "payroll.accrual"));
    assert_eq!(
        doc.openrpc["components"]["tags"]["ns.hr"]["x-tagKind"],
        "AREA"
    );
    // The area gives the tag, and the method gives its prefix (`x-area` is retired; see the
    // registry).
    assert_eq!(method_of(&doc, "hr.event.list")["x-namespace"], "hr");
    assert!(method_of(&doc, "hr.event.list").get("x-area").is_none());
    assert!(docs["openrpc"]["components"]["schemas"]["Document"].is_object());
    // `closing`: the module (profit tax, year-end documents) lists its own methods and names the
    // namespace of the engine with the same code (closing of the month and the year). `ns.closing`
    // is the namespace alone (the counts of the overview still hold).
    let closing = c("api.module", json!({"code": "closing"})).unwrap();
    let names: Vec<&str> = closing["methods"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["name"].as_str().unwrap())
        .collect();
    assert!(!names.contains(&"closing.month.close"), "{names:?}");
    assert!(names.contains(&"profitTax.declaration.get"), "{names:?}");
    assert_eq!(closing["alsoNamespace"]["code"], "closing", "{closing}");
    let only = c("api.module", json!({"code": "ns.closing"})).unwrap();
    assert_eq!(only["kind"], "NAMESPACE");
    assert!(
        only["methods"]
            .as_array()
            .unwrap()
            .iter()
            .all(|m| m["name"].as_str().unwrap().starts_with("closing."))
    );
    let engine = c("api.module", json!({"code": "engine", "detail": "FULL"})).unwrap();
    assert_eq!(engine["fullByNamespace"], true);
    assert!(engine.get("openrpc").is_none());
    assert!(
        engine["namespaces"]
            .as_array()
            .unwrap()
            .iter()
            .any(|n| n["code"] == "doc")
    );
    let e = c("api.module", json!({"code": "vatt"})).unwrap_err();
    assert_eq!(e["code"], 1004);
    assert!(e["message"].as_str().unwrap().contains("vat"), "{e}");
    let post = c("api.method", json!({"name": "doc.post"})).unwrap();
    assert_eq!(post["method"]["name"], "doc.post");
    assert_eq!(post["method"]["x-effect"], "LEDGER");
    assert!(post["components"]["schemas"]["Id"].is_object());
    assert!(post["errorHints"]["INTEGRITY"]["next"].is_string());
    let close = c("api.method", json!({"name": "closing.month.close"})).unwrap();
    // Closing a month asks the user, but reopening it undoes it, so it is not irreversible.
    assert!(close["method"].get("x-irreversible").is_none());
    assert!(close["method"]["x-confirmText"].is_string());
    let body = c(
        "api.schema",
        json!({"ref": "doc:trade.sales_invoice", "purpose": "POST"}),
    )
    .unwrap();
    assert_eq!(
        body["schema"]["properties"]["type"]["const"],
        "trade.sales_invoice"
    );
    assert!(
        body["schema"]["properties"]["header"]["required"].is_array(),
        "{body}"
    );
    let amount = c("api.schema", json!({"ref": "schema:Amount"})).unwrap();
    assert_eq!(amount["schema"]["x-scale"], 2);
    let err = c("api.schema", json!({"ref": "error:PERIOD_LOCKED"})).unwrap();
    assert_eq!(err["error"]["code"], 1002);
    assert_eq!(
        c("api.schema", json!({"ref": "doc:nope"})).unwrap_err()["code"],
        1004
    );
    let found = c("api.search", json!({"query": "податкова накладна"})).unwrap();
    let refs: Vec<&str> = found["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["ref"].as_str().unwrap())
        .collect();
    assert!(refs.contains(&"doc:vat.tax_invoice"), "{refs:?}");
    let pn = c(
        "api.search",
        json!({"query": "ПН", "kinds": ["DOCUMENT_TYPE"]}),
    )
    .unwrap();
    assert_eq!(pn["items"][0]["ref"], "doc:vat.tax_invoice", "{pn}");
    let guides = c("api.guide", json!({})).unwrap();
    let listed = guides["items"].as_array().unwrap();
    assert!(listed.len() >= 21);
    // `readOnly` is computed: every step of such a recipe calls a method with `x-effect: NONE`.
    for item in listed {
        let topic = item["topic"].as_str().unwrap();
        let recipe = c("api.guide", json!({"topic": topic})).unwrap();
        let reads = recipe["guide"]["steps"]
            .as_array()
            .unwrap()
            .iter()
            .all(|s| method_of(&doc, s["call"].as_str().unwrap())["x-effect"] == "NONE");
        assert_eq!(item["readOnly"], json!(reads), "{topic}");
        assert_eq!(recipe["readOnly"], json!(reads), "{topic}");
    }
    let reading: Vec<&str> = listed
        .iter()
        .filter(|i| i["readOnly"] == true)
        .map(|i| i["topic"].as_str().unwrap())
        .collect();
    for topic in [
        "getting_started",
        "receivables_payables",
        "cash_position",
        "payroll_summary",
        "taxes_due",
        "month_status",
        "sales_overview",
        "trial_balance",
    ] {
        assert!(reading.contains(&topic), "{topic} лише читає: {reading:?}");
    }
    for topic in ["post_sale", "close_month", "payroll_month"] {
        assert!(!reading.contains(&topic), "{topic} записує");
    }
    // The overview names the read-only recipes first, then the everyday tasks.
    let named = overview["guides"].as_array().unwrap();
    let read_first = reading.len().min(discovery::OVERVIEW_READ_GUIDES);
    assert_eq!(
        named.len(),
        read_first + discovery::OVERVIEW_DAILY_GUIDES,
        "{named:?}"
    );
    for (i, g) in named.iter().enumerate() {
        assert_eq!(
            g["readOnly"] == true,
            i < read_first,
            "api.overview.guides[{i}]: {g}"
        );
        assert_eq!(
            reading.contains(&g["topic"].as_str().unwrap()),
            i < read_first,
            "{g}"
        );
    }
    // rpc.discover is the OpenRPC document itself
    let discovered = c("rpc.discover", json!({})).unwrap();
    assert_eq!(&discovered, doc.published());
    assert_eq!(
        openrpc::compact::expand(&discovered),
        openrpc::published_content(&doc.openrpc)
    );
    let sale = c("api.guide", json!({"topic": "post_sale"})).unwrap();
    assert_eq!(sale["guide"]["module"], "trade");
    // The params are validated as in every use case: all field errors are reported at once.
    let bad = c("api.search", json!({"limit": 500, "kinds": ["X"]})).unwrap_err();
    assert_eq!(bad["code"], 1001);
    assert_eq!(
        bad["data"]["messages"].as_array().unwrap().len(),
        3,
        "{bad}"
    );
    // The results match the schemas the document declares for them.
    for (name, value) in [
        ("api.overview", &overview),
        ("api.module", &vat),
        ("api.method", &post),
        ("api.search", &found),
        ("api.guide", &sale),
        ("api.module", &engine),
        ("rpc.discover", &discovered),
    ] {
        assert_matches(
            &doc,
            &method_of(&doc, name)["result"]["schema"],
            value,
            name,
        );
    }
}

/// `api.prompt`: the instruction for an LLM agent is generated from the API description of the
/// build. It names only methods and recipes the build has, offers exactly the read-only recipes,
/// and repeats the conventions of `x-conventions` and the safety rules. `HTTP` keeps the
/// placeholders for the client, and a build without channels has no other connection method.
#[test]
fn the_prompt_names_only_what_the_build_has() {
    let app = app();
    let doc = openrpc::document(&app);
    let mut conn = app.open_in_memory().unwrap();
    let methods: BTreeSet<&str> = doc.openrpc["methods"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["name"].as_str().unwrap())
        .collect();
    let guides = discovery::guides(&doc);
    let (reading, writing): (Vec<_>, Vec<_>) =
        guides.iter().partition(|g| discovery::reads_only(&doc, g));
    assert!(
        reading.len() >= 8,
        "recipes that only read: {}",
        reading.len()
    );
    let method_like = regex::Regex::new(r"\b[a-z][A-Za-z]*(?:\.[a-z][A-Za-z]*){1,2}\b").unwrap();
    let snake = regex::Regex::new(r"\b[a-z]+(?:_[a-z]+)+\b").unwrap();
    let conventions: Vec<&str> = doc.openrpc["x-conventions"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| {
            ["params_by_name", "decimals", "dates", "references"]
                .contains(&c["code"].as_str().unwrap())
        })
        .map(|c| c["text"].as_str().unwrap())
        .collect();
    assert_eq!(conventions.len(), 4);
    {
        let transport = prompt::HTTP;
        let p = call(
            &app,
            &mut conn,
            "api.prompt",
            json!({"transport": transport}),
        )
        .unwrap();
        assert_eq!(p["apiHash"], json!(doc.hash));
        assert_matches(
            &doc,
            &method_of(&doc, "api.prompt")["result"]["schema"],
            &p,
            "api.prompt",
        );
        let text = p["text"].as_str().unwrap();
        // Every dotted name is a method of the build (`data.<field>` is a field of an error).
        let mut named = BTreeSet::new();
        for m in method_like.find_iter(text) {
            let name = m.as_str();
            if name.starts_with("data.") {
                continue;
            }
            assert!(
                methods.contains(name),
                "{transport}: «{name}» у тексті не є методом збірки"
            );
            named.insert(name);
        }
        // The ladder of discovery in its order, and the whole document is not to be loaded.
        let at = |what: &str| {
            text.find(what)
                .unwrap_or_else(|| panic!("{transport}: немає «{what}»"))
        };
        let ladder = [
            "1. api.overview",
            "2. api.guide {topic}",
            "api.search {query}",
            "3. api.module {code}",
            "4. api.method {name}",
            "5. api.schema {ref}",
            "rpc.discover не завантажуйте",
        ];
        assert!(
            ladder.windows(2).all(|w| at(w[0]) < at(w[1])),
            "{transport}: сходинки не по порядку"
        );
        for name in [
            "api.overview",
            "api.guide",
            "api.search",
            "api.method",
            "api.schema",
            "rpc.discover",
        ] {
            assert!(named.contains(name), "{transport}: {name}");
        }
        // The recipes: exactly those that only read, each with its label, in the order of
        // api.guide; a snake_case word is such a recipe.
        let mut last = 0;
        for g in &reading {
            let line = format!("- {} — {}", g.topic, g.label);
            let pos = at(&line);
            assert!(pos > last, "{transport}: {} не за порядком", g.topic);
            last = pos;
        }
        for g in &writing {
            assert!(
                !snake.find_iter(text).any(|m| m.as_str() == g.topic),
                "{transport}: рецепт {} записує, а текст його пропонує",
                g.topic
            );
        }
        for m in snake.find_iter(text) {
            let word = m.as_str();
            assert!(
                reading.iter().any(|g| g.topic == word),
                "{transport}: «{word}» — не рецепт для читання"
            );
        }
        // The text has the conventions as the document gives them, and the safety rules.
        for c in &conventions {
            assert!(text.contains(c), "{transport}: немає домовленості «{c}»");
        }
        // The rules of behaviour by their key phrase: a shorter text must keep each of them.
        for rule in [
            "лише через API",
            "кожне число — з відповіді сервера",
            "Чого API не показує — так і скажіть",
            "hiddenSections — кажіть «у мене немає доступу»",
            "available: false не викликайте",
            "обхідних шляхів не шукайте",
            "Не повторюйте виклик",
            "зупиніться й скажіть людині",
            "Токен «лише читання» виконує тільки методи з x-effect NONE",
            "x-confirmText",
            "x-irreversible",
            "після її згоди",
            "Ви дієте від імені людини, яка видала токен",
            "через ШІ-агента",
            "Помилка 1007",
            "READ_ONLY",
        ] {
            assert!(text.contains(rule), "{transport}: немає «{rule}»");
        }
        // No areas of personal data.
        assert!(!text.contains("PERSONAL_DATA"), "{transport}");
        // The text describes the system as api.overview does.
        let overview = discovery::overview(&doc);
        assert!(text.contains(&overview.system.summary), "{transport}");
        for how in [
            "POST {{url}}",
            "Authorization: Bearer {{token}}",
            r#"{"jsonrpc": "2.0", "id": 1, "method": "api.overview", "params": {}}"#,
        ] {
            assert!(text.contains(how), "HTTP: немає «{how}»");
        }
        // The first call of the text is a valid request.
        let first = text
            .lines()
            .find(|l| l.starts_with("{\"jsonrpc\""))
            .unwrap();
        let request: Value = serde_json::from_str(first).unwrap();
        assert_eq!(request["method"], "api.overview");
        assert_eq!(text.matches("{{").count(), 2, "only {{url}} and {{token}}");
    }
    // Checks the caching of the group and the validation of the params.
    let tagged = call(
        &app,
        &mut conn,
        "api.prompt",
        json!({"transport": "HTTP", "ifNoneMatch": "-"}),
    )
    .unwrap();
    let tag = tagged["etag"].clone();
    assert_eq!(
        call(
            &app,
            &mut conn,
            "api.prompt",
            json!({"transport": "HTTP", "ifNoneMatch": tag}),
        )
        .unwrap(),
        json!({"notModified": true, "etag": tag})
    );
    for bad in [json!({}), json!({"transport": "SSE"})] {
        let e = call(&app, &mut conn, "api.prompt", bad.clone()).unwrap_err();
        assert_eq!(e["code"], 1001, "{bad}: {e}");
        assert_eq!(e["data"]["messages"][0]["field"], "transport", "{e}");
    }
    // A build without channels accepts and names only one connection method, the program's own.
    let e = call(&app, &mut conn, "api.prompt", json!({"transport": "SSE"})).unwrap_err();
    assert_eq!(
        e["data"]["messages"][0]["message"],
        "Поле «Спосіб підключення»: недопустиме значення «SSE» (допустимі: HTTP)",
        "{e}"
    );
    let m = method_of(&doc, "api.prompt");
    let transport = m["params"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["name"] == "transport")
        .unwrap();
    assert_eq!(transport["schema"]["enum"], json!(["HTTP"]), "{transport}");
    // The use case checks the value itself: its rules take a string.
    assert_eq!(
        transport["x-livr"],
        json!(["required", "string"]),
        "{transport}"
    );
    assert_eq!(m["x-effect"], "NONE");
    assert_eq!(m["x-audience"], "PUBLIC");
}

/// In the app mode the levels of discovery need neither a database nor a session, like
/// `rpc.discover`.
#[tokio::test]
async fn discovery_in_the_app_mode_without_a_base() {
    let dir = tempfile::Builder::new()
        .prefix("oblik-api-")
        .tempdir()
        .unwrap();
    let state = server::app_mode::open_state(
        server::build_app_of(&edition_community::EDITION, None).unwrap(),
        server::paths::Layout::new(dir.path()),
        None,
        server::OriginPolicy::own_origin(17399),
        17399,
    )
    .unwrap();
    let body = json!({"jsonrpc": "2.0", "id": 1, "method": "api.overview", "params": {}});
    let out = state.dispatch(body.to_string()).await;
    let response = out.response.unwrap();
    assert!(response.get("error").is_none(), "{response}");
    assert_eq!(response["result"]["system"]["name"], "virno");
    let body = json!({"jsonrpc": "2.0", "id": 2, "method": "api.method", "params": {"name": "infobase.create"}});
    let response = state.dispatch(body.to_string()).await.response.unwrap();
    assert_eq!(
        response["result"]["method"]["x-module"], "server",
        "{response}"
    );
    assert_eq!(
        response["result"]["method"]["x-serverModes"],
        json!(["APP"])
    );
    // The same holds for the instruction for an agent: the user copies it before any database is
    // open.
    let body =
        json!({"jsonrpc": "2.0", "id": 3, "method": "api.prompt", "params": {"transport": "HTTP"}});
    let response = state.dispatch(body.to_string()).await.response.unwrap();
    assert!(response.get("error").is_none(), "{response}");
    assert!(
        response["result"]["text"]
            .as_str()
            .unwrap()
            .contains("POST {{url}}"),
        "{response}"
    );
}

/// The recipes in the order of a working day, each step run through the JSON-RPC dispatcher on the
/// database of the recipe's `demo` template. There is one database per template, so an earlier
/// recipe prepares a later one: `post_sale` gives `register_tax_invoices` its first event,
/// `receive_payment` its basis and `correct_closed_month` the document it corrects; `close_month`
/// closes the month that `correct_closed_month` reopens. `empty` is a new database without an
/// organization. A step that fails, an unmet `expect` or a result that does not match the schema of
/// its method fails the test with the topic and the step.
const RECIPE_DAY: &[&str] = &[
    "getting_started",
    // Questions answered by reading alone, on the database as the demo year left it: the debts, the
    // money, the payroll and taxes of December, the state of the months (January is open and not
    // ready to close: no payroll yet) and the sales of December.
    "receivables_payables",
    "cash_position",
    "payroll_summary",
    "taxes_due",
    "month_status",
    // «Перевірка обліку» of the previous month: the remarks, with nothing written.
    "review_period",
    "sales_overview",
    // The balance of an account, the payments of one customer, the vacation pay of one employee
    // (July of the demo year) and the income limit of a sole proprietor (in its own database,
    // demo_fop3).
    "account_balance",
    "counterparty_payments",
    "vacation_pay",
    "fop_income_limit",
    // (The «чому число таке» question, explain_amount, is a recipe of the Enterprise explanations
    // module, not of this build.)
    "create_counterparty",
    "purchase_goods",
    "post_sale",
    "receive_payment",
    "import_bank_statement",
    "register_tax_invoices",
    "trial_balance",
    "fixed_asset",
    "payroll_month",
    "vat_declaration",
    // Sets up the accountant's own slice of the books (a type of the user, its value and the rule
    // of the organization from the working day) before the closing locks the month.
    "enable_analytics",
    "close_month",
    "correct_closed_month",
    "close_year",
    // The generic chain for any type, on the database the day left: the last sale is returned on
    // the first open day (doc.new without a date).
    "create_document",
    "opening_balances",
];

#[test]
fn recipes_run_on_a_demo_base() {
    let app = app();
    let doc = openrpc::document(&app);
    let today = app.today();
    let guides = discovery::guides(&doc);
    let registered: BTreeSet<&str> = guides.iter().map(|g| g.topic.as_str()).collect();
    assert_eq!(
        registered,
        RECIPE_DAY.iter().copied().collect::<BTreeSet<_>>(),
        "every recipe runs once in RECIPE_DAY"
    );
    assert_eq!(registered.len(), RECIPE_DAY.len());
    let mut bases: std::collections::BTreeMap<String, rusqlite::Connection> =
        std::collections::BTreeMap::new();
    let mut failures = Vec::new();
    let mut sizes = Vec::new();
    let mut steps = 0;
    for topic in RECIPE_DAY {
        let g = guides.iter().find(|g| g.topic == *topic).unwrap();
        let conn = bases.entry(g.demo.clone()).or_insert_with(|| {
            let mut conn = app.open_in_memory().unwrap();
            if g.demo != "empty" {
                let seeded = call(
                    &app,
                    &mut conn,
                    "demo.seed",
                    json!({"template": g.demo, "year": 2026}),
                )
                .unwrap_or_else(|e| panic!("{}: demo.seed {}: {e}", g.topic, g.demo));
                assert_eq!(seeded["closedMonths"], 12, "{seeded}");
            }
            conn
        });
        let mut vars = Vars::for_date(today);
        let read_only = discovery::reads_only(&doc, g);
        for step in &g.steps {
            steps += 1;
            let at = format!("{} / «{}» ({})", g.topic, step.title, step.call);
            // A recipe is for agents: no interface plumbing.
            if method_of(&doc, &step.call)["x-audience"] != "PUBLIC" {
                failures.push(format!("{at}: метод не PUBLIC"));
            }
            let params = match vars.resolve(&step.params) {
                Ok(p) => p,
                Err(e) => {
                    failures.push(format!("{at}: {e}"));
                    break;
                }
            };
            // The params the recipe sends pass the Content Descriptors of the method (a document:
            // `DocumentInput` with the body of its type).
            let declared_params = params_schema(method_of(&doc, &step.call));
            let v = validator(&doc, &declared_params);
            let errors: Vec<String> = v
                .iter_errors(&params)
                .take(3)
                .map(|e| format!("{e} at {}", e.instance_path()))
                .collect();
            if !errors.is_empty() {
                failures.push(format!(
                    "{at}: параметри не відповідають схемі: {}",
                    errors.join("; ")
                ));
            }
            let result = match call(&app, conn, &step.call, params.clone()) {
                Ok(r) => r,
                Err(e) => {
                    let text = params.to_string();
                    let excerpt: String = text.chars().take(600).collect();
                    failures.push(format!("{at}: {excerpt} → {e}"));
                    break;
                }
            };
            for problem in unmet(step, &result) {
                let text = result.to_string();
                let excerpt: String = text.chars().take(1500).collect();
                failures.push(format!("{at}: {problem}\n  результат: {excerpt}"));
            }
            let declared = &method_of(&doc, &step.call)["result"];
            if declared["x-untyped"] != true {
                let v = validator(&doc, &declared["schema"]);
                let errors: Vec<String> = v
                    .iter_errors(&result)
                    .take(3)
                    .map(|e| format!("{e} at {}", e.instance_path()))
                    .collect();
                if !errors.is_empty() {
                    failures.push(format!(
                        "{at}: результат не відповідає схемі: {}",
                        errors.join("; ")
                    ));
                }
            }
            // A read-only recipe answers an accountant's question, so each of its responses on the
            // demo database fits the context of an agent. A method with a bigger response gets a
            // compact variant through a parameter; the response is never cut.
            if read_only && size(&result) > READ_STEP_BUDGET {
                failures.push(format!(
                    "{at}: відповідь {} Б понад бюджет кроку рецепта для читання ({READ_STEP_BUDGET} Б) — додайте стислий варіант параметром",
                    size(&result)
                ));
            }
            if read_only {
                sizes.push(format!("{} {}: {} Б", g.topic, step.call, size(&result)));
            }
            if std::env::var_os("RECIPES_TRACE").is_some() {
                let text = result.to_string();
                let excerpt: String = text.chars().take(2500).collect();
                eprintln!("{at}\n  → {excerpt}");
            }
            if let Err(e) = vars.save(step, &result) {
                failures.push(format!("{at}: {e}"));
                break;
            }
        }
    }
    eprintln!("recipes: {} topics, {steps} steps", guides.len());
    eprintln!(
        "answers of the recipes that only read:\n  {}",
        sizes.join("\n  ")
    );
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// The params of a step without the templates that no step has filled yet (after a stop, the access
/// of a step is checked on what the step names itself).
fn without_templates(v: &Value) -> Value {
    match v {
        Value::String(s) if s.contains('$') => Value::Null,
        Value::Array(items) => Value::Array(
            items
                .iter()
                .map(without_templates)
                .filter(|x| !x.is_null())
                .collect(),
        ),
        Value::Object(map) if map.keys().any(|k| k.starts_with('$')) => Value::Null,
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(k, x)| (k.clone(), without_templates(x)))
                .collect(),
        ),
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => v.clone(),
    }
}

/// What one role gets from one recipe, run step by step on its own copy of the demo database.
enum RoleRun {
    /// Every step answered.
    Done,
    /// A step was refused for the access (1007): its title and the message.
    Refused(String, String),
    /// A step stopped because of the state of the database (1006, 1002 …), so what was reached says
    /// nothing about the later steps.
    Stopped(String, String),
}

/// Every seeded role sees exactly the recipes it can run, so an agent knows beforehand what is open
/// to it. Each step of each recipe the role sees answers without an access rejection, and each
/// recipe hidden from it is rejected on the very step its `reason` names. The recipes run as in
/// `recipes_run_on_a_demo_base`, by a user of the role, on its own copy of the demo database.
#[test]
fn every_role_sees_the_recipes_it_can_run() {
    // The fixture seeds every role of the Enterprise seed (the open build seeds three).
    let app = app_of(
        &server::Composition::of(&edition_community::EDITION)
            .with_module("engine", &engine::testing::RoleSetFixture),
    );
    let doc = openrpc::document(&app);
    let today = app.today();
    let guides = discovery::guides(&doc);
    // Removed when the test ends, a failing one too.
    let dir = tempfile::Builder::new()
        .prefix("api-docs-roles-")
        .tempdir()
        .expect("a scratch folder");
    let scratch = dir.path().to_path_buf();
    // One seeded database per template, copied for each role.
    let mut seeded: std::collections::BTreeMap<String, PathBuf> = std::collections::BTreeMap::new();
    for g in &guides {
        if seeded.contains_key(&g.demo) {
            continue;
        }
        let mut conn = app.open_in_memory().unwrap();
        if g.demo != "empty" {
            call(
                &app,
                &mut conn,
                "demo.seed",
                json!({"template": g.demo, "year": 2026}),
            )
            .unwrap_or_else(|e| panic!("demo.seed {}: {e}", g.demo));
        }
        // The first user of a database is «Адміністратор», so the user of the role is the next one.
        call(
            &app,
            &mut conn,
            "user.create",
            json!({"name": "Адміністратор бази", "password": "пароль-тесту", "roles": ["administrator"]}),
        )
        .unwrap();
        let path = scratch.join(format!("{}.db", g.demo));
        conn.execute("VACUUM INTO ?1", [path.to_string_lossy().to_string()])
            .unwrap();
        seeded.insert(g.demo.clone(), path);
    }
    let mut probe = app.open_in_memory().unwrap();
    let listed = call(&app, &mut probe, "access.role.list", json!({})).unwrap();
    let roles: Vec<String> = listed
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["system"] == true)
        .filter_map(|r| r["code"].as_str().map(str::to_string))
        .collect();
    assert!(roles.len() >= 12, "the roles of the seed: {roles:?}");
    let mut problems = Vec::new();
    let mut table = Vec::new();
    for role in &roles {
        let mut bases: std::collections::BTreeMap<
            String,
            (rusqlite::Connection, engine::prelude::Actor),
        > = std::collections::BTreeMap::new();
        let mut seen: Vec<String> = Vec::new();
        let mut runs: Vec<String> = Vec::new();
        for topic in RECIPE_DAY {
            let g = guides.iter().find(|g| g.topic == *topic).unwrap();
            let (conn, actor) = bases.entry(g.demo.clone()).or_insert_with(|| {
                let copy = scratch.join(format!("{role}-{}.db", g.demo));
                std::fs::copy(&seeded[&g.demo], &copy).unwrap();
                let mut conn = app.open(&copy).unwrap();
                let u = call(
                    &app,
                    &mut conn,
                    "user.create",
                    json!({"name": format!("Роль {role}"), "password": "пароль-тесту", "roles": [role]}),
                )
                .unwrap();
                let id = engine::prelude::Id::parse(u["id"].as_str().unwrap()).unwrap();
                let actor = engine::prelude::Actor::user(id, format!("Роль {role}"));
                (conn, actor)
            });
            let ask = |conn: &mut rusqlite::Connection, method: &str, params: Value| {
                app.call_as(conn, actor, method, params).map(|(v, _)| v)
            };
            let list = ask(conn, "api.guide", json!({})).unwrap();
            let visible = list["items"]
                .as_array()
                .unwrap()
                .iter()
                .any(|i| i["topic"] == *topic);
            let asked = ask(conn, "api.guide", json!({"topic": topic})).unwrap();
            let mut vars = Vars::for_date(today);
            let mut run = RoleRun::Done;
            let mut stopped_at = g.steps.len();
            for (i, step) in g.steps.iter().enumerate() {
                stopped_at = i + 1;
                let Ok(params) = vars.resolve(&step.params) else {
                    run = RoleRun::Stopped(step.title.clone(), "шаблон без значення".into());
                    break;
                };
                match ask(conn, &step.call, params) {
                    Ok(result) => {
                        if vars.save(step, &result).is_err() {
                            run = RoleRun::Stopped(step.title.clone(), "немає що зберегти".into());
                            break;
                        }
                    }
                    Err(e) if e.code() == 1007 => {
                        run = RoleRun::Refused(step.title.clone(), e.to_string());
                        break;
                    }
                    Err(e) => {
                        run = RoleRun::Stopped(step.title.clone(), e.to_string());
                        break;
                    }
                }
            }
            // For the steps after a stop due to the state of the database, only the access of each
            // is checked, without running it (the checks of the dispatcher over the params the
            // steps have so far).
            if matches!(run, RoleRun::Stopped(..)) {
                for step in &g.steps[stopped_at..] {
                    let Some(m) = app.rpc_method(&step.call) else {
                        continue;
                    };
                    let params = match vars.resolve(&step.params) {
                        Ok(p) => p,
                        Err(_) => without_templates(&step.params),
                    };
                    if let Err(e) =
                        app.check_access(conn, actor, &step.call, &m.ext().access, &params)
                        && e.code() == 1007
                    {
                        run = RoleRun::Refused(step.title.clone(), format!("{e} (без виконання)"));
                        break;
                    }
                }
            }
            let at = format!("{role} / {topic}");
            match (&run, visible) {
                (RoleRun::Refused(title, e), true) => {
                    problems.push(format!("{at}: рецепт видно, а крок «{title}» — {e}"))
                }
                (RoleRun::Done, false) => problems.push(format!(
                    "{at}: рецепт сховано ({}), а кожен крок виконано",
                    asked["reason"]
                )),
                (RoleRun::Stopped(..), false) => problems.push(format!(
                    "{at}: рецепт сховано ({}), а доступ до кожного кроку є",
                    asked["reason"]
                )),
                (RoleRun::Refused(title, _), false) => {
                    let reason = asked["reason"].as_str().unwrap_or_default();
                    if !reason.starts_with(&format!("Крок «{title}»")) {
                        problems.push(format!(
                            "{at}: відмовив крок «{title}», а причина рецепта — {reason}"
                        ));
                    }
                }
                (RoleRun::Done | RoleRun::Stopped(..), true) => {}
            }
            if visible {
                seen.push(topic.to_string());
            }
            runs.push(match (&run, visible) {
                (RoleRun::Done, _) => format!("{topic}: видно, виконано"),
                (RoleRun::Stopped(t, e), true) => {
                    let e: String = e.chars().take(90).collect();
                    format!("{topic}: видно, зупинився на «{t}» — стан бази: {e}")
                }
                (RoleRun::Stopped(t, _), false) => {
                    format!("{topic}: сховано, до кроку відмови не дійшов (зупинився на «{t}»)")
                }
                (RoleRun::Refused(t, _), v) => format!(
                    "{topic}: {}, відмова на «{t}»",
                    if v { "видно" } else { "сховано" }
                ),
            });
        }
        table.push(format!(
            "{role}: видно {} — {}\n    {}",
            seen.len(),
            seen.join(", "),
            runs.join("\n    ")
        ));
    }
    eprintln!("roles × recipes:\n{}", table.join("\n"));
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// The largest response of one step of a read-only recipe on the demo database: the budget of a
/// recipe (16 КБ of compact JSON).
const READ_STEP_BUDGET: usize = 16 * 1024;

/// The regulated reports are discoverable: every registered form is a component `regform:<code>`
/// with its lines and the methods that build it, `api.search` finds it as `REGFORM`, and
/// `api.module` lists it in the model of its module; `schema:Policy` has the sections of the
/// modules and `schema:OrgSetupDraft` the parts of the wizard.
#[test]
fn regforms_policy_and_draft_are_discoverable() {
    let app = app();
    let doc = openrpc::document(&app);
    let mut conn = app.open_in_memory().unwrap();
    let forms = call(&app, &mut conn, "regforms.form.list", json!({})).unwrap();
    let schemas = &doc.openrpc["components"]["schemas"];
    let codes: Vec<&str> = forms
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["code"].as_str().unwrap())
        .collect();
    assert!(codes.len() > 20, "{codes:?}");
    for code in &codes {
        assert!(
            schemas.get(format!("regform:{code}")).is_some(),
            "regform:{code} in components"
        );
    }
    let vat = call(
        &app,
        &mut conn,
        "api.schema",
        json!({"ref": "regform:J0200126"}),
    )
    .unwrap();
    assert_eq!(vat["schema"]["x-form"]["module"], "vat", "{vat}");
    assert!(
        vat["schema"]["properties"]["values"]["properties"]["R11GB"]["title"]
            .as_str()
            .is_some_and(|t| t.starts_with("Рядок 1.1")),
        "{}",
        vat["schema"]["properties"]["values"]
    );
    let related: Vec<&str> = vat["related"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["name"].as_str().unwrap())
        .collect();
    assert!(related.contains(&"regforms.values.get"), "{related:?}");
    let found = call(
        &app,
        &mut conn,
        "api.search",
        json!({"query": "декларація додану вартість", "kinds": ["REGFORM"]}),
    )
    .unwrap();
    assert!(
        found["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i["ref"] == "regform:J0200126" && i["kind"] == "REGFORM"),
        "{found}"
    );
    let module = call(&app, &mut conn, "api.module", json!({"code": "vat"})).unwrap();
    assert!(
        module["model"]["regforms"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["code"] == "J0200126"),
        "{}",
        module["model"]
    );
    let policy = call(
        &app,
        &mut conn,
        "api.schema",
        json!({"ref": "schema:Policy"}),
    )
    .unwrap();
    let props = &policy["schema"]["properties"];
    assert!(props["inventoryMethod"].is_object(), "{props}");
    let mut sections: std::collections::BTreeMap<String, Value> = Default::default();
    for option in app.policy_options() {
        // An option of the accounting core is a top-level key; a module option is a key of its
        // section, which is a separate component (`schema:Policy.<section>`).
        let schema = if option.flat {
            props[&option.field.name].clone()
        } else {
            assert_eq!(
                props[&option.module]["$ref"],
                format!("#/components/schemas/Policy.{}", option.module),
                "{}",
                option.path()
            );
            let section = sections.entry(option.module.clone()).or_insert_with(|| {
                call(
                    &app,
                    &mut conn,
                    "api.schema",
                    json!({"ref": format!("schema:Policy.{}", option.module)}),
                )
                .unwrap()
            });
            // A member of an option group is a property of the group's object.
            match &option.group {
                Some(g) => {
                    section["schema"]["properties"][g]["properties"][&option.field.name].clone()
                }
                None => section["schema"]["properties"][&option.field.name].clone(),
            }
        };
        assert!(schema.is_object(), "{} in schema:Policy", option.path());
    }
    let draft = call(
        &app,
        &mut conn,
        "api.schema",
        json!({"ref": "schema:OrgSetupDraft"}),
    )
    .unwrap();
    for part in [
        "organization",
        "policy",
        "accountingStartDate",
        "balances",
        "modules",
    ] {
        assert!(
            draft["schema"]["properties"][part].is_object(),
            "{part} of OrgSetupDraft"
        );
    }
    // The documented draft of the wizard passes its schema.
    assert_matches(
        &doc,
        &json!({"$ref": "#/components/schemas/OrgSetupDraft"}),
        &json!({
            "organization": {"name": "ТОВ «Тест»", "edrpou": "40000101", "taxSystem": "GENERAL", "vatPayer": true},
            "profile": {"hasInventory": true},
            "accountingStartDate": "2026-01-01",
            "bankAccounts": [{"iban": "UA213223130000026007233566001"}],
            "balances": {"cash": [{"kind": "CASH", "amount": "5000"}], "accounts": [{"account": "401", "cr": "5000"}]},
            "lockOpening": true
        }),
        "OrgSetupDraft",
    );
}

/// Keys the example collector drops because their values change from run to run, and keys with hash
/// values, which it drops as well.
const DROPPED_KEYS: &[&str] = &[
    "apiHash",
    "hash",
    "prevHash",
    "chainHash",
    "digest",
    "token",
    "tokenHint",
    "durationMs",
    "elapsedMs",
    "tookMs",
    "pid",
    "build",
    "headHash",
    "version",
    "sha256",
    "fingerprint",
];

/// `schema` with the dropped keys removed from the required ones, at every level.
fn without_dropped(v: &Value) -> Value {
    match v {
        Value::Object(m) => Value::Object(
            m.iter()
                .map(|(k, x)| match (k.as_str(), x) {
                    ("required", Value::Array(names)) => (
                        k.clone(),
                        Value::Array(
                            names
                                .iter()
                                .filter(|n| !n.as_str().is_some_and(|n| DROPPED_KEYS.contains(&n)))
                                .cloned()
                                .collect(),
                        ),
                    ),
                    _ => (k.clone(), without_dropped(x)),
                })
                .collect(),
        ),
        Value::Array(a) => Value::Array(a.iter().map(without_dropped).collect()),
        other => other.clone(),
    }
}

/// Whether the value has a container that the collector pruned to `"…"` (or a text it cut).
fn pruned(v: &Value) -> bool {
    match v {
        Value::String(s) => s == "…" || s.ends_with('…'),
        Value::Array(a) => a.iter().any(pruned),
        Value::Object(m) => m.values().any(pruned),
        _ => false,
    }
}

/// An example value with the object names of a case (`$org`, `$sale`) turned back into UUIDs, so
/// the `Id` schemas can check it.
fn with_ids(v: &Value) -> Value {
    match v {
        Value::String(s) if s.starts_with('$') && (!s.contains(' ') || s.starts_with("$user:")) => {
            json!("0190a000-0000-7000-8000-000000000001")
        }
        Value::Array(a) => Value::Array(a.iter().map(with_ids).collect()),
        Value::Object(m) => {
            Value::Object(m.iter().map(|(k, x)| (k.clone(), with_ids(x))).collect())
        }
        other => other.clone(),
    }
}

/// Returns the errors of `value` against the result schema of `method`. The collector cuts an
/// `example` of the accounting scenarios, so a container pruned to `"…"` and a dropped volatile key
/// are not errors, and its `$names` of ids are not checked as formats.
fn result_errors(doc: &ApiDocument, method: &Value, value: &Value, example: bool) -> Vec<String> {
    let schema = &method["result"]["schema"];
    let mut root =
        json!({"allOf": [schema], "components": {"schemas": doc.openrpc["components"]["schemas"]}});
    if example {
        root = without_dropped(&root);
    }
    let v = jsonschema::options()
        .with_draft(jsonschema::Draft::Draft7)
        .should_validate_formats(!example)
        .build(&root)
        .unwrap_or_else(|e| panic!("{}: schema compiles: {e}", method["name"]));
    v.iter_errors(value)
        .filter(|e| !(example && pruned(e.instance())))
        .take(5)
        .map(|e| format!("{e} at {}", e.instance_path()))
        .collect()
}

/// Every successful example of a typed method (the calls of the accounting scenarios,
/// `engine/docs/api/examples/`) matches the schema of its result: the types describe what the
/// server actually returns.
#[test]
fn example_results_match_their_schemas() {
    let app = app();
    let doc = openrpc::document(&app);
    let dir = examples_dir();
    let mut failures = Vec::new();
    let mut checked = 0;
    for m in doc.openrpc["methods"].as_array().unwrap() {
        if m["result"]["x-untyped"] == true {
            continue;
        }
        let name = m["name"].as_str().unwrap();
        let Ok(text) = std::fs::read_to_string(dir.join(format!("{name}.json"))) else {
            continue;
        };
        let file: Value = serde_json::from_str(&text).unwrap();
        for (i, ex) in file["examples"]
            .as_array()
            .into_iter()
            .flatten()
            .enumerate()
        {
            checked += 1;
            let value = with_ids(&ex["result"]["value"]);
            let errors = result_errors(&doc, m, &value, true);
            if !errors.is_empty() {
                failures.push(format!("{name} #{i}: {}", errors.join("; ")));
            }
        }
    }
    eprintln!("examples checked against the result schemas: {checked}");
    assert!(checked > 250, "{checked}");
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// The messages of a response (`warnings`, `choiceNotices`, `notices`: [`rpc_kit::FieldError`] as
/// serialized) match `FieldWarning`, and those of a 1001 error (`details_json`) match `FieldError`,
/// with the code, the cause and the action of every kind of target in the notice catalogue, and no
/// JSON key outside the properties of the schema. The action matches `NoticeFix`, the schema
/// `FieldWarning.fix` points to (`api.schema {ref: "schema:NoticeFix"}`).
#[test]
fn the_messages_of_a_response_match_their_schemas() {
    use engine::notice::Fix;
    let app = app();
    let doc = openrpc::document(&app);
    let schemas = &doc.openrpc["components"]["schemas"];
    let fixes = [
        Fix::field("organization", "koatuu", "Заповніть код"),
        Fix::document("bank_payment", "Створіть платіж"),
        Fix::document_with("money.payment", "Створіть платіж"),
        Fix::field_with("money.payment", "counterparty", "Оберіть контрагента"),
        Fix::catalog("currency", "Заповніть картку"),
        Fix::report("trial_balance", "Відкрийте звіт"),
        Fix::method("closing.run", "Закрийте місяць"),
        Fix::policy("vat.payer", "Змініть облікову політику"),
    ];
    let mut checked = 0;
    for fix in fixes {
        let mut m = rpc_kit::FieldError::new("header.org", "Повідомлення")
            .with_code("engine.test_notice")
            .with_rule("required", json!(true))
            .with_pointer("/header/org");
        m.cause = Some("Причина".into());
        m.fix = fix.to_json();
        let action = m.fix.clone().unwrap();
        assert_matches(
            &doc,
            &json!({"$ref": "#/components/schemas/NoticeFix"}),
            &action,
            &format!("NoticeFix {fix:?}"),
        );
        for (component, value) in [
            ("FieldWarning", serde_json::to_value(&m).unwrap()),
            ("FieldError", m.details_json()),
        ] {
            let schema = json!({"$ref": format!("#/components/schemas/{component}")});
            assert_matches(&doc, &schema, &value, &format!("{component} {fix:?}"));
            let props = schemas["FieldWarning"]["properties"].as_object().unwrap();
            for key in value.as_object().unwrap().keys() {
                assert!(
                    props.contains_key(key),
                    "{component}: {key} is not described"
                );
            }
            checked += 1;
        }
    }
    // A message without a code of a catalogue: only the path and the text.
    let bare = serde_json::to_value(rpc_kit::FieldError::new("", "Текст")).unwrap();
    assert_matches(
        &doc,
        &json!({"$ref": "#/components/schemas/FieldWarning"}),
        &bare,
        "bare",
    );
    assert_eq!(checked, 16);
    assert!(
        schemas["FieldWarning"]["properties"]["fix"]["description"]
            .as_str()
            .unwrap()
            .contains("schema:NoticeFix"),
        "FieldWarning.fix names the schema of the action"
    );
    // Also, `api.schema` with the ref the description names (what the assistant and an integrator
    // call) returns that very schema, with every component it refers to.
    let named = schemas["FieldWarning"]["properties"]["fix"]["description"]
        .as_str()
        .unwrap();
    let reference = named
        .split("ref: \"")
        .nth(1)
        .and_then(|r| r.split('"').next())
        .unwrap();
    let one = discovery::schema(&doc, reference, None)
        .unwrap_or_else(|e| panic!("api.schema {reference}: {e:?}"));
    assert_eq!(
        one["schema"], schemas["NoticeFix"],
        "api.schema {reference}"
    );
    fn refs(v: &Value, out: &mut BTreeSet<String>) {
        match v {
            Value::Object(m) => {
                if let Some(r) = m.get("$ref").and_then(Value::as_str) {
                    out.insert(r.trim_start_matches("#/components/schemas/").to_string());
                }
                m.values().for_each(|x| refs(x, out));
            }
            Value::Array(a) => a.iter().for_each(|x| refs(x, out)),
            _ => {}
        }
    }
    let mut wanted = BTreeSet::new();
    refs(&one["schema"], &mut wanted);
    for name in &wanted {
        assert!(
            one["components"].get(name.as_str()).is_some(),
            "api.schema {reference} brings {name}"
        );
    }
    // An error of a step of a failed closing (`MonthClosed.notices`, made by `MonthCloseDone::of`,
    // whose test checks the keys) concerns a step, not a value of the request: it passes
    // `ClosingStepError` without the `pointer` that `FieldError` needs.
    let step = serde_json::to_value(
        rpc_kit::FieldError::new("cash.control", "Помилка кроку").with_code("cash.test_error"),
    )
    .unwrap();
    assert_matches(
        &doc,
        &json!({"$ref": "#/components/schemas/ClosingStepError"}),
        &step,
        "ClosingStepError",
    );
    assert!(
        validator(&doc, &json!({"$ref": "#/components/schemas/FieldError"}))
            .validate(&step)
            .is_err(),
        "an error of a step is not an error of a field of a request"
    );
    // The envelopes say what their messages are.
    for (component, field) in [
        ("Document", "warnings"),
        ("Document", "choiceNotices"),
        ("CatalogItem", "warnings"),
    ] {
        assert_eq!(
            schemas[component]["properties"][field]["items"],
            json!({"$ref": "#/components/schemas/FieldWarning"}),
            "{component}.{field}"
        );
    }
}

/// Every successful example call of the accounting scenarios (`engine/docs/api/examples/`) sends
/// params that match the Content Descriptors of its method: the body of a document passes the
/// schema of its type (`DocumentInput` → `doc:<type>`), a catalog item the schema of its catalog,
/// and the params of a report that of the report. What the collector cut (`"…"`) and the `$names`
/// of ids are not errors.
#[test]
fn example_params_match_their_schemas() {
    let app = app();
    let doc = openrpc::document(&app);
    let dir = examples_dir();
    let mut failures = Vec::new();
    let mut checked = 0;
    for m in doc.openrpc["methods"].as_array().unwrap() {
        let name = m["name"].as_str().unwrap();
        if m["x-paramsFree"] == true {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(dir.join(format!("{name}.json"))) else {
            continue;
        };
        let file: Value = serde_json::from_str(&text).unwrap();
        let root = json!({"allOf": [params_schema(m)], "components": {"schemas": doc.openrpc["components"]["schemas"]}});
        let v = jsonschema::options()
            .with_draft(jsonschema::Draft::Draft7)
            .should_validate_formats(false)
            .build(&root)
            .unwrap_or_else(|e| panic!("{name}: the params schema compiles: {e}"));
        for (i, ex) in file["examples"]
            .as_array()
            .into_iter()
            .flatten()
            .enumerate()
        {
            checked += 1;
            let params: serde_json::Map<String, Value> = ex["params"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|p| Some((p["name"].as_str()?.to_string(), with_ids(&p["value"]))))
                .collect();
            let mut params = lenient(Value::Object(params));
            // The collector removes the volatile values (`token`), so a placeholder stands in.
            for p in m["params"].as_array().unwrap() {
                let key = p["name"].as_str().unwrap();
                if p["required"] == true && key == "token" && params.get(key).is_none() {
                    params[key] = json!("<token>");
                }
            }
            // LIVR accepts a number where the schema shows the canonical decimal string, so such a
            // value is checked as its text.
            for _ in 0..64 {
                let at = v
                    .iter_errors(&params)
                    .find(|e| e.instance().is_number())
                    .map(|e| e.instance_path().to_string());
                let Some(at) = at else { break };
                let Some(slot) = params.pointer_mut(&at) else {
                    break;
                };
                let text = slot.to_string();
                if *slot == json!(text) {
                    break;
                }
                *slot = json!(text);
                if v.iter_errors(&params)
                    .any(|e| e.instance_path().to_string() == at)
                {
                    // Not a decimal string after all: an error of the example.
                    break;
                }
            }
            let errors: Vec<String> = v
                .iter_errors(&params)
                .filter(|e| !pruned(e.instance()))
                .take(3)
                .map(|e| format!("{e} at {}", e.instance_path()))
                .collect();
            if !errors.is_empty() {
                failures.push(format!("{name} #{i}: {}", errors.join("; ")));
            }
        }
    }
    eprintln!("example calls checked against the params schemas: {checked}");
    assert!(checked > 250, "{checked}");
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// An example call as LIVR reads it: `null` is an empty (absent) value, and a decimal written with
/// a comma is the same number with a point (`"41,25"` → `"41.25"`).
fn lenient(v: Value) -> Value {
    match v {
        Value::Object(m) => Value::Object(
            m.into_iter()
                .filter(|(_, x)| !x.is_null())
                .map(|(k, x)| (k, lenient(x)))
                .collect(),
        ),
        Value::Array(a) => Value::Array(a.into_iter().map(lenient).collect()),
        Value::String(s)
            if s.contains(',')
                && s.chars()
                    .all(|c| c.is_ascii_digit() || matches!(c, ',' | '-' | ' ')) =>
        {
            Value::String(s.replace(' ', "").replace(',', "."))
        }
        other => other,
    }
}

/// Declared errors that the accounting scenarios and the script of the server level do not reach,
/// with the reason (`tests/data/api_errors_unobserved.allow`).
fn unobserved_allowlist() -> std::collections::BTreeMap<(String, String), String> {
    let text = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/api_errors_unobserved.allow"),
    )
    .expect("tests/data/api_errors_unobserved.allow");
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(|l| {
            let (key, reason) = l.split_once(" — ").unwrap_or((l, ""));
            let mut parts = key.split_whitespace();
            let method = parts.next().unwrap_or_default().to_string();
            let kind = parts.next().unwrap_or_default().to_string();
            assert!(!reason.trim().is_empty(), "allow: {l} — без причини");
            ((method, kind), reason.trim().to_string())
        })
        .collect()
}

/// The errors of the methods: every error a method returns in the accounting scenarios and the
/// server-level script (`engine/docs/api/examples/<method>.json`, `errorExamples`: every distinct
/// code and `data.kind`) is declared in its `ERRORS`, added by the generator (`VALIDATION` for a
/// method with params, `INTEGRITY` for `LEDGER`) or global (−326xx, 1007). Every declared error is
/// reached by an example or listed with the reason in `tests/data/api_errors_unobserved.allow`.
#[test]
fn api_errors_inventory() {
    let app = app();
    let doc = openrpc::document(&app);
    let d = &doc.openrpc;
    let dir = examples_dir();
    let key_of_ref = |r: &Value| {
        r["$ref"]
            .as_str()
            .and_then(|r| r.rsplit('/').next())
            .unwrap_or_default()
            .to_string()
    };
    let global: BTreeSet<String> = d["x-errors"]
        .as_object()
        .unwrap()
        .iter()
        .filter(|(_, e)| e["global"] == true)
        .map(|(k, _)| k.clone())
        .collect();
    let errors = d["components"]["errors"].as_object().unwrap();
    let key_of_code = |code: i64| {
        errors
            .iter()
            .find(|(_, e)| e["code"] == code)
            .map(|(k, _)| k.clone())
            .unwrap_or_else(|| format!("CODE_{code}"))
    };
    let allow = unobserved_allowlist();
    let mut used_allow = BTreeSet::new();
    let mut undeclared = Vec::new();
    let mut unreached = Vec::new();
    let mut observed_total = 0;
    for m in d["methods"].as_array().unwrap() {
        let name = m["name"].as_str().unwrap();
        let declared: BTreeSet<String> = m["errors"]
            .as_array()
            .unwrap()
            .iter()
            .map(key_of_ref)
            .collect();
        let refusals: BTreeSet<String> = m["x-refusals"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|k| k.as_str().map(str::to_string))
            .collect();
        let mut observed = BTreeSet::new();
        if let Ok(text) = std::fs::read_to_string(dir.join(format!("{name}.json"))) {
            let file: Value = serde_json::from_str(&text).unwrap();
            for e in file["errorExamples"].as_array().into_iter().flatten() {
                let code = e["error"]["code"].as_i64().unwrap_or(0);
                let key = key_of_code(code);
                let kind = e["error"]["data"]["kind"].as_str().unwrap_or_default();
                observed_total += 1;
                // A 1006 rejection names its case (`NOT_HIRED`, `OTHER_SESSIONS`).
                if code == 1006 && refusals.contains(kind) {
                    observed.insert(kind.to_string());
                } else {
                    observed.insert(key);
                }
            }
        }
        for k in &observed {
            let ok = declared.contains(k) || global.contains(k) || refusals.contains(k);
            if !ok {
                undeclared.push(format!("{name}: {k} — оголосіть у ERRORS"));
            }
        }
        // The errors the generator adds itself are reached by construction.
        let reachable: BTreeSet<String> = declared
            .iter()
            .filter(|k| !matches!(k.as_str(), "VALIDATION" | "INTEGRITY"))
            .cloned()
            .chain(refusals.iter().cloned())
            .collect();
        for k in reachable.difference(&observed) {
            let entry = (name.to_string(), k.clone());
            if allow.contains_key(&entry) {
                used_allow.insert(entry);
            } else {
                unreached.push(format!("{name} {k}"));
            }
        }
    }
    let stale: Vec<String> = allow
        .keys()
        .filter(|k| !used_allow.contains(*k))
        .map(|(m, k)| format!("{m} {k}"))
        .collect();
    eprintln!(
        "errors: {observed_total} observed examples, {} declared but unobserved (allow-list)",
        used_allow.len()
    );
    assert!(
        undeclared.is_empty(),
        "помилки, яких метод не оголошує:\n{}",
        undeclared.join("\n")
    );
    assert!(
        unreached.is_empty(),
        "оголошені помилки без прикладу — додайте випадок або рядок з причиною в tests/data/api_errors_unobserved.allow:\n{}",
        unreached.join("\n")
    );
    assert!(
        stale.is_empty(),
        "застарілі рядки api_errors_unobserved.allow (помилку вже видно в прикладах або її не оголошено):\n{}",
        stale.join("\n")
    );
}

/// The params of an engine read that a demo database can answer without a case: the organization,
/// the year 2026 and its months; `None` if the method needs something else.
fn read_params(method: &Value, org: &Value) -> Option<Value> {
    let mut params = serde_json::Map::new();
    for p in method["params"].as_array().unwrap() {
        let name = p["name"].as_str().unwrap();
        let value = match name {
            "org" => org.clone(),
            "year" => json!(2026),
            "period" => json!("2026-03"),
            "date" | "to" => json!("2026-03-31"),
            "from" => json!("2026-03-01"),
            _ if p["required"] == true => return None,
            _ => continue,
        };
        params.insert(name.to_string(), value);
    }
    Some(Value::Object(params))
}

/// Every read of the engine and the modules that a demo database answers given the organization, a
/// year and its months matches the schema of its result, including reads that no accounting
/// scenario calls.
#[test]
fn reads_of_a_demo_base_match_their_schemas() {
    let app = app();
    let doc = openrpc::document(&app);
    let mut conn = app.open_in_memory().unwrap();
    let seeded = call(
        &app,
        &mut conn,
        "demo.seed",
        json!({"template": "demo_trade", "year": 2026}),
    )
    .unwrap();
    let org = seeded["org"].clone();
    let mut failures = Vec::new();
    let mut checked = Vec::new();
    for m in doc.openrpc["methods"].as_array().unwrap() {
        let name = m["name"].as_str().unwrap();
        if m["x-kind"] != "QUERY" || m["x-module"] == "server" || name.starts_with("api.") {
            continue;
        }
        let Some(params) = read_params(m, &org) else {
            continue;
        };
        // A read the engine rejects with these params (another month, no data) proves nothing.
        let Ok(result) = call(&app, &mut conn, name, params) else {
            continue;
        };
        assert!(m["result"]["x-untyped"] != true, "{name} is untyped");
        checked.push(name);
        let errors = result_errors(&doc, m, &result, false);
        if !errors.is_empty() {
            failures.push(format!("{name}: {}", errors.join("; ")));
        }
    }
    eprintln!(
        "reads checked on demo_trade: {} — {}",
        checked.len(),
        checked.join(", ")
    );
    assert!(checked.len() > 60, "{}", checked.len());
    for must in [
        "meta.model",
        "meta.registers",
        "audit.kind.list",
        "user.list",
        "norms.versions.list",
    ] {
        assert!(checked.contains(&must), "{must}");
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// The server-level methods (`ledgerd app`), called through its dispatcher, match the schemas of
/// their results: the databases, the login, the sessions, the network.
#[tokio::test]
async fn server_methods_match_their_schemas() {
    let dir = tempfile::Builder::new()
        .prefix("oblik-api-")
        .tempdir()
        .unwrap();
    let app = server::build_app_of(&edition_community::EDITION, None).unwrap();
    let doc = openrpc::document(&app);
    let state = server::app_mode::open_state(
        app,
        server::paths::Layout::new(dir.path()),
        None,
        server::OriginPolicy::own_origin(17398),
        17398,
    )
    .unwrap();
    // The password of the server administrator, as the environment provides it.
    state.services().update_server(|s| {
        s.admin_password = server::config::Secret::new("пароль-адміністратора");
    });
    let mut token: Option<String> = None;
    let mut failures = Vec::new();
    let mut checked = Vec::new();
    let mut base = String::new();
    let calls: Vec<(&str, Value)> = vec![
        ("infobase.template.list", json!({})),
        ("infobase.list", json!({})),
        (
            "infobase.create",
            json!({"name": "Перевірка схем", "template": "empty",
                   "serverPassword": "пароль-адміністратора",
                   "firstUser": {"name": "Бухгалтер", "password": "пароль-бухгалтера"}}),
        ),
        ("auth.status.get", json!({})),
        ("infobase.list", json!({})),
        ("auth.user.list", json!({"baseId": "$base"})),
        ("session.list", json!({})),
        ("server.network.get", json!({})),
        (
            "infobase.rename",
            json!({"id": "$base", "name": "Перевірка схем 2"}),
        ),
        ("infobase.backup.create", json!({"id": "$base"})),
        ("infobase.backup.list", json!({"id": "$base"})),
        ("infobase.copy", json!({"id": "$base", "name": "Копія"})),
        ("auth.logout", json!({})),
    ];
    for (i, (method, params)) in calls.into_iter().enumerate() {
        let params: Value =
            serde_json::from_str(&params.to_string().replace("$base", &base)).unwrap();
        let body = json!({"jsonrpc": "2.0", "id": i, "method": method, "params": params});
        let caller = server::auth::Caller {
            token: token.clone(),
            ..server::auth::Caller::local()
        };
        let response = state
            .dispatch_as(body.to_string(), caller)
            .await
            .response
            .unwrap();
        let Some(result) = response.get("result").cloned() else {
            failures.push(format!("{method}: {response}"));
            continue;
        };
        if method == "infobase.create" {
            base = result["id"].as_str().unwrap().to_string();
            token = result["token"].as_str().map(str::to_string);
        }
        let m = method_of(&doc, method);
        assert!(m["result"]["x-untyped"] != true, "{method} is untyped");
        let errors = result_errors(&doc, m, &result, false);
        if !errors.is_empty() {
            failures.push(format!("{method}: {}", errors.join("; ")));
        }
        checked.push(method);
    }
    eprintln!("server methods checked: {}", checked.join(", "));
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// Checks the committed method example files, not a run of the cases.
#[test]
fn api_examples_inventory() {
    let app = app();
    let doc = openrpc::document(&app);
    let mut methods: BTreeSet<String> = app.rpc_methods().map(|m| m.name().to_string()).collect();
    methods.extend(server::usecases::methods().map(|m| m.name().to_string()));
    // The support desk only: `helper.reply` needs a provider of a model, and no run here has one.
    let of_the_extension = server::extension::ServerExtension::methods(&edition_support::Extension);
    methods.extend(of_the_extension.iter().map(|m| m.name().to_string()));
    let dir = examples_dir();
    let text = std::fs::read_to_string(dir.join("MISSING.txt"))
        .expect("engine/docs/api/examples/MISSING.txt");
    let missing: BTreeSet<String> = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(str::to_string)
        .collect();
    let mut files = BTreeSet::new();
    let mut problems = Vec::new();
    for e in std::fs::read_dir(&dir).unwrap().flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        let Some(method) = name.strip_suffix(".json") else {
            continue;
        };
        files.insert(method.to_string());
        let file: Value = match serde_json::from_str(&std::fs::read_to_string(e.path()).unwrap()) {
            Ok(v) => v,
            Err(err) => {
                problems.push(format!("{name}: {err}"));
                continue;
            }
        };
        if let Err(p) = openrpc::examples::of_file(method, &file) {
            problems.push(format!("{name}: {p}"));
        }
        if !methods.contains(method) {
            problems.push(format!("{name}: no such method — regenerate the examples"));
        }
    }
    for m in &methods {
        if !files.contains(m) && !missing.contains(m) {
            problems.push(format!("{m}: neither an examples file nor in MISSING.txt"));
        }
    }
    for m in missing.intersection(&files) {
        problems.push(format!("{m}: has a file and is in MISSING.txt"));
    }
    for m in missing.difference(&methods) {
        problems.push(format!("MISSING.txt: {m} is not a method"));
    }
    // The binary embeds the files, and the document includes them.
    let embedded: BTreeSet<String> = server::api::EXAMPLES
        .iter()
        .map(|(m, _)| m.to_string())
        .collect();
    assert_eq!(
        embedded, files,
        "server::api::EXAMPLES differs from engine/docs/api/examples (rebuild the server)"
    );
    for m in doc.openrpc["methods"].as_array().unwrap() {
        let name = m["name"].as_str().unwrap();
        let has = m["examples"].as_array().is_some_and(|e| !e.is_empty());
        if has != files.contains(name) {
            problems.push(format!(
                "{name}: examples in the document {has}, file {}",
                !has
            ));
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
    eprintln!(
        "examples: {} of {} methods, {} without (MISSING.txt)",
        files.len(),
        methods.len(),
        missing.len()
    );
    assert!(
        missing.len() <= MAX_MISSING,
        "методів без прикладів не додаємо: {} > {MAX_MISSING} — додайте крок сценарію з викликом методу й перегенеруйте приклади",
        missing.len()
    );
    assert_eq!(
        missing.len(),
        MAX_MISSING,
        "менше методів без прикладів — зменште MAX_MISSING до {}",
        missing.len()
    );
}

/// A form command that takes the document (`doc`) and returns it (the `fill…` methods) stores
/// nothing (`x-kind: QUERY`), and its description says the response is an unsaved draft, like
/// `doc.new`, `doc.copy` and `doc.recalculate`; a method that says so changes nothing (there is no
/// `x-returnsDraft` key: the model of a method covers it). Without this, the default of the journal
/// would make a `fill` method `x-effect: DATA`.
#[test]
fn form_commands_return_drafts() {
    let app = app();
    let doc = openrpc::document(&app);
    let mut bad = Vec::new();
    let mut fills = 0;
    for m in doc.openrpc["methods"].as_array().unwrap() {
        let name = m["name"].as_str().unwrap();
        let verb = name.rsplit('.').next().unwrap_or_default();
        let takes_doc = m["params"].as_array().unwrap().iter().any(|p| {
            p["name"] == "doc" && p["schema"]["$ref"] == "#/components/schemas/DocumentInput"
        });
        let returns_document = m["result"]["schema"]["$ref"] == "#/components/schemas/Document";
        let description = m["description"].as_str().unwrap_or_default();
        let draft = description.contains("Документ не зберігається")
            || description.contains("не зберігаючи;");
        if verb.starts_with("fill") && takes_doc && returns_document {
            fills += 1;
            if m["x-kind"] != "QUERY" {
                bad.push(format!(
                    "{name}: метод fill повертає незбережений документ, а x-kind {} — це Query",
                    m["x-kind"]
                ));
            }
            if !draft {
                bad.push(format!("{name}: опис не каже, що документ не збережено"));
            }
            if !description.contains("doc.save") {
                bad.push(format!("{name}: опис не каже, як записати (doc.save)"));
            }
        }
        if ["doc.new", "doc.copy", "doc.recalculate"].contains(&name) && !draft {
            bad.push(format!("{name}: опис не каже, що документ не збережено"));
        }
        if draft && (m["x-kind"] != "QUERY" || !returns_document) {
            bad.push(format!(
                "{name}: «не збережено» в описі методу з x-kind {} або без результату Document",
                m["x-kind"]
            ));
        }
    }
    assert!(fills >= 21, "методів fill: {fills}");
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// The reverse of `audit_inventory::every_mutation_is_audited` (a method declared `NONE` must not
/// write): a method declared to write does write in some case (`wrote` in
/// `engine/docs/api/examples/<method>.json`), with no exceptions, since one that stores nothing is
/// a `Query`. The cases themselves enforce the same for every `Command` (`golden_tests::load`).
#[test]
fn declared_writes_write() {
    let app = app();
    let doc = openrpc::document(&app);
    let mut bad = Vec::new();
    let mut checked = 0;
    for m in doc.openrpc["methods"].as_array().unwrap() {
        let name = m["name"].as_str().unwrap();
        if m["x-effect"] == "NONE" || m["x-module"] == "server" {
            continue;
        }
        let Some((_, text)) = server::api::EXAMPLES.iter().find(|(n, _)| *n == name) else {
            continue;
        };
        let file: Value = serde_json::from_str(text).unwrap();
        let Some(wrote) = file["wrote"].as_bool() else {
            continue;
        };
        checked += 1;
        if !wrote {
            bad.push(format!(
                "{name}: x-effect {}, а жоден успішний виклик у YAML-випадках не змінив базу — додайте випадок, де метод записує, або зробіть його запитом (Query)",
                m["x-effect"]
            ));
        }
    }
    eprintln!("declared_writes_write: перевірено {checked} методів");
    assert!(
        checked >= 50,
        "перевірено замало методів: {checked} (приклади не перегенеровано?)"
    );
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// Everything in the full document is reachable from `api.overview`: every module, every namespace
/// with public methods (directly or as the only namespace of its module), every error case, the
/// notifications and the LIVR rules. The counts agree too: a module or namespace in the overview
/// has as many methods as `api.module` lists for it, the modules add up to `methods.public`, and
/// `methods.total` is the whole document.
#[test]
fn overview_reaches_everything() {
    let app = app();
    let doc = openrpc::document(&app);
    let d = &doc.openrpc;
    let overview = serde_json::to_value(discovery::overview(&doc)).unwrap();
    let mut bad = Vec::new();
    let modules = overview["modules"].as_array().unwrap();
    let namespaces = overview["namespaces"].as_array().unwrap();
    let mut sum = 0;
    for m in modules {
        let code = m["code"].as_str().unwrap();
        if m["label"].as_str().is_none_or(str::is_empty) {
            bad.push(format!("модуль {code} без label"));
        }
        let page = discovery::module(&doc, code, false).unwrap();
        // The methods of a namespace with its own level are counted by the namespace
        // (`namespaces[].level`, `api.module {code: "ns.<code>"}`), and they are public too.
        sum += page["namespaces"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|n| n["level"].is_string())
            .map(|n| n["methods"].as_u64().unwrap())
            .sum::<u64>();
        let n = page["methods"].as_array().unwrap().len() as u64;
        sum += m["methods"].as_u64().unwrap();
        if m["methods"].as_u64() != Some(n) {
            bad.push(format!(
                "модуль {code}: в огляді {} методів, api.module — {n}",
                m["methods"]
            ));
        }
    }
    // A namespace opens as `ns.<code>` (the bare code of `closing`, `payroll`, `server` is the
    // module), as the screen «Опис API» opens it.
    for n in namespaces {
        let code = n["code"].as_str().unwrap();
        let page = discovery::module(&doc, &format!("ns.{code}"), false).unwrap();
        let listed = page["methods"].as_array().unwrap().len() as u64;
        if n["methods"].as_u64() != Some(listed) {
            bad.push(format!(
                "простір {code}: в огляді {} методів, api.module — {listed}",
                n["methods"]
            ));
        }
    }
    let module_codes: BTreeSet<&str> = modules.iter().filter_map(|m| m["code"].as_str()).collect();
    for m in d["x-modules"].as_array().unwrap() {
        let code = m["code"].as_str().unwrap();
        if m["methods"].as_u64().unwrap_or(0) > 0 && !module_codes.contains(code) {
            bad.push(format!("модуль {code} не названо в api.overview"));
        }
    }
    let ns_refs: BTreeSet<&str> = namespaces
        .iter()
        .filter_map(|n| n["code"].as_str())
        .collect();
    for n in d["x-namespaces"].as_array().unwrap() {
        let code = n["code"].as_str().unwrap();
        if n["methods"].as_u64().unwrap_or(0) == 0 {
            continue;
        }
        let owners = n["modules"].as_array().unwrap();
        let sole_of_module = owners.len() == 1
            && owners[0] == code
            && d["x-modules"]
                .as_array()
                .unwrap()
                .iter()
                .find(|m| m["code"] == code)
                .is_some_and(|m| m["prefixes"].as_array().is_some_and(|p| p.len() == 1));
        if !sole_of_module && !ns_refs.contains(code) {
            bad.push(format!("простір {code} не досяжний з api.overview"));
        }
    }
    let total = d["methods"].as_array().unwrap().len() as u64;
    let client = d["methods"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|m| m["x-audience"] == "CLIENT")
        .count() as u64;
    assert_eq!(overview["methods"]["total"], json!(total));
    assert_eq!(
        overview["methods"]["public"],
        json!(sum),
        "сума modules[].methods"
    );
    assert_eq!(overview["methods"]["client"], json!(client));
    assert_eq!(sum + client, total);
    let keys: BTreeSet<&str> = overview["errors"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|e| e["key"].as_str())
        .collect();
    for key in d["x-errors"].as_object().unwrap().keys() {
        if !keys.contains(key.as_str()) {
            bad.push(format!("помилка {key} без підказки в api.overview"));
        }
    }
    for r in overview["references"].as_array().unwrap() {
        let reference = r["ref"].as_str().unwrap();
        if discovery::schema(&doc, reference, None).is_err() {
            bad.push(format!(
                "references: api.schema {{ref: {reference}}} не відповідає"
            ));
        }
    }
    // Every register has its schema and every regulated report its module.
    for r in d["x-model"]["registers"].as_array().unwrap() {
        let reference = format!("register:{}", r["code"].as_str().unwrap());
        match discovery::schema(&doc, &reference, None) {
            Ok(s)
                if s["schema"]["properties"]
                    .as_object()
                    .is_some_and(|p| !p.is_empty()) => {}
            _ => bad.push(format!("{reference}: немає полів")),
        }
    }
    // The open build lists no calculation rule: their components and the list belong to the
    // explanations module of another edition (explanations-ee.md §3; its tests check them).
    if d["x-model"].get("calcRules").is_some() {
        bad.push("x-model.calcRules у відкритій збірці: правила подає модуль пояснень".into());
    }
    for f in d["x-model"]["regforms"].as_array().unwrap() {
        let reference = format!("regform:{}", f["code"].as_str().unwrap());
        let s = discovery::schema(&doc, &reference, None).unwrap();
        if !s["module"].is_string() {
            bad.push(format!("{reference}: module {}", s["module"]));
        }
    }
    // Every x-valuesFrom value is a method of the build.
    let names: BTreeSet<&str> = d["methods"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|m| m["name"].as_str())
        .collect();
    let mut sources = 0;
    for m in d["methods"].as_array().unwrap() {
        for p in m["params"].as_array().unwrap() {
            if let Some(source) = p["schema"]["x-valuesFrom"]["method"].as_str() {
                sources += 1;
                if !names.contains(source) {
                    bad.push(format!(
                        "{}.{}: x-valuesFrom {source} — немає методу",
                        m["name"], p["name"]
                    ));
                }
            }
        }
    }
    assert!(sources >= 30, "x-valuesFrom: {sources}");
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// An `api.method` response names every schema it references but does not embed (`schemaRefs`, each
/// served by `api.schema`), and examples left out for the budget come with `examplesOmitted.next`,
/// a call that returns them.
#[test]
fn method_answers_point_to_what_they_leave_out() {
    let app = app();
    let doc = openrpc::document(&app);
    let mut bad = Vec::new();
    let mut omitted = 0;
    let mut without_examples: Vec<String> = Vec::new();
    for m in doc.openrpc["methods"].as_array().unwrap() {
        let name = m["name"].as_str().unwrap();
        let v = discovery::method(&doc, name).unwrap();
        for r in v["schemaRefs"].as_array().into_iter().flatten() {
            let r = r.as_str().unwrap();
            if discovery::schema(&doc, r, None).is_err() {
                bad.push(format!("{name}: schemaRefs {r} — api.schema не знає"));
            }
        }
        let all = m["examples"].as_array().map_or(0, Vec::len)
            + m["x-errorExamples"].as_array().map_or(0, Vec::len);
        let mut seen = v["method"]["examples"].as_array().map_or(0, Vec::len)
            + v["method"]["x-errorExamples"]
                .as_array()
                .map_or(0, Vec::len);
        // If even a single example does not fit, the usual response of the method has none, and the
        // examples are available only by exampleFrom (`policy.set`).
        if seen == 0 && all > 0 {
            without_examples.push(name.to_string());
            if v["examplesOmitted"]["next"].as_str()
                != Some(&format!("api.method {{name: \"{name}\", exampleFrom: 0}}"))
            {
                bad.push(format!(
                    "{name}: без прикладів, а next — {}",
                    v["examplesOmitted"]["next"]
                ));
            }
        }
        let mut answer = v;
        let mut guard = 0;
        let mut last: Option<usize> = None;
        while let Some(next) = answer["examplesOmitted"]["next"].as_str() {
            omitted += 1;
            guard += 1;
            let from: usize = next
                .rsplit("exampleFrom: ")
                .next()
                .and_then(|s| s.trim_end_matches('}').trim().parse().ok())
                .unwrap_or_else(|| panic!("{name}: {next}"));
            // The chain moves forward: each next call starts after the examples already given.
            assert!(
                last.is_none_or(|l| from > l) && from == seen,
                "{name}: exampleFrom {from} після {last:?}, показано {seen}"
            );
            last = Some(from);
            answer = discovery::method_from(&doc, name, Some(from)).unwrap();
            let shown = answer["method"]["examples"].as_array().map_or(0, Vec::len)
                + answer["method"]["x-errorExamples"]
                    .as_array()
                    .map_or(0, Vec::len);
            // The response is within the budget unless one example alone does not fit (it is
            // returned anyway).
            assert!(
                size(&answer) <= 24 * 1024 || shown == 1,
                "{name} from {from}: {}",
                size(&answer)
            );
            seen += shown;
            assert!(guard < 20, "{name}: exampleFrom не просувається");
        }
        if seen != all {
            bad.push(format!("{name}: досяжно {seen} прикладів з {all}"));
        }
    }
    eprintln!(
        "examplesOmitted: {omitted} відповідей; без прикладів у типовій відповіді: {without_examples:?}"
    );
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// A single source: every object param is read by the type its schema comes from
/// (`ObjectParam::of`: the input is checked by deserializing it, which also rejects an unknown key
/// of a closed type), or its schema is written by hand and its type says why
/// (`SchemaByMetadata::WHY`). A hand-written schema of its own is a map by the metadata (the schema
/// of its values) or a body of `x-bodyRef`, while an object of fixed keys is a type that its
/// handler reads. The schema of a param is followed through its references, to the shared
/// components of the document too (a marker of a component the service registers). There is no list
/// of names.
#[test]
fn every_object_param_is_read_by_its_type_or_says_why_not() {
    /// Whether this is an object of fixed keys with nothing that says where its shape comes from.
    /// Only a schema of the values (`additionalProperties` as a schema, `patternProperties`) makes
    /// a map: `additionalProperties: true` next to `properties` means fixed keys that accept others
    /// too. The branches of a union (`anyOf`, `oneOf`, `allOf`) are examined, each through its
    /// references (`resolve`): fixed keys in a branch are fixed keys of the param, unless the
    /// branch is a component of a type the build reads (`typed`: the component of a param read by
    /// its type, `ReportSpec` of `reportBuilder.validate`, or a branch the param declares as read
    /// by type, `SchemaByMetadata::READ_BY_TYPE`).
    fn fixed(s: &Value, resolve: &dyn Fn(&Value) -> Option<Value>, typed: &[String]) -> bool {
        let Some(m) = s.as_object() else {
            return false;
        };
        if m.contains_key(extensions::Ext::BodyRef.key()) {
            return false;
        }
        let has_props = m
            .get("properties")
            .and_then(Value::as_object)
            .is_some_and(|p| !p.is_empty());
        let map = matches!(m.get("additionalProperties"), Some(Value::Object(a)) if !a.is_empty())
            || m.contains_key("patternProperties");
        if has_props && !map {
            return true;
        }
        ["anyOf", "oneOf", "allOf"]
            .iter()
            .filter_map(|k| m.get(*k).and_then(Value::as_array))
            .flatten()
            .filter(|b| {
                let named = b
                    .get("$ref")
                    .and_then(Value::as_str)
                    .and_then(|r| r.strip_prefix("#/components/schemas/"));
                !named.is_some_and(|n| typed.iter().any(|t| t == n))
            })
            .any(|b| resolve(b).is_some_and(|r| fixed(&r, resolve, typed)))
    }
    /// The schema a `$ref` names, through a chain of them: the components of the param first, then
    /// those of the document.
    fn resolve<'a>(
        s: &'a Value,
        own: &'a serde_json::Map<String, Value>,
        shared: &'a serde_json::Map<String, Value>,
    ) -> Option<&'a Value> {
        let mut s = s;
        for _ in 0..16 {
            let Some(name) = s
                .get("$ref")
                .and_then(Value::as_str)
                .and_then(|r| r.strip_prefix("#/components/schemas/"))
            else {
                return Some(s);
            };
            s = own.get(name).or_else(|| shared.get(name))?;
        }
        None
    }
    let app = app();
    let doc = openrpc::document(&app);
    let shared = doc.openrpc["components"]["schemas"]
        .as_object()
        .cloned()
        .unwrap_or_default();
    let input_ctx = engine::prelude::InputCtx::new(&app, &[]);
    let infos: Vec<(String, Vec<rpc_kit::ObjectParam>)> = app
        .rpc_methods()
        .map(|m| (m.name().to_string(), m.info().objects.clone()))
        .chain(
            server::usecases::methods().map(|m| (m.name().to_string(), m.info().objects.clone())),
        )
        .collect();
    // The components the build reads by their types: those an object param read by its type is.
    let read_by_type: Vec<String> = infos
        .iter()
        .flat_map(|(_, objects)| objects)
        .filter(|o| o.by_metadata_because().is_none())
        .filter_map(|o| {
            o.described().0["$ref"]
                .as_str()
                .and_then(|r| r.strip_prefix("#/components/schemas/"))
                .map(str::to_string)
        })
        .collect();
    let mut bad = Vec::new();
    let (mut by_type, mut by_metadata) = (0, 0);
    for (name, objects) in &infos {
        for o in objects {
            let (schema, comps) = o.described();
            let own = resolve(&schema, &comps, &shared);
            if own.is_none() {
                bad.push(format!(
                    "{name}({}): схема {} посилається на компонент, якого немає",
                    o.path(),
                    o.type_name()
                ));
            }
            match o.by_metadata_because() {
                None => {
                    by_type += 1;
                    // The check of the input is the type's: a closed type refuses an unknown key.
                    let closed = own.is_some_and(|s| s["additionalProperties"] == json!(false));
                    if closed {
                        let mut params = json!({"__unknown": 1});
                        for seg in o.path().rsplit('.') {
                            let mut m = serde_json::Map::new();
                            m.insert(seg.to_string(), params);
                            params = Value::Object(m);
                        }
                        if o.errors_in(&params, input_ctx.kit()).is_empty() {
                            bad.push(format!(
                                "{name}({}): {} закритий, але перевірка входу не відмовила невідомому ключу",
                                o.path(),
                                o.type_name()
                            ));
                        }
                    }
                }
                Some(why) => {
                    by_metadata += 1;
                    if why.trim().chars().count() < 20 {
                        bad.push(format!(
                            "{name}({}): {} — причина ручної схеми «{why}» нічого не пояснює",
                            o.path(),
                            o.type_name()
                        ));
                    }
                    let mut typed = o.read_by_type();
                    typed.extend(read_by_type.iter().cloned());
                    let resolver = |b: &Value| resolve(b, &comps, &shared).cloned();
                    if own.is_some_and(|s| fixed(s, &resolver, &typed)) {
                        bad.push(format!(
                            "{name}({}): {} — ручна схема з фіксованими ключами: це тип, який має розбирати обробник (ObjectParam::of)",
                            o.path(),
                            o.type_name()
                        ));
                    }
                }
            }
        }
    }
    eprintln!("параметри-об'єкти: за типом {by_type}, за метаданими {by_metadata}");
    assert!(by_type > 0 && by_metadata > 0);
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// The user-facing texts (`ParsedObject::TEXTS`) of a type that reads an input or a part of the
/// wizard draft name fields of that type. A key that names none (a misprint, a renamed field) is
/// never shown, and the user gets the text of the schema with the JSON path instead. The test
/// covers every object param of every method and every part of the draft, with no list.
#[test]
fn every_text_of_a_parsed_type_names_a_field_of_it() {
    let app = app();
    let mut bad = Vec::new();
    for m in app.rpc_methods() {
        for o in &m.info().objects {
            for key in o.texts_off_schema() {
                bad.push(format!(
                    "{}({}): {} — текст під ключем «{key}», а поля такого немає",
                    m.name(),
                    o.path(),
                    o.type_name()
                ));
            }
        }
    }
    for m in server::usecases::methods() {
        for o in &m.info().objects {
            for key in o.texts_off_schema() {
                bad.push(format!(
                    "{}({}): {} — текст під ключем «{key}», а поля такого немає",
                    m.name(),
                    o.path(),
                    o.type_name()
                ));
            }
        }
    }
    let parts: Vec<_> = app.setup_steps().iter().filter_map(|s| s.part()).collect();
    for p in &parts {
        for key in p.texts_off_schema() {
            bad.push(format!(
                "draft.modules.{}: текст під ключем «{key}», а поля такого немає",
                p.module()
            ));
        }
    }
    assert!(parts.len() >= 3, "частин майстра: {}", parts.len());
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// No param of a method is published as a bare object: an object schema says what it holds (its
/// properties, the schema of its values, a reference or a union). The walk follows the references
/// into the components; zero tolerance, with no list of exceptions.
#[test]
fn no_param_is_a_bare_object() {
    fn bare(s: &Value) -> bool {
        let Some(m) = s.as_object() else {
            return false;
        };
        m.get("type") == Some(&json!("object"))
            // A body chosen by the type of the object (`x-bodyRef`: `doc:{type}`) is described.
            && ![
                "properties",
                "$ref",
                "oneOf",
                "anyOf",
                "allOf",
                "patternProperties",
                extensions::Ext::BodyRef.key(),
            ]
            .iter()
            .any(|k| m.contains_key(*k))
            && !matches!(m.get("additionalProperties"), Some(Value::Object(a)) if !a.is_empty())
    }
    fn walk(
        s: &Value,
        path: String,
        comps: &serde_json::Map<String, Value>,
        seen: &mut BTreeSet<String>,
        out: &mut Vec<String>,
    ) {
        if bare(s) {
            out.push(path.clone());
        }
        let Some(m) = s.as_object() else { return };
        if let Some(name) = m
            .get("$ref")
            .and_then(Value::as_str)
            .and_then(|r| r.strip_prefix("#/components/schemas/"))
            && seen.insert(name.to_string())
            && let Some(def) = comps.get(name)
        {
            walk(def, format!("{path}→{name}"), comps, seen, out);
        }
        for (k, v) in m {
            match k.as_str() {
                "properties" | "patternProperties" => {
                    for (p, ps) in v.as_object().into_iter().flatten() {
                        walk(ps, format!("{path}.{p}"), comps, seen, out);
                    }
                }
                "items" | "additionalProperties" | "not" => {
                    walk(v, format!("{path}[]"), comps, seen, out)
                }
                "oneOf" | "anyOf" | "allOf" => {
                    for (i, x) in v.as_array().into_iter().flatten().enumerate() {
                        walk(x, format!("{path}|{i}"), comps, seen, out);
                    }
                }
                _ => {}
            }
        }
    }
    let app = app();
    let doc = openrpc::document(&app);
    let comps = doc.openrpc["components"]["schemas"]
        .as_object()
        .cloned()
        .unwrap_or_default();
    let mut found = Vec::new();
    for m in doc.openrpc["methods"].as_array().unwrap() {
        let name = m["name"].as_str().unwrap();
        for p in m["params"].as_array().into_iter().flatten() {
            let mut seen = BTreeSet::new();
            walk(
                &p["schema"],
                format!("{name}({})", p["name"].as_str().unwrap()),
                &comps,
                &mut seen,
                &mut found,
            );
        }
    }
    assert!(
        found.is_empty(),
        "параметри-об'єкти без схеми ({}):\n{}",
        found.len(),
        found.join("\n")
    );
}

/// What the description of the open build (`docs/api/`, published with the open code: the OpenRPC
/// document, the pages, the guides and the examples) may still contain from the private side, by
/// class. Zero is the condition for opening the repository; until then the numbers only go down,
/// and a lower count fails until the constant is lowered, as with [`MAX_MISSING`]:
///
/// * `question-code`: the codes of questions in the knowledge base (a prefix, `-Q`, a number) in
///   the descriptions that come from the doc comments of the code and in the examples;
/// * `internal-path`: paths of the internal documentation in the descriptions;
/// * `decision`: the old kind of the norm of a notice, `{"kind": "DECISION"}` (a decision of the
///   knowledge base); the open build names a reading `READING` and gives nothing more about it
///   (`notices.list`: the question and the variant belong to the Enterprise explanations);
/// * `norm-check`: a reference to the law that says whether it was checked against the primary
///   source (`{"act": …, "verified": …}`). This also belongs to the explanations, so the open build
///   leaves it out (`engine::platform::explain::present_norm`). The `verified` flag of an edition
///   of a financial statement form (`statements.edition.list`) is not a reference to the law;
/// * `explanation`: the methods and the rules of the explanations (`doc.explanation.*`,
///   `meta.calcRules`, `calcRule:<code>`), which leave the open build.
const PRIVATE_TRACES: &[(&str, usize)] = &[
    // The examples of notices.list, meta.invariants and review.check.list take the first items
    // without a reading's basis; the open build gives the kind `READING` and no `verified`; and the
    // doc comments of the code name no question and no internal document.
    ("question-code", 0),
    ("internal-path", 0),
    ("decision", 0),
    ("norm-check", 0),
    ("explanation", 2),
];

/// The catalogues of the open build give no basis of a norm (that belongs to the Enterprise
/// explanations): no reference to the law says whether it was checked against the primary source
/// (`engine::platform::explain::present_norm`), and no notice calls its norm a decision of the
/// knowledge base. The `docs/api` examples show three items of a catalogue
/// ([`the_open_description_carries_no_private_trace`]); this test reads every catalogue in full.
#[test]
fn the_open_build_gives_no_basis_of_a_norm() {
    let app = app();
    let mut conn = app.open_in_memory().unwrap();
    let norm = regex::Regex::new(r#""act":"[^"]*"[^{}]*\}"#).unwrap();
    let checked = regex::Regex::new(r#""act":[^{}]*"verified":"#).unwrap();
    for method in [
        "meta.invariants",
        "meta.policyOptions",
        "meta.model",
        "review.check.list",
        "notices.list",
    ] {
        let (v, _) = app
            .call(&mut conn, method, json!({}))
            .unwrap_or_else(|e| panic!("{method}: {e:?}"));
        let text = serde_json::to_string(&v).unwrap();
        assert!(
            norm.is_match(&text),
            "{method}: no reference to the law at all"
        );
        assert!(
            !checked.is_match(&text),
            "{method}: a reference to the law with `verified`: {}",
            checked.find(&text).map_or("", |m| m.as_str())
        );
        assert!(!text.contains(r#""kind":"DECISION""#), "{method}");
    }
}

/// The GitHub owners the open description may name: those of the public repository and of the
/// invented one in the examples (`server::bug_report::github::EXAMPLE_REPO`).
const OPEN_OWNERS: &[&str] = &["Systemer-agency", "example-org"];

/// Collects the files of `docs/api/` (`*.md`, `*.json`, in every folder), with paths relative to
/// it.
fn published_files(dir: &Path, base: &Path, out: &mut Vec<(String, String)>) {
    let mut entries: Vec<PathBuf> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    entries.sort();
    for p in entries {
        if p.is_dir() {
            published_files(&p, base, out);
        } else if p.extension().is_some_and(|x| x == "md" || x == "json") {
            let rel = p.strip_prefix(base).unwrap().display().to_string();
            out.push((rel, std::fs::read_to_string(&p).unwrap()));
        }
    }
}

/// The description of the open build never contains a private repository, a home directory or a
/// repository of reports other than the invented one, and it keeps each class of [`PRIVATE_TRACES`]
/// within its number (a ratchet down to zero).
#[test]
fn the_open_description_carries_no_private_trace() {
    let dir = program().join("engine/docs/api");
    let mut files = Vec::new();
    published_files(&dir, &dir, &mut files);
    assert!(
        files.len() > 100,
        "{} files in engine/docs/api",
        files.len()
    );
    let classes: Vec<(&str, regex::Regex)> = vec![
        (
            "question-code",
            regex::Regex::new(r"\b[A-Z]{2,5}-Q\d+\b").unwrap(),
        ),
        // The folder of development documents, written with a character class so that this pattern
        // is not itself the trace that the leak scanner of the export looks for.
        ("internal-path", regex::Regex::new(r"docs/de[v]/").unwrap()),
        (
            "decision",
            regex::Regex::new(r#""kind":\s*"DECISION""#).unwrap(),
        ),
        (
            "norm-check",
            regex::Regex::new(r#""act":[^{}]*"verified":"#).unwrap(),
        ),
        (
            "explanation",
            regex::Regex::new(r"doc\.explanation\.|meta\.calcRules|calcRule:").unwrap(),
        ),
    ];
    let owner = regex::Regex::new(r"github\.com/([\w.-]+)/").unwrap();
    let home = regex::Regex::new(r"/home/[\w.-]+/|/Users/[\w.-]+/|[A-Za-z]:\\+Users\\").unwrap();
    let report_repo = regex::Regex::new(r#""(?:repo|filesRepo)":\s*"([^"]*)""#).unwrap();
    let examples = [
        server::bug_report::github::EXAMPLE_REPO,
        server::bug_report::github::EXAMPLE_FILES_REPO,
    ];
    let mut never = Vec::new();
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    let mut first: BTreeMap<&str, String> = BTreeMap::new();
    for (name, text) in &files {
        for c in owner.captures_iter(text) {
            if !OPEN_OWNERS.contains(&&c[1]) {
                never.push(format!(
                    "{name}: a repository of GitHub outside the open ones"
                ));
            }
        }
        if home.is_match(text) {
            never.push(format!("{name}: a home directory"));
        }
        for c in report_repo.captures_iter(text) {
            if !examples.contains(&&c[1]) {
                never.push(format!(
                    "{name}: a repository of reports that is not the invented one"
                ));
            }
        }
        for (class, re) in &classes {
            let n = re.find_iter(text).count();
            if n > 0 {
                *counts.entry(class).or_default() += n;
                first.entry(class).or_insert_with(|| name.clone());
            }
        }
    }
    never.dedup();
    assert!(never.is_empty(), "{}", never.join("\n"));
    let mut problems = Vec::new();
    for (class, max) in PRIVATE_TRACES {
        let n = counts.get(class).copied().unwrap_or_default();
        if n > *max {
            problems.push(format!(
                "{class}: {n} > {max} — the open description must not get more of it (first in {})",
                first.get(class).map_or("—", String::as_str)
            ));
        } else if n < *max {
            problems.push(format!(
                "{class}: {n} < {max} — fewer now: lower PRIVATE_TRACES to {n}"
            ));
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}
