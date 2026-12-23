//! API v2: the application's OpenRPC document and its projections for progressive discovery.
//!
//! One source, many views. [`document`] builds the full **OpenRPC 1.4.1** document (JSON Schema
//! draft-07) from the method registry (`App::rpc_methods`, the kit's descriptions
//! [`rpc_kit::MethodInfo`]) and the registries of the services above the engine ([`Publish`]), the
//! metadata (document, catalog and report types) and what the composition root registers in the
//! [`ApiCatalog`] slot (server-level methods, recipes, product concepts). The `api.*` methods
//! ([`discovery`]) are projections of that one document, so they cannot disagree:
//!
//! | level | method | what |
//! |---|---|---|
//! | 1 | `api.overview` | the system, concepts, conventions, errors, modules: an agent's first call |
//! | 2 | `api.module {code}` | the methods and model of a module or namespace |
//! | 3 | `api.method {name}` | one Method Object with the components it references |
//! | 3 | `api.schema {ref}` | one component: `doc:<type>`, `catalog:<type>`, `report:<code>`, `schema:<Name>`, `error:<KEY>` |
//! | — | `api.search {query}` | methods, document and catalog types, reports, recipes |
//! | — | `api.guide {topic?}` | recipes: tested sequences of calls |
//! | — | `api.prompt {transport}` | the instruction for an LLM agent, generated from the same document |
//!
//! With a session or an agent token the levels answer **for the caller** ([`caller`]): what the
//! caller may not see is left out, and what it sees but may not do is marked `available: false`
//! with the reason; `rpc.discover` is the same for everybody.
//!
//! The document is computed once per [`App`] (it depends only on the build, not on a database) and
//! identified by `apiHash`: `sha256:` and 16 hex digits of its canonical JSON. Every projection
//! returns it and accepts `ifNoneMatch`.
//!
//! What the generator needs from a use case is additive to the framework
//! (`usecase::{ErrorCode, Effect}`, `Command::{ERRORS, EFFECT, CONSENT}`, `result_schema`): untyped
//! results are `{}` with `x-untyped: true`, a ratchet that only shrinks.
//!
//! Method examples are calls of the accounting scenarios, collected by the case runner into
//! `engine/docs/api/examples/<method>.json`; the composition root registers them
//! ([`ApiCatalog::examples`]), and the generator puts them into each Method Object's `examples`
//! (Example Pairing Objects) and `x-errorExamples` ([`examples`]).

pub mod bodies;
pub mod caller;
pub mod compact;
pub mod components;
pub mod contrib;
pub mod discovery;
pub mod examples;
pub mod extensions;
mod generate;
pub mod guides;
pub mod livr;
pub mod prompt;
pub mod refs;
pub mod words;

use crate::platform::api::openrpc::extensions::Ext;
use std::sync::{Arc, OnceLock};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::app::{App, AppBuilder};
use crate::usecase::{AgentPolicy, AuditPolicy, Consent, Effect, EngineExt};

pub use contrib::{DiscoveryExtension, DiscoveryExtensions};
pub(crate) use generate::effect_with;
pub use generate::{api_hash, canonical_json};
pub use guides::{Guide, GuideStep};

/// The OpenRPC version of the document.
pub const OPENRPC_VERSION: &str = "1.4.1";

