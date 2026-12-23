//! The module checklist as tests. The template stays a complete module on the core: it builds
//! alone, owns its codes, mirrors the registers it declares, names the Rust tests of its rules, and
//! its README lists what it registers. `cargo test --workspace` (`make lint test`) runs these
//! tests, so the template cannot rot. A module made from the template keeps this file, which checks
//! the copy the same way.
//!
//! It does not repeat what `App::build` itself rejects (the module then fails to build in every one
//! of its tests): document, catalog, register, report and print form codes outside the module's
//! namespace (D03, as for its methods, rules, policy and tables); a document type without its own
//! print form (ст. 9 Закону 996-XIV) or without the marker of its type; and a document or report
//! without a place in the menu (D13).

use std::path::{Path, PathBuf};

use engine::App;
use engine::prelude::*;
use engine::testing::{FnDocument, TestApp};

use super::support::app;

const MODULE: &str = "template";

fn crate_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// The root of the program, three levels up from `modules/template/backend`: `ce/` in the monorepo,
/// or the repository root when it is a separate repository.
fn program() -> PathBuf {
    crate_dir().join("../../..")
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// Every code the module registers, with its kind: catalogs, documents, registers, reports, print
/// forms, RPC methods, rules over the books, policy options, calculators, closing steps and
/// extensions.
fn codes(app: &App) -> Vec<(&'static str, String)> {
    let mut out = Vec::new();
    for m in app.catalog_metas().filter(|m| m.module() == MODULE) {
        out.push(("catalog", m.code.clone()));
    }
    for m in app.document_metas().filter(|m| m.module() == MODULE) {
        out.push(("document", m.code.clone()));
    }
    for r in app.register_defs() {
        if app.register_module(&r.code) == Some(MODULE) {
            out.push(("register", r.code.clone()));
        }
    }
    for m in app.report_metas().filter(|m| m.module() == MODULE) {
        out.push(("report", m.code.clone()));
    }
    for m in app.print_form_metas().filter(|m| m.module == MODULE) {
        out.push(("print form", m.code.clone()));
    }
    for m in app.rpc_methods().filter(|m| m.ext().module == MODULE) {
        out.push(("method", m.name().to_string()));
    }
    for i in app
        .invariant_infos()
        .into_iter()
        .filter(|i| i.module == MODULE)
    {
        out.push(("rule", i.code.clone()));
    }
    for o in app.policy_options().filter(|o| o.module == MODULE) {
        out.push(("policy option", o.path()));
    }
    for c in app.calculators() {
        if app.calculator_module(c.code()) == Some(MODULE) {
            out.push(("calculator", c.code().to_string()));
        }
    }
    for s in app.closing_steps() {
        if app.closing_step_module(s.code()) == Some(MODULE) {
            out.push(("closing step", s.code().to_string()));
        }
    }
    for e in app
        .extensions()
        .iter()
        .filter(|e| e.module.as_str() == MODULE)
    {
        out.push(("extension", e.short_name().to_string()));
    }
    out
}

#[test]
fn the_module_builds_alone_on_the_core_and_its_manifest_holds() {
    let t = app();
    let m = t.app.manifest(MODULE).expect("the manifest of the module");
    assert_eq!(m.version.as_deref(), Some(mod_template::VERSION));
    assert!(
        m.summary.is_some(),
        "no line of the module in `api.overview`"
    );
    // The module code gives the RPC prefix and the policy section without any declaration; the
    // module owns nothing else.
    assert_eq!(m.rpc_prefixes, Vec::<String>::new());
    assert_eq!(m.policy_sections, Vec::<String>::new());
    assert!(
        t.app
            .rpc_method("template.balance.get")
            .is_some_and(|r| r.ext().module == MODULE)
    );
    // Of the extension points the module reads only the optional work calendar and has no
    // `requires`, so it builds alone (this test).
    let points = |p: &[engine::platform::manifest::PointRef]| -> Vec<String> {
        p.iter().map(|p| p.name.to_string()).collect()
    };
    assert_eq!(points(&m.requires), Vec::<String>::new());
    assert_eq!(points(&m.uses), vec!["work_calendar".to_string()]);
    assert_eq!(points(&m.gathers), Vec::<String>::new());
    // Nothing is registered outside what the manifest declares: a method outside the namespace
    // would fail the build (D03), and the declaration checks report nothing else either.
    let own: Vec<_> = t
        .app
        .declaration_findings()
        .iter()
        .filter(|f| f.module == MODULE)
        .collect();
    assert_eq!(own, Vec::<&engine::platform::declare::Finding>::new());
}

#[test]
fn every_code_of_the_module_has_its_prefix() {
    let t = app();
    let codes = codes(&t.app);
    let kinds: Vec<&str> = codes.iter().map(|(k, _)| *k).collect();
    for kind in [
        "catalog",
        "document",
        "register",
        "report",
        "print form",
        "method",
        "rule",
        "policy option",
        "calculator",
        "closing step",
        "extension",
    ] {
        assert!(kinds.contains(&kind), "the template registers no {kind}");
    }
    for (kind, code) in &codes {
        let ok = match *kind {
            // `build` refuses a code outside the namespace of the module (D03): the objects, the
            // methods, the rules, the policy, and since epoch 8 the calculators and the closing
            // steps too (`<space>.<name>`)
            "catalog" | "document" | "register" | "report" | "print form" | "method" | "rule"
            | "policy option" => true,
            // An extension is named by its type: the target is not the module's.
            "extension" => true,
            _ => code.starts_with(&format!("{MODULE}.")),
        };
        assert!(ok, "{kind} `{code}` has no prefix of the module");
    }
}

/// Each register of the module is either moved by its documents, and then mirrors its account, or
/// derived: written only by a calculator of the module (its `writes`). A derived register needs no
/// mirror, because the rule `<calculator>.incremental_equals_full` checks it against a full
/// recalculation.
#[test]
fn every_register_of_the_module_has_a_mirror_and_is_moved_by_a_document() {
    let t = app();
    for r in t.app.register_defs() {
        if t.app.register_module(&r.code) != Some(MODULE) {
            continue;
        }
        let derived = t.app.calculators().iter().any(|c| {
            t.app.calculator_module(c.code()) == Some(MODULE)
                && c.writes().registers.contains(&r.code.as_str())
        });
        if derived {
            continue;
        }
        assert!(
            t.app.mirrors().iter().any(|m| m.register == r.code),
            "register `{}` has no ledger mirror",
            r.code
        );
        assert!(
            t.app.document_metas().any(|d| d.module() == MODULE
                && d.related
                    .iter()
                    .any(|x| x.code.as_deref() == Some(r.code.as_str()))),
            "no document of the module declares the movements of `{}` (`moves`)",
            r.code
        );
    }
}

#[test]
fn every_method_has_a_typed_result_and_its_errors() {
    let t = app();
    for m in t.app.rpc_methods().filter(|m| m.ext().module == MODULE) {
        let info = m.info();
        assert!(
            !info.input.is_null(),
            "{}: no LIVR schema of the input",
            m.name()
        );
        assert!(
            info.result.is_some(),
            "{}: the result is not typed",
            m.name()
        );
        assert!(
            !m.info().description.is_empty(),
            "{}: no description",
            m.name()
        );
    }
}

#[test]
fn every_rule_names_its_norm_its_tests_and_its_legal_documents() {
    let t = app();
    let root = program();
    let rules: Vec<_> = t
        .app
        .invariant_infos()
        .into_iter()
        .filter(|i| i.module == MODULE)
        .collect();
    assert!(!rules.is_empty());
    for i in rules {
        let m = &i.meta;
        assert!(m.norm.is_given(), "{}: no norm", m.code);
        // A rule's accounting scenarios are not module code: whoever keeps the cases maps the rule
        // code to them; a Rust test that the rule names must be in the file it names.
        for test in &m.tests {
            let (file, name) = test
                .split_once("::")
                .unwrap_or_else(|| panic!("{}: a test is `<file>.rs::<test>`: {test}", m.code));
            assert!(
                file.ends_with(".rs"),
                "{}: a test is `<file>.rs::<test>`: {test}",
                m.code
            );
            // The test is named from the root of the program (`engine/…`, `modules/…`).
            let file = file.strip_prefix("ce/").unwrap_or(file);
            assert!(
                read(&root.join(file)).contains(&format!("fn {name}(")),
                "{}: no test {test}",
                m.code
            );
        }
        for ty in &m.legal_paths {
            assert!(
                t.app.document_meta(ty).is_some(),
                "{}: legal_paths names unknown document `{ty}`",
                m.code
            );
        }
    }
}

#[test]
fn the_readme_names_everything_the_module_registers() {
    let t = app();
    let readme = read(&crate_dir().join("README.md"));
    for (kind, code) in codes(&t.app) {
        let code = code
            .strip_prefix(&format!("policy.{MODULE}."))
            .unwrap_or(&code);
        assert!(
            readme.contains(&format!("`{code}`")),
            "README.md does not name the {kind} `{code}`"
        );
    }
}

#[test]
fn the_template_is_a_workspace_member_and_not_part_of_the_server() {
    let backend = crate_dir().join("../../..");
    let workspace = read(&backend.join("Cargo.toml"));
    assert!(
        workspace.contains("\"modules/template/backend\""),
        "not a workspace member"
    );
    // The demo database snapshot and the `ledgerd` API do not include the template: the server
    // builds without it (its tests use it as a module of another edition).
    let server = read(&backend.join("engine/crates/server/Cargo.toml"));
    let built = server.split("[dev-dependencies]").next().unwrap_or(&server);
    assert!(
        !built.contains("mod-template"),
        "the server depends on the template"
    );
    // (its accounting scenarios exist and run in the scenario runner, as the golden test
    // `template_cases`)
}

/// The template is the reference: none of the lists of accepted violations of
/// `cargo xtask check-deps` rules and of the term dictionary (`engine/xtask/allow/*`) names any of
/// its files. It has no silent fallbacks (each is an error or a `// saturate:` with its reason), a
/// section and a field are named by their types, and its texts follow the dictionary. A module made
/// from the template checks its own crate the same way (by the folder of the crate, not a fixed
/// name).
#[test]
fn no_allowlist_of_the_rules_names_the_template() {
    let krate = crate_dir();
    let folder = krate
        .file_name()
        .and_then(|n| n.to_str())
        .expect("the folder of the crate");
    let needle = format!("crates/{folder}/");
    let allow = krate.join("../../../engine/xtask/allow");
    let mut files: Vec<PathBuf> = std::fs::read_dir(&allow)
        .unwrap_or_else(|e| panic!("{}: {e}", allow.display()))
        .map(|e| e.expect("an entry of engine/xtask/allow").path())
        .filter(|p| p.is_file())
        .collect();
    files.sort();
    assert!(!files.is_empty(), "no lists in {}", allow.display());
    let found: Vec<String> = files
        .iter()
        .flat_map(|path| {
            let name = path.file_name().map(|n| n.to_string_lossy().into_owned());
            read(path)
                .lines()
                .filter(|l| !l.trim_start().starts_with('#') && l.contains(&needle))
                .map(|l| {
                    format!(
                        "engine/xtask/allow/{}: {l}",
                        name.clone().unwrap_or_default()
                    )
                })
                .collect::<Vec<_>>()
        })
        .collect();
    assert!(
        found.is_empty(),
        "the lists of accepted violations name the template:\n{}",
        found.join("\n")
    );
}

/// The dictionary of semantic group names: the same meaning has the same name in every module. A
/// new name goes into the guide first.
const GROUP_NAMES: &[&str] = &[
    "Податки",
    "Розрахунки",
    "Сума",
    "Ціни",
    "Облік",
    "Контакти",
    "Керівництво",
    "Підстава",
    "Строки",
    "Умови",
    "Особисті дані",
    "Характеристики",
    "Коди статистики",
    "Звітність",
    "Платіжна інструкція",
];

/// Layout rule findings for the header of a type: a type with 8+ visible fields has 2–6 groups of
/// at most 8 fields, named from the dictionary; a read-only field says where its value comes from;
/// a time of day has the semantic `TIME`.
fn layout_findings(code: &str, fields: &[FieldMeta]) -> Vec<String> {
    let visible: Vec<&FieldMeta> = fields.iter().filter(|f| !f.hidden && !f.service).collect();
    let mut groups: Vec<(&str, usize)> = Vec::new();
    for f in &visible {
        if let Some(g) = f.facet.as_deref() {
            match groups.iter_mut().find(|(name, _)| *name == g) {
                Some((_, n)) => *n += 1,
                None => groups.push((g, 1)),
            }
        }
    }
    let mut out = Vec::new();
    if visible.len() >= 8 && !(2..=6).contains(&groups.len()) {
        out.push(format!(
            "{code}: {} visible header fields need 2–6 groups, not {}",
            visible.len(),
            groups.len()
        ));
    }
    for (g, n) in &groups {
        if !GROUP_NAMES.contains(g) {
            out.push(format!("{code}: the group «{g}» is not in the dictionary"));
        }
        if *n > 8 {
            out.push(format!("{code}: the group «{g}» has {n} fields, at most 8"));
        }
    }
    for f in &visible {
        if f.read_only && f.hint.as_deref().is_none_or(str::is_empty) {
            out.push(format!(
                "{code}.{}: a read-only field says where its value comes from (`hint`)",
                f.name
            ));
        }
        if f.kind == FieldKind::String
            && f.label.starts_with("Час")
            && f.semantic != Some(FieldSemantic::Time)
        {
            out.push(format!(
                "{code}.{}: a time of day has the semantic TIME",
                f.name
            ));
        }
    }
    out
}

/// Applies the layout rules to every type of the module `module` in the app `app`; a catalog also
/// has 1–3 `summary` fields and the fields searched while typing (`search_by`).
fn layout_findings_of(app: &App, module: &str) -> Vec<String> {
    let mut out = Vec::new();
    for d in app.document_metas().filter(|m| m.module() == module) {
        out.extend(layout_findings(&d.code, &d.fields));
    }
    for c in app.catalog_metas().filter(|m| m.module() == module) {
        out.extend(layout_findings(&c.code, &c.fields));
        let summary = c.fields.iter().filter(|f| f.summary).count();
        if !(1..=3).contains(&summary) {
            out.push(format!("{}: 1–3 `summary` fields, not {summary}", c.code));
        }
        if c.search_by.is_empty() {
            out.push(format!("{}: no `search_by`", c.code));
        }
    }
    out
}

#[test]
fn every_form_of_the_module_follows_the_layout_rules() {
    let t = app();
    assert_eq!(layout_findings_of(&t.app, MODULE), Vec::<String>::new());
}

/// The example of the semantic groups of a header: the core accepts it, it follows the rules, and
/// the groups come in the order of filling.
#[test]
fn the_example_of_the_groups_in_the_guide_follows_the_layout_rules() {
    // The example's module is whichever module registers it (`App::build` rejects any other, D01):
    // here, the test module.
    let trip = DocumentTypeMeta::new("tpl_trip", "Відрядження водія", "Відрядження водіїв", "")
        // No group means the document itself: number, date, organization (standard), driver,
        // vehicle.
        .field(FieldMeta::reference("employee", "Водій", "employee").required())
        .field(FieldMeta::reference(
            "vehicle",
            "Транспортний засіб",
            "vehicle",
        ))
        .field(FieldMeta::string("orderNumber", "Номер наказу"))
        .field(FieldMeta::date("orderDate", "Дата наказу"))
        .field(FieldMeta::date("departureDate", "Дата виїзду").required())
        .field(FieldMeta::string("departureTime", "Час виїзду").semantic(FieldSemantic::Time))
        .field(FieldMeta::date("returnDate", "Дата повернення"))
        .field(FieldMeta::string("returnTime", "Час повернення").semantic(FieldSemantic::Time))
        .field(
            FieldMeta::int("days", "Днів у відрядженні")
                .read_only()
                .computed()
                .hint("Рахується з дат виїзду й повернення, обидва дні включно"),
        )
        .field(FieldMeta::reference("currency", "Валюта", "currency"))
        .field(FieldMeta::amount("perDiem", "Добові за день").currency_of("currency"))
        .field(
            // A read-only amount: `App::build` marks it as computed, and the module explains it.
            FieldMeta::amount("amount", "Сума добових")
                .read_only()
                .currency_of("currency")
                .hint("Рахується: добові за день × днів у відрядженні"),
        )
        .field(FieldMeta::account("expenseAccount", "Рахунок витрат"))
        .field(FieldMeta::reference("division", "Підрозділ", "division"))
        .facet("Підстава", &["orderNumber", "orderDate"])
        .facet(
            "Строки",
            &[
                "departureDate",
                "departureTime",
                "returnDate",
                "returnTime",
                "days",
            ],
        )
        .facet("Сума", &["currency", "perDiem", "amount"])
        .facet("Облік", &["expenseAccount", "division"]);
    let t = TestApp::builder()
        .platform(print::PrintModule)
        .module(mod_template::TemplateModule)
        .configure(move |app| {
            app.document(FnDocument::new(trip.clone(), |_ctx, _doc| {
                Ok(MovementSet::new())
            }));
        })
        .build();
    let meta = t.app.document_meta("tpl_trip").expect("the example");
    assert_eq!(
        layout_findings("tpl_trip", &meta.fields),
        Vec::<String>::new()
    );
    let mut order: Vec<&str> = Vec::new();
    for g in meta.fields.iter().filter_map(|f| f.facet.as_deref()) {
        if !order.contains(&g) {
            order.push(g);
        }
    }
    assert_eq!(order, ["Підстава", "Строки", "Сума", "Облік"]);
    let field = |name: &str| meta.header_field(name).expect(name);
    // `App::build`: the pattern of a time of day, the computed read-only amount
    assert!(
        field("departureTime")
            .constraints
            .as_ref()
            .is_some_and(|c| c.pattern.is_some())
    );
    assert!(field("amount").computed && field("days").computed);
}
