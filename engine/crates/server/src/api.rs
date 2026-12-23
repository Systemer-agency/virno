//! What the program says about itself in the OpenRPC document. The server is the composition root,
//! so it registers in the engine's [`engine::platform::api::openrpc::ApiCatalog`] what only it
//! knows: the product; its own methods (the descriptions in the server-level registry,
//! `usecases::registry`, plus what [`Publish`] adds: access, modes, `serverPassword`); the
//! `api.guide` recipes (its own, `guides/*.yaml`, and those the modules list in their manifests,
//! `Manifest::guide`); the product concepts; and one line about each module.
//!
//! `build.rs` embeds the method examples (`engine/docs/api/examples/<method>.json`, written by the
//! scenario runner) as [`EXAMPLES`]; they go into `examples` / `x-errorExamples` of the Method
//! Objects.
//!
//! The question the user is asked before a call (`x-confirmText`, and `x-irreversible` with its
//! reason for what cannot be undone the ordinary way) is declared next to the method as one
//! [`engine::usecase::Consent`]: `Command::CONSENT` for the use cases of the engine and the modules
//! (a query and a trial ask nothing), `ServerUseCase::CONSENT` for the server's own.

use engine::AppBuilder;
use engine::platform::api::openrpc::{Guide, Product, Publish, Published};
use engine::usecase::{AgentPolicy, AuditPolicy, Effect};
use serde_json::Value;

use crate::usecases::{ServerAccess, ServerExt};

mod embedded {
    include!(concat!(env!("OUT_DIR"), "/api_examples.rs"));
}

pub use embedded::EXAMPLES;

/// The server-level recipes (`api.guide`): starting from nothing with a database, a user and an
/// organization. Modules provide their own (`Manifest::guide`, [`module_guides`]).
pub const GUIDES: &[&str] = &[include_str!("../guides/getting_started.yaml")];

/// The recipes the modules give in their manifests: `(module, YAML text)`, in registration
/// order.
pub fn module_guides(manifests: &[engine::Manifest]) -> Vec<(String, String)> {
    manifests
        .iter()
        .flat_map(|m| m.guides.iter().map(|g| (m.code.to_string(), g.clone())))
        .collect()
}

/// One line about each core and platform module for `api.overview`, without the module name (the
/// label is shown next to it); a module of the build provides its own in its manifest
/// ([`engine::Manifest::summary`]).
const CORE_SUMMARIES: &[(&str, &str)] = &[
    (
        "engine",
        "Довідники, документи, проведення, план рахунків, звіти ГК",
    ),
    ("print", "PDF документів і звітів, XLSX"),
    ("regforms", "XML для ДПС за XSD, перевірка, журнал подань"),
    ("server", "Бази (режим app), вхід, сеанси"),
];

/// `x-valuesFrom` for the params of print, the regulated reports and the server level:
/// `(method or prefix with a dot, param, source, what)`; a module names those for its own values in
/// its manifest ([`engine::Manifest::values_from`]).
const VALUES_FROM: &[(&str, &str, &str, &str)] = &[
    (
        "print.catalogItem",
        "type",
        "meta.catalogTypes",
        "код типу довідника (code)",
    ),
    (
        "print.form.list",
        "catalogType",
        "meta.catalogTypes",
        "код типу довідника (code)",
    ),
    (
        "print.form.list",
        "report",
        "meta.reports",
        "код звіту (code)",
    ),
    ("print.report", "code", "meta.reports", "код звіту (code)"),
    (
        "print.reportXlsx",
        "code",
        "meta.reports",
        "код звіту (code)",
    ),
    ("print.", "form", "print.form.list", "код друкованої форми"),
    (
        "regforms.",
        "form",
        "regforms.form.list",
        "код форми (form)",
    ),
    (
        "regforms.",
        "forms",
        "regforms.form.list",
        "коди форм (form)",
    ),
    (
        "infobase.reset",
        "template",
        "infobase.template.list",
        "код шаблону",
    ),
];