/// What the document generator reads of a method besides the kit's description: what the serving
/// service adds ([`rpc_kit::MethodInfo::ext`]). The engine implements it for its methods
/// ([`EngineExt`]); a service above the engine (the server level: `infobase.*`, `auth.*`, …)
/// implements it for its own and registers the descriptions of its registry in the catalogue
/// ([`ApiCatalog::methods`]). The dispatcher and the document read the same method description.
pub trait Publish: Send + Sync {
    /// The owner shown as `x-module`.
    fn module(&self) -> &str;
    /// `x-access`.
    fn x_access(&self) -> String;
    /// Whether an agent token may call the method (`x-agent`).
    fn agent(&self) -> AgentPolicy;
    /// A dry run of the method is open to an agent token of reading (`x-dryRun` `READ`, [`Ext::DryRun`]).
    fn read_token_dry_run(&self) -> bool;
    /// Whether the method changes nothing (no `x-audit`; its `x-kind` is `QUERY`).
    fn read_only(&self) -> bool;
    /// Who may run the method with `dryRun: true`, as its type declares (`x-dryRun`: `NEVER`,
    /// `PERSON`, `READ`); `None` for a method of the old traits, for which only
    /// [`Publish::read_token_dry_run`] says so. Published only for a method that writes.
    fn dry_run(&self) -> Option<&'static str> {
        None
    }
    /// What the call returns besides its response (`x-receipt`): a command's receipt type, or
    /// `FILE` for a query ([`crate::usecase::RECEIPT_KINDS`]).
    fn receipt(&self) -> Option<&'static str> {
        None
    }
    /// The speed of a read-only method (`x-speed`); `None` for a method that writes.
    fn speed(&self) -> Option<crate::usecase::Speed>;
    /// The rule for a speed that depends on the params (`x-speedRule`).
    fn speed_rule(&self) -> Option<&'static str> {
        None
    }
    /// Whether the call holds the writer for long while other writes wait (`x-blocksOthers`).
    fn blocks_others(&self) -> bool {
        false
    }
    /// The class of a trial, which runs on the writer and yields to others (`x-holdsWriter`).
    fn holds_writer(&self) -> Option<&'static str> {
        None
    }
    /// A long change in the background with a `jobId` (`x-kind: JOB`).
    fn job(&self) -> bool {
        false
    }
    /// How long a call (for a job, one step) may hold the database writer (`x-hold`); `None` for a
    /// server method, which declares no class.
    fn hold(&self) -> Option<crate::usecase::Hold> {
        None
    }
    /// How a writing method is recorded in the change journal.
    fn audit(&self) -> AuditPolicy;
    /// The operation's journal group; `None` if it follows from the method name.
    fn audit_kind(&self) -> Option<crate::audit::AuditKind>;
    /// What the method changes, if it declares this itself (`x-effect`).
    fn effect(&self) -> Option<Effect>;
    /// What the user is asked before the call (`x-confirmText`, `x-irreversible`).
    fn consent(&self) -> Consent;
    /// Why the method has no screen (`x-apiOnly`, [`crate::usecase::Command::API_ONLY`]); `None` if
    /// it has one or is not an engine method.
    fn api_only(&self) -> Option<&str> {
        None
    }
    /// The result tables (`result.x-tables`); `null` if not described.
    fn output(&self) -> &Value;
    /// The calculation rules for the method's numbers (`x-calcRules`).
    fn calc_rules(&self) -> &[String];
    /// The server modes the method exists in (`x-serverModes`); if empty, those the catalogue names
    /// ([`ApiCatalog::modes`]), or else every mode.
    fn modes(&self) -> Vec<String>;
    /// The LIVR schema the document publishes for `input` (the use case schema), including the
    /// params of the service's dispatcher (`serverPassword`).
    fn published_input(&self, input: &Value) -> Value;
    /// The hints of the params the document publishes for `hints`, those of the use case.
    fn published_hints(&self, hints: &[(String, String)]) -> Vec<(String, String)>;
}

/// A method's description as the generator reads it, regardless of which service serves it.
pub type Published = rpc_kit::MethodInfo<dyn Publish>;

impl Publish for EngineExt {
    fn module(&self) -> &str {
        &self.module
    }

    fn x_access(&self) -> String {
        self.access.x_access()
    }

    fn agent(&self) -> AgentPolicy {
        self.agent
    }

    fn read_token_dry_run(&self) -> bool {
        EngineExt::read_token_dry_run(self)
    }

