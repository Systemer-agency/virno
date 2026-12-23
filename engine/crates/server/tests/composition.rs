//! The composition of an edition (`server::Composition`): the open build is the Community edition
//! (`Composition::of(&edition_community::EDITION)`: the engine platform and the edition's list of
//! modules), from which the snapshots (`engine/xtask/ownership.json`, `rpc.discover`, `docs/api`)
//! are made; another edition is the open build plus its modules. What an edition adds lives only in
//! the namespace of its modules: every module, object, method and generated page of the open build
//! stays as it is, with the same owner (the test «редакція = відкрита + її модулі»).
//!
//! The modules of an edition here are `mod-template` (a regulated module of the engine SDK, outside
//! the open build) and an over-ledger module through `module_host::bridge`.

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

use engine::{App, ModuleTier};
use module_sdk::decl::HelpPage;
use module_sdk::registrar::ModuleManifest;
use module_sdk::{ExtensionModule, ExtensionRegistrar};
use server::Composition;
use server::modules::CORE;

/// The codes of the open build in registration order: the platform of the engine and the table of
/// the Community edition.
fn table() -> Vec<&'static str> {
    server::modules::entries_of(&edition_community::EDITION)
        .iter()
        .map(|e| e.code())
        .collect()
}

/// The code of `mod-template`.
const TEMPLATE: &str = "template";

/// A module over the books for the composition: a page of help, no ledger.
struct Projects;

/// The code of [`Projects`].
const PROJECTS: &str = "projects_demo";

module_sdk::sdk_requirement!(PROJECTS_SDK = "1.x");

impl ExtensionModule for Projects {
    fn manifest(&self) -> ModuleManifest {
        ModuleManifest {
            code: PROJECTS.parse().unwrap(),
            label: "Проєкти (перевірка складу)".into(),
            summary: "Модуль над обліком для тесту складу редакції".into(),
            version: "0.1.0".into(),
            sdk: PROJECTS_SDK,
        }
    }

    fn register(&self, r: &mut ExtensionRegistrar) {
        r.help_page(HelpPage {
            slug: "projects-demo".parse().unwrap(),
            title: "Проєкти".into(),
            markdown: "# Проєкти\n\nСторінка модуля над обліком.\n".into(),
        });
    }
}

fn edition() -> Composition {
    Composition::of(&edition_community::EDITION)
        .with_module("mod-template", &mod_template::TemplateModule)
}

fn codes(app: &App) -> Vec<String> {
    app.modules().iter().map(|m| m.code.clone()).collect()
}

/// Every object of an app by kind: «code» → owner module.
fn inventory(app: &App) -> BTreeMap<&'static str, BTreeMap<String, String>> {
    let collect = |pairs: Vec<(String, String)>| pairs.into_iter().collect();
    BTreeMap::from([
        (
            "document",
            collect(
                app.document_metas()
                    .map(|m| (m.code.clone(), m.module().to_string()))
                    .collect(),
            ),
        ),
        (
            "catalog",
            collect(
                app.catalog_metas()
                    .map(|m| (m.code.clone(), m.module().to_string()))
                    .collect(),
            ),
        ),
        (
            "register",
            collect(
                app.register_defs()
                    .map(|r| {
                        let owner = app.register_module(&r.code).unwrap_or_default();
                        (r.code.clone(), owner.to_string())
                    })
                    .collect(),
            ),
        ),
        (
            "infoRegister",
            collect(
                app.info_register_defs()
                    .map(|r| {
                        let owner = app.info_register_module(&r.code).unwrap_or_default();
                        (r.code.clone(), owner.to_string())
                    })
                    .collect(),
            ),
        ),
        (
            "report",
            collect(
                app.report_metas()
                    .map(|m| (m.code.clone(), m.module().to_string()))
                    .collect(),
            ),
        ),
        (
            "closingStep",
            collect(
                app.closing_step_infos()
                    .into_iter()
                    .map(|s| (s.code, s.module))
                    .collect(),
            ),
        ),
        (
            "printForm",
            collect(
                app.print_form_metas()
                    .map(|m| (m.code.clone(), m.module.clone()))
                    .collect(),
            ),
        ),
        (
            "rpc",
            collect(
                app.rpc_methods()
                    .map(|m| (m.name().to_string(), m.ext().module.clone()))
                    .collect(),
            ),
        ),
        (
            "module",
            collect(
                app.modules()
                    .iter()
                    .map(|m| (m.code.clone(), m.code.clone()))
                    .collect(),
            ),
        ),
    ])
}