/// Registers the product, the methods of the server level, the recipes, the concepts and the
/// regulated reports of the modules (`regform:<code>`).
pub fn register(app: &mut AppBuilder) {
    // The composition root registers as the core.
    let mut c = app.core();
    regforms::api::register_api(&mut c);
    // In a debug build the full application does not start if a catalogue of norms has a history
    // that does not reach back to the lower bound of the accounting, or a card that contradicts
    // itself: the same check as the test `norms_cover_history`
    #[cfg(debug_assertions)]
    c.contribute::<engine::app::BuildChecks>(engine::norms::cover::build_check);
    // The titles and headings of the help pages, from engine/docs/help/ and from the pages the
    // modules of the build bring: the explanation of a calculation rule names its help.
    let pages = crate::help::index_of(c.view().module_help_pages());
    c.help_titles(pages.into_iter().map(|p| {
        let headings = p.headings.into_iter().map(|h| (h.anchor, h.text)).collect();
        (p.id, p.title, headings)
    }));
    // The BAS/1С words the help knows (`engine/docs/help/synonyms.yaml`), so `api.search` also
    // finds sections, processors and settings by them.
    c.help_synonyms(help_synonyms());
    let view = c.view();
    let guides = module_guides(view.manifests());
    // The examples of the methods the modules bring with themselves (a module of another edition:
    // the server embeds only `docs/api/examples` of the open build).
    let module_examples: Vec<(&'static str, &'static str)> = view
        .manifests()
        .iter()
        .flat_map(|m| m.api_examples.iter().copied())
        .collect();
    // What the modules declare in their manifests: the summary and the sources of their params'
    // values.
    let summaries: Vec<(String, String)> = view
        .manifests()
        .iter()
        .filter_map(|m| m.summary.clone().map(|s| (m.code.to_string(), s)))
        .collect();
    let module_values: Vec<(String, String, String, String)> = view
        .manifests()
        .iter()
        .flat_map(|m| m.values_from.iter().cloned())
        .collect();
    let catalog = c.api_catalog();
    catalog.product(Product {
        name: "chekchek".into(),
        summary: "Бухгалтерський і податковий облік за законодавством України (заміна BAS/1С): документи з проводками, ПДВ, зарплата, ОЗ, закриття періодів, звітність і XML для ДПС.".into(),
        version: env!("CARGO_PKG_VERSION").into(),
    });
    catalog.methods(crate::usecases::methods().map(|m| -> &'static Published { m.info() }));
    // `x-valuesFrom` for code-valued params of the layers above the engine; the engine's own
    // (`doc.new {type}`, `report.run {code}` …) are in its generator
    for (method, param, source, what) in VALUES_FROM {
        catalog.values_from(method, param, source, what);
    }
    for (method, param, source, what) in &module_values {
        catalog.values_from(method, param, source, what);
    }
    // Engine methods that exist only for the single database of `serve --db`: in app mode the
    // server answers −32601 to them. Their declared mode comes from the dispatcher table.
    for method in crate::rpc::features::serve_only_methods() {
        catalog.modes(method, &["SERVE"]);
    }
    for (module, summary) in CORE_SUMMARIES {
        catalog.module_summary(module, summary);
    }
    for (module, summary) in &summaries {
        catalog.module_summary(module, summary);
    }
    catalog
        .concept(
            "base",
            "Бази",
            "infobase.list — бази; нова — infobase.create {name, template, firstUser: {name}} (дає token), шаблони — infobase.template.list.",
        )
        .concept(
            "closing",
            "Закриття місяця",
            "closing.month.preview {org, period} — закриття без запису з діагностиками; closing.month.close — закрити (x-confirmText: спершу спитайте людину); closing.month.reopen — відкрити.",
        )
        .concept(
            "regforms",
            "Звітність до ДПС",
            "regforms.preview {org, form, period} — XML і помилки без запису; regforms.export — подання в журнал.",
        );
    for (_, text) in GUIDES
        .iter()
        .map(|t| ("server".to_string(), (*t).to_string()))
        .chain(guides)
    {
        match serde_yaml::from_str::<Guide>(&text) {
            Ok(guide) => {
                catalog.guide(guide);
            }
            // A broken recipe is a defect of the build: the test of the recipes names it.
            Err(e) => tracing::error!("рецепт api.guide не прочитано: {e}"),
        }
    }
    for (method, text) in EXAMPLES.iter().copied().chain(module_examples) {
        match serde_json::from_str::<serde_json::Value>(text) {
            Ok(file) => {
                catalog.examples(method, file);
            }
            // A broken file is a defect of the build: api_examples_inventory names it.
            Err(e) => tracing::error!(method, "приклади методу не прочитано: {e}"),
        }
    }
}

/// Help synonyms as `(word, expansion)` pairs; empty without the file.
fn help_synonyms() -> Vec<(String, String)> {
    let Some(text) = crate::help::synonyms() else {
        return Vec::new();
    };
    match serde_yaml::from_str::<std::collections::BTreeMap<String, String>>(&text) {
        Ok(m) => m.into_iter().collect(),
        Err(e) => {
            // A broken file is a defect of the build: the test of the help pages names it.
            tracing::error!("engine/docs/help/synonyms.yaml не прочитано: {e}");
            Vec::new()
        }
    }
}

/// The hint of `serverPassword`.
const SERVER_PASSWORD_HINT: &str =
    "Пароль адміністратора програми; неправильний чи відсутній — 1007 SERVER_PASSWORD";

/// What the document publishes of a method of the server besides the description of the kit.
impl Publish for ServerExt {
    fn module(&self) -> &str {
        "server"
    }

    fn x_access(&self) -> String {
        self.access.x_access()
    }

    fn agent(&self) -> AgentPolicy {
        self.agent
    }

    /// No server method takes `dryRun` (dry runs are planned by the engine), so the core lists
    /// which dry runs a read token may call.
    fn read_token_dry_run(&self) -> bool {
        false
    }

    fn read_only(&self) -> bool {
        self.read_only
    }

    /// `NEVER` for every writing method: the server changes files, sessions and the database
    /// registry outside any database transaction, so there is nothing to roll back. Dry runs are
    /// planned by the engine (the generator publishes this only for writing methods).
    fn dry_run(&self) -> Option<&'static str> {
        Some("NEVER")
    }

    fn receipt(&self) -> Option<&'static str> {
        self.receipt.map(crate::usecases::ServerReceipt::code)
    }

    fn audit(&self) -> AuditPolicy {
        if self.read_only {
            AuditPolicy::Skip
        } else {
            AuditPolicy::Auto
        }
    }

    fn audit_kind(&self) -> Option<engine::audit::AuditKind> {
        None
    }

    fn effect(&self) -> Option<Effect> {
        Some(self.effect)
    }

    fn consent(&self) -> engine::usecase::Consent {
        self.consent
    }

    fn speed(&self) -> Option<engine::usecase::Speed> {
        self.speed
    }

    fn api_only(&self) -> Option<&str> {
        self.api_only
    }

    fn output(&self) -> &Value {
        static NONE: Value = Value::Null;
        &NONE
    }

    fn calc_rules(&self) -> &[String] {
        &[]
    }

    fn modes(&self) -> Vec<String> {
        server_modes(self)
    }

    fn published_input(&self, input: &Value) -> Value {
        with_server_password(self.access, input.clone())
    }

    fn published_hints(&self, hints: &[(String, String)]) -> Vec<(String, String)> {
        hints
            .iter()
            .cloned()
            .chain(takes_server_password(self.access).map(|_| {
                (
                    crate::server_admin::PARAM.to_string(),
                    SERVER_PASSWORD_HINT.to_string(),
                )
            }))
            .collect()
    }
}