    fn dry_run(&self) -> Option<&'static str> {
        use crate::usecase::DryRun;
        let marked = match self.dry_run {
            Some(d) => d,
            // No declared dry run (a trial, a raw test method): only the closed list's mark says
            // so.
            None if self.read_token_dry_run => DryRun::ReadToken,
            None => return None,
        };
        Some(match marked {
            DryRun::Never => "NEVER",
            DryRun::Person => "PERSON",
            DryRun::ReadToken => "READ",
        })
    }

    fn receipt(&self) -> Option<&'static str> {
        // A read that returns a file but declares no receipt.
        self.receipt
            .or_else(|| (self.read_only && self.export.is_some()).then_some("FILE"))
    }

    fn speed(&self) -> Option<crate::usecase::Speed> {
        use crate::usecase::{ReadClass, Speed};
        // Published only for a query (`x-effect: NONE`, also by `AuditPolicy::Skip`).
        Some(match (self.speed, self.read_only) {
            (Some(speed), _) => speed,
            // A read without a declared speed: the class of its reads.
            (None, true) => match self.read_class {
                ReadClass::Fast => Speed::Fast,
                ReadClass::SlowOnLargeData => Speed::SlowOnLargeData,
            },
            // A `Trial` (`closing.month.preview`) or a raw test method: write code running on the
            // trial executor, with untyped reads, so it makes no claim of `FAST`.
            (None, false) => Speed::SlowOnLargeData,
        })
    }

    fn speed_rule(&self) -> Option<&'static str> {
        self.speed_rule
    }

    fn blocks_others(&self) -> bool {
        matches!(self.hold, crate::usecase::Hold::Long(_))
    }

    fn holds_writer(&self) -> Option<&'static str> {
        self.trial.map(crate::usecase::TrialClass::code)
    }

    fn job(&self) -> bool {
        self.job
    }

    fn hold(&self) -> Option<crate::usecase::Hold> {
        Some(self.hold)
    }

    fn read_only(&self) -> bool {
        self.read_only
    }

    fn audit(&self) -> AuditPolicy {
        self.audit
    }

    fn audit_kind(&self) -> Option<crate::audit::AuditKind> {
        self.audit_kind
    }

    fn effect(&self) -> Option<Effect> {
        self.effect
    }

    fn consent(&self) -> Consent {
        self.consent
    }

    fn api_only(&self) -> Option<&str> {
        self.api_only.as_deref()
    }

    fn output(&self) -> &Value {
        &self.output
    }

    fn calc_rules(&self) -> &[String] {
        &self.calc_rules
    }

    fn modes(&self) -> Vec<String> {
        Vec::new()
    }

    fn published_input(&self, input: &Value) -> Value {
        input.clone()
    }

    fn published_hints(&self, hints: &[(String, String)]) -> Vec<(String, String)> {
        hints.to_vec()
    }
}

/// A basic product concept for `api.overview` (`concepts`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Concept {
    pub code: String,
    pub label: String,
    pub text: String,
}

/// What the program is (`api.overview.system`, `info` of the OpenRPC document).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Product {
    /// «chekchek».
    pub name: String,
    /// One paragraph: what the system does.
    pub summary: String,
    /// The program version (`info.version`); if empty, the engine version.
    pub version: String,
}

/// What the composition root (and, later, the modules) register for the OpenRPC document: the
/// `App` extension slot of this module (`CoreBuilder::api_catalog`).
#[derive(Default)]
pub struct ApiCatalog {
    pub(crate) product: Product,
    /// The method descriptions of the services above the engine ([`ApiCatalog::methods`]).
    pub(crate) extra: Vec<&'static Published>,
    pub(crate) modes: Vec<(String, Vec<String>)>,
    pub(crate) effects: Vec<(String, Effect)>,
    pub(crate) concepts: Vec<Concept>,
    pub(crate) guides: Vec<Guide>,
    pub(crate) module_summaries: Vec<(String, String)>,
    pub(crate) examples: Vec<(String, Value)>,
    pub(crate) regforms: Vec<RegformSchema>,
    pub(crate) schemas: Vec<(String, SchemaFn)>,
    /// `x-valuesFrom` for the params of higher layers:
    /// `(method or prefix with a dot, param, source method, what)`.
    pub(crate) values_from: Vec<(String, String, String, String)>,
    /// The ways of `api.prompt {transport}` the channels of the composition bring, after `HTTP`
    /// ([`ApiCatalog::prompt_way`]).
    pub(crate) ways: Vec<prompt::Way>,
    /// The paragraphs of the guide for agents that the composition's channels provide
    /// ([`ApiCatalog::agent_note`]).
    pub(crate) agent_notes: Vec<&'static str>,
    cache: OnceLock<Arc<ApiDocument>>,
}