/// Whether `code` is in the namespace of the module `module` (`template`, `template.…`,
/// `template_…` of a table, `template-…` of a page).
fn in_namespace(code: &str, module: &str) -> bool {
    code == module
        || [".", "_", "-", ":"]
            .iter()
            .any(|sep| code.starts_with(&format!("{module}{sep}")))
}

/// «edition = open + its modules»: every object of `open` is in `edition` with the same owner, and
/// every object `edition` adds is owned by one of `added` and is in its namespace.
fn assert_open_and_its_modules(open: &App, edition: &App, added: &[&str]) {
    let open_inv = inventory(open);
    let edition_inv = inventory(edition);
    let mut problems = Vec::new();
    for (kind, objects) in &open_inv {
        let theirs = &edition_inv[kind];
        for (code, owner) in objects {
            match theirs.get(code) {
                Some(o) if o == owner => {}
                Some(o) => problems.push(format!("{kind} {code}: owner {owner} → {o}")),
                None => problems.push(format!("{kind} {code}: gone from the edition")),
            }
        }
        for (code, owner) in theirs {
            if objects.contains_key(code) {
                continue;
            }
            let ok = added.iter().any(|m| owner == m && in_namespace(code, m));
            if !ok {
                problems.push(format!(
                    "{kind} {code} (owner {owner}): added outside the namespace of {added:?}"
                ));
            }
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn the_open_composition_is_the_table_of_the_server() {
    let entries = Composition::of(&edition_community::EDITION)
        .entries()
        .expect("the open build");
    let table = table();
    let open: Vec<&str> = entries.iter().map(|e| e.code()).collect();
    assert_eq!(open, table);
    let app = Composition::of(&edition_community::EDITION)
        .build_app(None)
        .expect("the open build");
    let short = server::build_app_of(&edition_community::EDITION, None).expect("server::build_app");
    assert_eq!(codes(&app), codes(&short));
    assert_eq!(inventory(&app), inventory(&short));
}

/// The engine builds alone: the platform of the engine without any module ([`Composition::bare`]).
#[test]
fn the_engine_builds_without_any_module() {
    let app = Composition::bare()
        .build_app(None)
        .expect("the engine alone");
    assert_eq!(codes(&app), ["engine", "print", "regforms"]);
}

#[test]
fn a_module_of_another_edition_stands_before_closing() {
    let app = edition().build_app(None).expect("the edition builds");
    let codes = codes(&app);
    let at = |c: &str| codes.iter().position(|x| x == c).unwrap();
    assert_eq!(at(TEMPLATE) + 1, at("closing"), "{codes:?}");
    // The rest keeps the order of the table.
    let without: Vec<&String> = codes.iter().filter(|c| *c != TEMPLATE).collect();
    assert_eq!(without, table());
}

#[test]
fn an_edition_is_the_open_build_and_its_modules() {
    let open = Composition::of(&edition_community::EDITION)
        .build_app(None)
        .expect("the open build");
    let with_template = edition().build_app(None).expect("the edition builds");
    assert_open_and_its_modules(&open, &with_template, &[TEMPLATE]);
    assert!(
        with_template
            .document_metas()
            .any(|m| m.module() == TEMPLATE),
        "the template brings its documents"
    );

    // The generated API reference (docs/api): every line of the open build stays; a line the
    // edition adds names the template (its code or its label), and a line of the open build that it
    // changes is extended by such a line (a list of the modules, of the types).
    let open_docs = server::api_docs::render(&open);
    let edition_docs = server::api_docs::render(&with_template);
    let mut changed = Vec::new();
    // The index and the guide count the methods and the types and hash the document: their numbers
    // change with any module; the OpenRPC document is compared by its objects below.
    let whole = ["README.md", "agent-guide.md", "openrpc.json"];
    for (path, text) in open_docs
        .iter()
        .filter(|(p, _)| !whole.contains(&p.as_str()))
    {
        let Some(theirs) = edition_docs.get(path) else {
            changed.push(format!("{path}: gone"));
            continue;
        };
        changed.extend(changed_lines(path, text, theirs));
    }
    for path in edition_docs.keys().filter(|p| !open_docs.contains_key(*p)) {
        if !path.contains(TEMPLATE) {
            changed.push(format!("{path}: added outside the template"));
        }
    }
    changed.extend(changed_objects(
        &open_docs["openrpc.json"],
        &edition_docs["openrpc.json"],
    ));
    let mut by_file: BTreeMap<&str, usize> = BTreeMap::new();
    for c in &changed {
        *by_file.entry(c.split(':').next().unwrap()).or_default() += 1;
    }
    assert!(
        changed.is_empty(),
        "{} lines {by_file:?}:\n{}",
        changed.len(),
        changed
            .iter()
            .take(40)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}

/// The objects of the OpenRPC document the template changes or adds outside its namespace, each
/// with why: the list only shrinks (a new one fails the test).
const OUTSIDE_THE_NAMESPACE: &[(&str, &str)] = &[
    // The safekeeping contract on the counterparty card (`extensions/counterparty.rs`): an
    // extension adds its fields to a catalog of the core, and the schema of the card does not name
    // the module of a field.
    ("schema catalog:counterparty", "розширення картки ядра"),
    // The shared schemas are named by the Rust type (`schemars`): a type of a module needs no
    // prefix of its module, so two editions may name two types alike.
    ("schema TermsClass", "тип шаблону без префікса модуля"),
    // A schema of the kernel (`kernel::trace`), published once a method of the build refers to it.
    ("schema TraceSource", "спільна схема ядра"),
    // The reference to a document of `TraceSource`: since the explanations are a module of
    // Enterprise (the Enterprise module `explanations`) no method of the open build publishes it.
    ("schema TraceDocRef", "спільна схема ядра"),
];

/// The OpenRPC document: every method and every shared schema of the open build is in the edition,
/// unchanged unless it names the template (a list of the document types); every method and schema
/// the edition adds belongs to the template (except those in [`OUTSIDE_THE_NAMESPACE`]).
fn changed_objects(open: &str, edition: &str) -> Vec<String> {
    let open: serde_json::Value = serde_json::from_str(open).unwrap();
    let edition: serde_json::Value = serde_json::from_str(edition).unwrap();
    let methods = |d: &serde_json::Value| -> BTreeMap<String, serde_json::Value> {
        d["methods"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| (m["name"].as_str().unwrap().to_string(), m.clone()))
            .collect()
    };
    let schemas = |d: &serde_json::Value| -> BTreeMap<String, serde_json::Value> {
        d["components"]["schemas"]
            .as_object()
            .map(|o| o.iter().map(|(k, v)| (k.clone(), v.clone())).collect())
            .unwrap_or_default()
    };
    let mut out = Vec::new();
    for (what, ours, theirs) in [
        ("method", methods(&open), methods(&edition)),
        ("schema", schemas(&open), schemas(&edition)),
    ] {
        for (name, value) in &ours {
            let known = OUTSIDE_THE_NAMESPACE
                .iter()
                .any(|(k, _)| *k == format!("{what} {name}"));
            match theirs.get(name) {
                None => out.push(format!("openrpc.json: {what} {name} gone")),
                Some(v) if v == value => {}
                Some(v) if names_the_template(&v.to_string()) || known => {}
                Some(_) => out.push(format!(
                    "openrpc.json: {what} {name} changed, naming nothing of the template"
                )),
            }
        }
        for name in theirs.keys().filter(|n| !ours.contains_key(*n)) {
            let known = OUTSIDE_THE_NAMESPACE
                .iter()
                .any(|(k, _)| *k == format!("{what} {name}"));
            // A schema of a type of the template (`TemplateBalanceRow`).
            if !names_the_template(&name.to_lowercase()) && !known {
                out.push(format!(
                    "openrpc.json: {what} {name} added outside the template"
                ));
            }
        }
    }
    out
}

/// Whether a line names the template: its code or its label.
fn names_the_template(line: &str) -> bool {
    line.contains(TEMPLATE) || line.contains("Відповідальне зберігання")
}

/// The lines of `open` the edition lost or changed without naming the template, and the lines
/// it added that do not name it.
fn changed_lines(path: &str, open: &str, edition: &str) -> Vec<String> {
    if open == edition {
        return Vec::new();
    }
    let mut theirs: BTreeMap<&str, usize> = BTreeMap::new();
    for l in edition.lines() {
        *theirs.entry(l).or_default() += 1;
    }
    let mut removed = Vec::new();
    for l in open.lines() {
        match theirs.get_mut(l) {
            Some(n) if *n > 0 => *n -= 1,
            _ => removed.push(l),
        }
    }
    let added: Vec<&str> = theirs
        .into_iter()
        .flat_map(|(l, n)| std::iter::repeat_n(l, n))
        .collect();
    let mut out: Vec<String> = added
        .iter()
        .filter(|l| !names_the_template(l))
        .map(|l| format!("{path}: + {l}"))
        .collect();
    for r in removed {
        // A changed line: an added line naming the template begins as it did.
        let head: String = r.chars().take(12).collect();
        let extended = added
            .iter()
            .any(|a| names_the_template(a) && a.starts_with(&head));
        if !extended {
            out.push(format!("{path}: - {r}"));
        }
    }
    out
}

#[test]
fn a_module_over_the_books_stands_after_every_regulated_one() {
    let entries = edition()
        .with_extension_module("projects-demo", &Projects)
        .entries()
        .expect("the edition");
    let codes: Vec<&str> = entries.iter().map(|e| e.code()).collect();
    assert_eq!(codes.last(), Some(&PROJECTS), "{codes:?}");
    let at = |c: &str| codes.iter().position(|x| *x == c).unwrap();
    assert_eq!(at(TEMPLATE) + 1, at("closing"), "{codes:?}");
    // The regulated modules keep their order regardless of what is added over the books.
    let regulated: Vec<&str> = edition()
        .entries()
        .unwrap()
        .iter()
        .map(|e| e.code())
        .collect();
    assert_eq!(&codes[..codes.len() - 1], regulated.as_slice());
}

#[test]
fn an_edition_with_a_module_over_the_books_is_the_open_build_and_its_modules() {
    let app = edition()
        .with_extension_module("projects-demo", &Projects)
        .build_app(None)
        .expect("the edition builds");
    let tier = |code: &str| app.manifest(code).unwrap().tier;
    for m in app.modules() {
        assert_eq!(
            m.code == PROJECTS,
            tier(&m.code) == ModuleTier::Extension,
            "only the module over the books is of its tier: {}",
            m.code
        );
    }
    let open = Composition::of(&edition_community::EDITION)
        .build_app(None)
        .expect("the open build");
    assert_open_and_its_modules(&open, &app, &[TEMPLATE, PROJECTS]);
    // The help titles name the page of the module (a calculation rule of a module may refer to its
    // own page); the open build has no such page.
    let page = |a: &App| a.help_pages().any(|(id, _)| id == "projects-demo");
    assert!(
        page(&app),
        "the page of the module among the titles of the help"
    );
    assert!(app.help_title("projects-demo", "").is_some());
    assert!(!page(&open));
}

#[test]
fn modules_come_off_with_those_that_require_them_but_never_the_core() {
    let without = Composition::of(&edition_community::EDITION)
        .without(&["inventory"])
        .entries()
        .expect("known module");
    let left: BTreeSet<&str> = without.iter().map(|e| e.code()).collect();
    for gone in ["inventory", "retail", "production", "consignment"] {
        assert!(!left.contains(gone), "{gone}: {left:?}");
    }
    assert!(left.contains("trade") && left.contains(CORE));
    Composition::of(&edition_community::EDITION)
        .without(&["inventory"])
        .build_app(None)
        .expect("the server without inventory builds");

    let refusal = |c: Composition| c.entries().map(|_| ()).unwrap_err().to_string();
    let core = refusal(Composition::of(&edition_community::EDITION).without(&[CORE]));
    assert!(core.contains("ядро"), "{core}");
    let unknown =
        refusal(Composition::of(&edition_community::EDITION).without(&["no_such_module"]));
    assert!(
        unknown.contains("«no_such_module»") && unknown.contains("немає"),
        "{unknown}"
    );
    // The template is known only to the edition that has it.
    assert!(
        Composition::of(&edition_community::EDITION)
            .without(&[TEMPLATE])
            .entries()
            .is_err()
    );
    let back = edition()
        .without(&[TEMPLATE])
        .build_app(None)
        .expect("the edition without its module");
    assert_eq!(
        codes(&back),
        codes(
            &Composition::of(&edition_community::EDITION)
                .build_app(None)
                .unwrap()
        )
    );
    // A module twice is a defect of the composition.
    let twice = refusal(edition().with_module("mod-template", &mod_template::TemplateModule));
    assert!(twice.contains("двічі"), "{twice}");
}

/// The list in the build variable `OBLIK_MODULES_OFF`: comma-separated codes, with spaces and empty
/// items ignored; an empty list means the open build.
#[test]
fn the_build_list_narrows_the_open_build() {
    let codes = |c: Composition| -> Vec<String> {
        c.entries()
            .unwrap()
            .iter()
            .map(|e| e.code().to_string())
            .collect()
    };
    let open = codes(Composition::of(&edition_community::EDITION));
    assert_eq!(
        codes(Composition::of(&edition_community::EDITION).without_listed("")),
        open
    );
    assert_eq!(
        codes(Composition::of(&edition_community::EDITION).without_listed(" , ")),
        open
    );
    let narrowed =
        codes(Composition::of(&edition_community::EDITION).without_listed(" fuel, retail ,"));
    assert!(!narrowed.iter().any(|c| c == "fuel" || c == "retail"));
    assert_eq!(narrowed.len() + 2, open.len(), "{narrowed:?}");
    assert!(
        Composition::of(&edition_community::EDITION)
            .without_listed("fuel,nonsense")
            .entries()
            .is_err()
    );
}