/// Whether a method with `access` takes `serverPassword` (`crate::server_admin`): `Some(true)` if
/// always, `Some(false)` if instead of a session in the database or to change it.
pub(crate) fn takes_server_password(access: ServerAccess) -> Option<bool> {
    match access {
        ServerAccess::ServerAdmin(_) => Some(true),
        ServerAccess::InBaseOrServerAdmin(_)
        | ServerAccess::ServerSetup
        | ServerAccess::FirstPassword(_) => Some(false),
        ServerAccess::Anonymous
        | ServerAccess::Local
        | ServerAccess::InBase(..)
        | ServerAccess::Base(_) => None,
    }
}

/// Adds `serverPassword` to the LIVR schema of a method with `access` if the method takes one. The
/// dispatcher reads the param and removes it before the use case validates the rest (`crate::rpc`).
fn with_server_password(access: ServerAccess, schema: Value) -> Value {
    let Some(required) = takes_server_password(access) else {
        return schema;
    };
    let rules = if required {
        serde_json::json!(["required", "string", {"max_length": 128}])
    } else {
        serde_json::json!(["string", {"max_length": 128}])
    };
    match schema {
        Value::Object(mut map) => {
            map.insert(crate::server_admin::PARAM.into(), rules);
            Value::Object(map)
        }
        // A method without params (`NoInput`): the password is its one param.
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) | Value::Array(_) => {
            serde_json::json!({crate::server_admin::PARAM: rules})
        }
    }
}

/// The application's recipes, parsed (for tests), as `(module that gives it, result)`: the server
/// level (`server`) and every module (`Manifest::guide`).
pub fn parsed_guides(app: &engine::App) -> Vec<(String, Result<Guide, String>)> {
    GUIDES
        .iter()
        .map(|t| ("server".to_string(), (*t).to_string()))
        .chain(module_guides(app.manifests()))
        .map(|(module, text)| {
            (
                module,
                serde_yaml::from_str::<Guide>(&text).map_err(|e| e.to_string()),
            )
        })
        .collect()
}

/// `x-serverModes` of a server-level method. `APP` means a directory of databases (`ledgerd app`
/// and `ledgerd serve --data-dir`); `DESKTOP` means `ledgerd app` only, where the loopback is «this
/// computer» (`crate::profile`): `server.shutdown` does not exist in the `server` profile (-32601;
/// the process stops on SIGTERM). An empty list means every mode.
fn server_modes(m: &ServerExt) -> Vec<String> {
    if m.desktop_only {
        vec!["DESKTOP".into()]
    } else if m.app_mode_only {
        vec!["APP".into()]
    } else {
        Vec::new()
    }
}