/// Builds a named schema of the document from the assembled application (the options the
/// modules registered, …).
pub type SchemaFn = fn(&App) -> Value;

/// A regulated report (a tax form of the ДПС) as the OpenRPC document describes it: the component
/// `regform:<code>` (`api.schema`), which `api.search` finds as `REGFORM`. The composition root
/// registers the build's forms ([`ApiCatalog::regform`]), because the engine does not know the
/// forms crate.
#[derive(Debug, Clone, PartialEq)]
pub struct RegformSchema {
    /// The code of the form (`J0200126`).
    pub code: String,
    pub title: String,
    /// The module that registered the form.
    pub module: String,
    /// JSON Schema (draft-07) of the form: its `params`, its `values` (the lines) and what it
    /// is for (`x-form`).
    pub schema: Value,
}

impl ApiCatalog {
    /// The builder's slot (created empty on first use).
    pub(crate) fn of(app: &mut AppBuilder) -> &mut ApiCatalog {
        app.slot_mut::<ApiCatalog>()
    }

    /// The product: name, summary and version of the program.
    pub fn product(&mut self, product: Product) -> &mut Self {
        self.product = product;
        self
    }

    /// Adds the methods of a service above the engine's dispatcher (the server level), from its
    /// registry descriptions. They replace engine methods of the same name, since the server
    /// answers instead; a later description of a name replaces the earlier one.
    pub fn methods(&mut self, methods: impl IntoIterator<Item = &'static Published>) -> &mut Self {
        for method in methods {
            self.extra.retain(|m| m.name != method.name);
            self.extra.push(method);
        }
        self
    }

    /// The server modes a registered method exists in (`system.reset`: only `SERVE`).
    pub fn modes(&mut self, method: &str, modes: &[&str]) -> &mut Self {
        self.modes.push((
            method.to_string(),
            modes.iter().map(|m| (*m).to_string()).collect(),
        ));
        self
    }

    /// `x-effect` of a method that does not declare `Command::EFFECT` itself.
    pub fn effect(&mut self, method: &str, effect: Effect) -> &mut Self {
        self.effects.push((method.to_string(), effect));
        self
    }

    /// Adds a product concept to `api.overview` (after the platform's own).
    pub fn concept(&mut self, code: &str, label: &str, text: &str) -> &mut Self {
        self.concepts.push(Concept {
            code: code.to_string(),
            label: label.to_string(),
            text: text.to_string(),
        });
        self
    }

    /// Adds a recipe to `api.guide`, sorted by [`Guide::order`] (a later recipe with the same topic
    /// replaces the earlier one).
    pub fn guide(&mut self, guide: Guide) -> &mut Self {
        self.guides.retain(|g| g.topic != guide.topic);
        let at = self
            .guides
            .iter()
            .position(|g| (g.order, &g.topic) > (guide.order, &guide.topic))
            // saturate: a guide after all the others goes last
            .unwrap_or(self.guides.len());
        self.guides.insert(at, guide);
        self
    }

    /// Sets a module's one-line description (`api.overview.modules[].summary`); without it, the
    /// summary lists the module's main document types and reports.
    pub fn module_summary(&mut self, module: &str, summary: &str) -> &mut Self {
        self.module_summaries
            .push((module.to_string(), summary.to_string()));
        self
    }

    /// Adds a method's examples: the content of its `engine/docs/api/examples/<method>.json`
    /// (`{method, examples: [...], errorExamples: [...]}`, [`examples`]). A later file for the same
    /// method replaces the earlier one.
    pub fn examples(&mut self, method: &str, file: Value) -> &mut Self {
        self.examples.retain(|(m, _)| m != method);
        self.examples.push((method.to_string(), file));
        self
    }

    /// Adds a regulated report of the build (`regform:<code>`); a later one with the same code
    /// replaces it.
    pub fn regform(&mut self, form: RegformSchema) -> &mut Self {
        self.regforms.retain(|f| f.code != form.code);
        self.regforms.push(form);
        self
    }

    /// Adds a named schema `schema:<name>` (`components.schemas.<name>`) described by a layer above
    /// the platform: the accounting policy, the setup wizard draft. A schema made by
    /// `usecase::result_schema_of` brings its definitions along. A later one with the same name
    /// replaces the earlier one.
    pub fn schema(&mut self, name: &str, build: SchemaFn) -> &mut Self {
        self.schemas.retain(|(n, _)| n != name);
        self.schemas.push((name.to_string(), build));
        self
    }

    /// Registers `x-valuesFrom` for a param of a higher-layer method (`print.*`, `regforms.*`, the
    /// server level). `method` is a name or a prefix ending with a dot (`regforms.`), `source` the
    /// method that lists the values, `what` what a value is («код форми (form)»). The engine's own
    /// params are in its own table; a later registration of the same pair is ignored.
    pub fn values_from(
        &mut self,
        method: &str,
        param: &str,
        source: &str,
        what: &str,
    ) -> &mut Self {
        self.values_from.push((
            method.to_string(),
            param.to_string(),
            source.to_string(),
            what.to_string(),
        ));
        self
    }

    /// Adds a transport of `api.prompt {transport}` provided by a channel of the composition
    /// (`server::Composition::with_channel`): its `transport` value and texts. A later one with the
    /// same code replaces the earlier; a build without the channel neither accepts nor names the
    /// code.
    pub fn prompt_way(&mut self, way: prompt::Way) -> &mut Self {
        self.ways.retain(|w| w.code != way.code);
        self.ways.push(way);
        self
    }

    /// The ways of `api.prompt {transport}` besides `HTTP`, in the order registered.
    pub fn ways(&self) -> &[prompt::Way] {
        &self.ways
    }

    /// Adds a paragraph to the guide for agents (`ledgerd api-docs`) from a channel of the
    /// composition: how an agent connects through it (Markdown, Ukrainian).
    pub fn agent_note(&mut self, text: &'static str) -> &mut Self {
        if !self.agent_notes.contains(&text) {
            self.agent_notes.push(text);
        }
        self
    }

    /// The paragraphs of the guide for agents that the channels added, in registration order.
    pub fn agent_notes(&self) -> &[&'static str] {
        &self.agent_notes
    }

    /// The registered regulated reports.
    pub fn regforms(&self) -> &[RegformSchema] {
        &self.regforms
    }

    /// The recipes, in the order of [`Guide::order`].
    pub fn guides(&self) -> &[Guide] {
        &self.guides
    }
}

/// The OpenRPC document of an application and what its generation found.
#[derive(Debug, Clone, PartialEq)]
pub struct ApiDocument {
    /// The OpenRPC document, `x-apiHash` included.
    pub openrpc: Value,
    /// `sha256:<16 hex>` of the canonical JSON of the document without `x-apiHash`.
    pub hash: String,
    /// Findings that the tests turn into failures (empty in a complete build).
    pub findings: Findings,
    /// The published form ([`ApiDocument::published`]), made on first use.
    pub published: OnceLock<Value>,
    /// The screens `api.search` finds besides the API description (sections, processors, settings,
    /// help pages) and the target of every hit; not part of the document.
    pub screens: crate::platform::api::target::screens::ScreenIndex,
    /// What the published form says it omits from the modules' components
    /// ([`contrib::DiscoveryExtension::unpublished_note`]).
    pub unpublished_notes: Vec<&'static str>,
}

impl ApiDocument {
    /// The document as `rpc.discover` returns it and `docs/api/openrpc.json` holds it: the same
    /// content without the recipes and calculation rules ([`published_content`]; the root says so
    /// in [`UNPUBLISHED_NOTE_KEY`]), with each repeated schema stored once ([`compact`]).
    /// [`compact::expand`] restores the [`published_content`] of [`ApiDocument::openrpc`].
    pub fn published(&self) -> &Value {
        self.published.get_or_init(|| {
            let mut doc = compact::compact(&published_content(&self.openrpc));
            if let Some(root) = doc.as_object_mut() {
                root.insert(
                    UNPUBLISHED_NOTE_KEY.into(),
                    Value::from(unpublished_note(&self.openrpc, &self.unpublished_notes)),
                );
            }
            doc
        })
    }
}

/// The root extensions that the full document keeps and the published form omits: the recipes
/// (`x-guides`, ≈ 97 КБ), which `api.guide` serves and the guide for agents lists. The
/// `rpc.discover` budget goes to what every method says (`x-access` of 287 methods).
pub const UNPUBLISHED: &[&str] = &[Ext::Guides.key()];

/// The prefixes of the `components.schemas` entries that the full document keeps and the published
/// form omits: module documentation that is not an API schema, namely the calculation rules of
/// another edition's explanations, `calcRule:<code>` (38 rules, ≈ 166 КБ, the largest part of
/// `rpc.discover` that no param, result or body refers to). No `$ref` points to such a component:
/// methods and bodies name it by code, and `api.schema {ref}` serves one. The open build has none.
pub const UNPUBLISHED_SCHEMAS: &[&str] = &["calcRule:"];

/// The root extension of the published form that says what is omitted and where to read it.
pub const UNPUBLISHED_NOTE_KEY: &str = Ext::Unpublished.key();

const UNPUBLISHED_NOTE: &str = "Повний документ, без рецептів (x-guides — їх віддає api.guide)";

/// [`UNPUBLISHED_NOTE`] plus, if the full document has components that the published form omits,
/// what the modules say about them (`notes`).
fn unpublished_note(full: &Value, notes: &[&str]) -> String {
    let left_out = full
        .pointer("/components/schemas")
        .and_then(Value::as_object)
        .is_some_and(|m| m.keys().any(|k| is_unpublished_schema(k)));
    match (left_out, notes.is_empty()) {
        (true, false) => format!("{UNPUBLISHED_NOTE} і {}.", notes.join(", ")),
        _ => format!("{UNPUBLISHED_NOTE}."),
    }
}

/// The full document without [`UNPUBLISHED`] and the components of [`UNPUBLISHED_SCHEMAS`]:
/// what the published form compacts.
pub fn published_content(full: &Value) -> Value {
    let mut doc = full.clone();
    if let Some(root) = doc.as_object_mut() {
        for key in UNPUBLISHED {
            root.remove(*key);
        }
    }
    if let Some(schemas) = doc
        .pointer_mut("/components/schemas")
        .and_then(Value::as_object_mut)
    {
        schemas.retain(|name, _| !is_unpublished_schema(name));
    }
    doc
}

/// Whether the component `name` of `components.schemas` is the full document's only
/// ([`UNPUBLISHED_SCHEMAS`]).
pub fn is_unpublished_schema(name: &str) -> bool {
    UNPUBLISHED_SCHEMAS.iter().any(|p| name.starts_with(p))
}

/// What the generator could not describe.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Findings {
    /// `(method, rule)`: a LIVR rule without a mapping (`livr::RULES`).
    pub unknown_rules: Vec<(String, String)>,
    /// `method: path — …`: a field with the rule `object` but no declared type, or a type declared
    /// for a field that does not exist.
    pub undeclared_objects: Vec<String>,
    /// Two result schemas define the same component name differently.
    pub component_conflicts: Vec<String>,
    /// `(topic, problem)`: a recipe step calls a method that does not exist, or the like.
    pub guide_problems: Vec<(String, String)>,
    /// Overrides (`confirm`, `effect`, `modes`) naming a method that does not exist.
    pub unknown_overrides: Vec<String>,
    /// Examples of a method that does not exist, or a file that is not an examples file:
    /// `method: problem`.
    pub example_problems: Vec<String>,
    /// `x-workflow` naming a method that does not exist: `method: problem`.
    pub workflow_problems: Vec<String>,
    /// `x-calcRules` of a method (`Command::RULES`) naming a code that is not a calculation
    /// rule: `method: code`.
    pub calc_rule_problems: Vec<String>,
}

/// The application's document (computed once per `App` if the [`ApiCatalog`] slot exists, which the
/// engine's `api.*` group creates, and on each call otherwise).
pub fn document(app: &App) -> Arc<ApiDocument> {
    match app.slot::<ApiCatalog>() {
        Some(catalog) => catalog
            .cache
            .get_or_init(|| Arc::new(generate::build(app, catalog)))
            .clone(),
        None => Arc::new(generate::build(app, &ApiCatalog::default())),
    }
}

/// The LIVR schema of a Method Object's params: `{field: rules}` from `params[].x-livr`, the rules
/// the method validates its params with. `rpc.discover` gives the Content Descriptors, and the
/// client and tests rebuild the schema from them. `null` for a method without a fixed schema
/// (`x-paramsFree`).
pub fn livr_schema(method: &Value) -> Value {
    if method[Ext::ParamsFree.key()] == true {
        return Value::Null;
    }
    let fields = method["params"]
        .as_array()
        .map(|params| {
            params
                .iter()
                .filter_map(|p| Some((p["name"].as_str()?.to_string(), p[Ext::Livr.key()].clone())))
                .collect()
        })
        // saturate: the platform generates the API document, so a key it lacks has no entries
        .unwrap_or_default();
    Value::Object(fields)
}

/// The Method Object of `name` in an OpenRPC document (`rpc.discover`).
pub fn method_object<'a>(openrpc: &'a Value, name: &str) -> Option<&'a Value> {
    openrpc["methods"]
        .as_array()?
        .iter()
        .find(|m| m["name"] == name)
}

/// The `result_schema` of a method whose result is a shared component (`Document`, `CatalogItem`:
/// the envelopes of [`components`]).
pub fn result_component(name: &str) -> Option<Value> {
    Some(livr::component(name))
}

/// The [`ApiCatalog`] of a built application (`None` when nothing registered it).
pub fn catalog(app: &App) -> Option<&ApiCatalog> {
    app.slot::<ApiCatalog>()
}

/// The `api.prompt {transport}` options of a built application besides `HTTP`
/// ([`ApiCatalog::prompt_way`]); empty if none was registered.
pub fn prompt_ways(app: &App) -> &[prompt::Way] {
    // saturate: an application without a catalogue has no channel that brought a way
    catalog(app).map_or(&[], ApiCatalog::ways)
}

/// How the strict param check (`access::check_params`) reads a param that the generator publishes
/// with its own schema (`generate::special_param`): one decision for both the document and the
/// check.
#[derive(Debug, Clone, Copy)]
pub(crate) enum OwnBody {
    /// The envelope of a document (`DocumentInput`) or a card (`CatalogItemInput`): its keys are
    /// checked against [`components::Envelope`], and the body inside it (`header`, `tables`,
    /// `data`) by the body's strict input.
    Envelope(&'static components::Envelope),
    /// Checked by its own type (the targets of the interface, `Target`).
    Checked,
}

/// The [`OwnBody`] of param `name` of `method` (its LIVR `rules`, among the input `fields`); `None`
/// for an ordinary param, which is walked by its LIVR schema.
pub(crate) fn own_body(
    method: &str,
    name: &str,
    rules: &Value,
    fields: &serde_json::Map<String, Value>,
) -> Option<OwnBody> {
    let published = generate::special_param(method, name, rules, fields)?;
    let refers = |component: &str| {
        let r = livr::component(component);
        published == r
            || published["anyOf"]
                .as_array()
                .is_some_and(|branches| branches.contains(&r))
    };
    Some(if refers("DocumentInput") {
        OwnBody::Envelope(components::document_envelope())
    } else if refers("CatalogItemInput") {
        OwnBody::Envelope(components::catalog_envelope())
    } else {
        OwnBody::Checked
    })
}
