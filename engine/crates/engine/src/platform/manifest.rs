//! The manifest of a module: what it needs from other modules, named by capability (ports) and not
//! by module, and what it owns (RPC prefixes, sections of the accounting policy).
//! [`crate::Module::manifest`] is the only source of a module's code and label: the identity
//! [`ModuleId`] that the module's [`crate::ModuleBuilder`] writes with comes from it.
//!
//! ```
//! use engine::Manifest;
//! // the code is the namespace of the module (`cash.*` methods, rules, policy, tables) without
//! // a declaration: the manifest names only what is not the code
//! Manifest::new("cash", "Гроші")
//!     .version("0.1.0")
//!     .uses::<dyn engine::ports::DebtSettlement>()
//!     .uses::<dyn engine::ports::BudgetPayee>();
//! // an area of a module with a prefix of its own
//! Manifest::new("payroll", "Зарплата і кадри").area("hr", "Кадри");
//! // a prefix that is neither the code nor an area (`profitTax.*` of `closing`)
//! Manifest::new("closing", "Закриття періоду").owns_rpc_prefix("profitTax");
//! ```
//!
//! What a module consumes from the others is the list of extension points it reads: `requires` (a
//! service, `One`: `build` fails without its contribution), `uses` (an `Optional`), `gathers` (a
//! `Many`). The compiler checks the arity. `cargo xtask check-deps ports` keeps the manifest a
//! complete list of what the module reads.
//!
//! `App::build` fails in these cases:
//! * a required extension point has no contribution;
//! * a module registers an RPC method outside its namespace: its code, its areas and its
//!   `owns_rpc_prefix` (the check D03 of `platform::declare`);
//! * a migration of a module creates a table that the module does not declare with itself as the
//!   owner (`table!{tier, owner, entity}`);
//! * a policy option is outside the module's policy sections: its code, its areas and its
//!   `owns_policy_section` (D03).
//!
//! `owns_rpc_prefix` and `owns_policy_section` name only a prefix that is neither the code nor an
//! area: the code and the areas always belong to the module.

use crate::app::App;
use crate::platform::meta::sections::{ProfileFacts, ProfileFlag, Visibility};
use std::any::{TypeId, type_name};
use std::marker::PhantomData;

use crate::platform::app::{Arity, ArityKind, Many, One, Optional, Point};

/// A module's identity: its code as given by its manifest ([`Manifest::new`]); the core is
/// `"engine"`. The module's builder ([`crate::ModuleBuilder::id`]) registers with it, so a module
/// does not name its own code in what it registers. Only the builder creates one: the field is
/// private and `Manifest::id` is crate-visible.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[repr(transparent)]
pub struct ModuleId(&'static str);

impl ModuleId {
    /// The core (owner of the extension points of the platform and of the accounting core).
    pub(crate) const ENGINE: ModuleId = ModuleId("engine");
    /// No module: a registration of the composition root or of a test outside a module.
    pub(crate) const NONE: ModuleId = ModuleId("");

    /// A module for the core's unit tests.
    #[cfg(test)]
    pub(crate) const fn of(code: &'static str) -> Self {
        ModuleId(code)
    }

    /// The module code.
    pub const fn as_str(self) -> &'static str {
        self.0
    }
}

impl std::fmt::Display for ModuleId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}

/// The state of a [`Manifest`] that declares when its module applies to an organization
/// ([`Manifest::applies`] or [`Manifest::applies_to_all`]): the only state
/// [`crate::Module::manifest`] returns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Declared;

/// The state of a [`Manifest`] that has not yet declared when its module applies: until it does, it
/// is not a module's manifest (builder-typestate).
///
/// ```compile_fail
/// struct M;
/// impl engine::Module for M {
///     fn manifest(&self) -> engine::Manifest {
///         engine::Manifest::new("m", "М") // no `.applies(..)` / `.applies_to_all(..)`
///     }
///     fn register(&self, _: &mut engine::ModuleBuilder<'_>) {}
/// }
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Undeclared;

/// What a module declares about itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Manifest<S = Declared> {
    /// The code of the module (`"trade"`): its identity ([`Manifest::id`]), `module` of its
    /// metadata and the first of its namespaces.
    pub code: &'static str,
    /// The Ukrainian name of the module (`system.info.get`).
    pub label: &'static str,
    pub version: Option<String>,
    /// The services the module cannot work without ([`Manifest::requires`]): `build` fails when
    /// no module contributes one.
    pub requires: Vec<PointRef>,
    /// The optional points the module reads when a module contributes ([`Manifest::uses`]).
    pub uses: Vec<PointRef>,
    /// The extension points with many contributions that the module reads ([`Manifest::gathers`]).
    pub gathers: Vec<PointRef>,
    /// Prefixes of its RPC methods besides its code, which is always one (`profitTax` of
    /// `closing`; the code of an area is added by [`Manifest::area`]).
    pub rpc_prefixes: Vec<String>,
    /// Sections of the accounting policy it owns (`policy.<section>.*`).
    pub policy_sections: Vec<String>,
    /// Code prefixes of its bookkeeping rules other than its own code and areas: the codes of its
    /// calculators (`<calculator>.incremental_equals_full`, filled in by `AppBuilder::build`). A
    /// module declares no other prefix.
    pub rule_prefixes: Vec<String>,
    /// Module areas with their own RPC prefix, `(code, label)`: «Кадри» (`hr`) of module `payroll`
    /// ([`Manifest::area`]).
    pub areas: Vec<(String, String)>,
    /// Labels of RPC namespaces of the module that are not areas, `(prefix, label)`
    /// ([`Manifest::rpc_label`]).
    pub rpc_labels: Vec<(String, String)>,
    /// When the module applies to an organization, `(condition, reason)` ([`Manifest::applies`]);
    /// empty with [`Manifest::applies_to_all`].
    pub applies: Vec<(Visibility, String)>,
    /// Why the module applies to every organization ([`Manifest::applies_to_all`]).
    pub applies_to_all: Option<String>,
    /// Further conditions of its closing steps only, `(condition, reason)`
    /// ([`Manifest::steps_apply`]).
    pub steps_apply: Vec<(Visibility, String)>,
    /// Registers of other modules whose movements count as data of the module's area, besides its
    /// own documents and registers ([`Manifest::data_in`]).
    pub data_in: Vec<&'static str>,
    /// The module's `api.guide` recipes, as YAML texts ([`Manifest::guide`]).
    pub guides: Vec<String>,
    /// Examples of the module's methods, `(method, JSON text)` ([`Manifest::api_examples`]).
    pub api_examples: Vec<(&'static str, &'static str)>,
    /// Why the module has no `api.guide` recipe ([`Manifest::without_guide`]).
    pub without_guide: Option<&'static str>,
    /// The «Звіти» group that lists its reports ([`Manifest::report_group`]); `None` means the
    /// module label.
    pub report_group: Option<String>,
    /// One line about the module in `api.overview` ([`Manifest::summary`]). Every application
    /// module that an agent sees has one (D13 of `platform::declare`); `None` for a core or test
    /// module, or one with nothing to discover, which is named by its label.
    pub summary: Option<String>,
    /// `x-valuesFrom` for params whose values the module lists ([`Manifest::values_from`]):
    /// `(method or prefix with a dot, param, source method, what)`.
    pub values_from: Vec<(String, String, String, String)>,
    /// The module's document types without their own print form, each with the finding that records
    /// the gap ([`Manifest::unprinted`]).
    pub unprinted: Vec<(&'static str, &'static str)>,
    /// What kind of personal data of natural persons its documents, reports, catalogs and print
    /// forms carry ([`Manifest::personal_data`]): every export of one of them to a file is an
    /// operation in the journal of changes ([`crate::audit::export`]).
    pub personal_data: Option<&'static str>,
    /// The module's object kinds in the journal of changes and the feed of changes
    /// ([`Manifest::audit_entities`]); together with the core's they form the application registry
    /// ([`App::audit_entities`]).
    pub audit_entities: Vec<crate::audit::EntityKind>,
    /// Test registrations ([`Manifest::of_tests`]): object codes need no namespace (D03) and module
    /// obligations do not apply (D13 of `platform::declare`).
    pub(crate) of_tests: bool,
    /// The module's tier: regulated, or over-ledger (it never writes the books). Only the
    /// `module-sdk` bridge (`module-host`) declares the latter ([`Manifest::extension`]). The
    /// database keeps the tier of every module it has seen, so it opens without an over-ledger
    /// module.
    pub tier: ModuleTier,
    state: PhantomData<S>,
}

/// The tier of a module.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ModuleTier {
    /// A module of the regulated accounting: it may post, close and set the policy.
    #[default]
    Ledger,
    /// An over-ledger module (`module-sdk`): only its own data, with no posting, closing step,
    /// policy, rule over the entries or movement in a core register.
    Extension,
}

/// The kinds of objects whose codes are in their module's namespace (D03 for object codes):
/// `<space>.<name>`, where the space is the module or its area.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ObjectKind {
    Document,
    Catalog,
    Register,
    InfoRegister,
    Report,
    PrintForm,
    /// A norm of the legislation a module declares (`ModuleBuilder::norms`) or a family of its
    /// codes (the prefix of `NormFamilies`).
    Norm,
    /// A program setting that a module declares (`ModuleBuilder::settings`).
    Setting,
}

impl ObjectKind {
    /// The Ukrainian name of the kind in a finding: «тип документа», «довідник» …
    pub fn label(self) -> &'static str {
        match self {
            ObjectKind::Document => "тип документа",
            ObjectKind::Catalog => "довідник",
            ObjectKind::Register => "регістр",
            ObjectKind::InfoRegister => "регістр відомостей",
            ObjectKind::Report => "звіт",
            ObjectKind::PrintForm => "друкована форма",
            ObjectKind::Norm => "норма законодавства",
            ObjectKind::Setting => "налаштування програми",
        }
    }
}

impl Manifest<Undeclared> {
    /// The manifest of module `code`, named `label`, and the only source of both. It becomes a
    /// module's manifest once it declares when the module applies ([`Manifest::applies`],
    /// [`Manifest::applies_to_all`]).
    // surface: The manifest of the module `code` named `label`
    pub fn new(code: &'static str, label: &'static str) -> Self {
        Manifest {
            code,
            label,
            version: None,
            requires: Vec::new(),
            uses: Vec::new(),
            gathers: Vec::new(),
            rpc_prefixes: Vec::new(),
            policy_sections: Vec::new(),
            rule_prefixes: Vec::new(),
            areas: Vec::new(),
            rpc_labels: Vec::new(),
            applies: Vec::new(),
            applies_to_all: None,
            steps_apply: Vec::new(),
            data_in: Vec::new(),
            guides: Vec::new(),
            api_examples: Vec::new(),
            without_guide: None,
            report_group: None,
            summary: None,
            values_from: Vec::new(),
            unprinted: Vec::new(),
            personal_data: None,
            audit_entities: Vec::new(),
            of_tests: false,
            tier: ModuleTier::Ledger,
            state: PhantomData,
        }
    }

    /// The module applies to every organization, for `reason`: a real reason, not «до рішення», for
    /// example «гроші має кожна організація», or «тестова реєстрація» for test registrations. Its
    /// objects may still narrow it with their own conditions.
    // surface: a module declares when it applies to an organization (.applies(when, reason) or
    // .applies_to_all(reason)), or its manifest does not compile (Manifest<Undeclared|Declared>);
    // replaces the visibility default «always»
    pub fn applies_to_all(self, reason: &'static str) -> Manifest<Declared> {
        let mut m = self.declared();
        m.applies_to_all = Some(reason.to_string());
        m
    }
}

impl<S> Manifest<S> {
    fn declared(self) -> Manifest<Declared> {
        Manifest {
            code: self.code,
            label: self.label,
            version: self.version,
            requires: self.requires,
            uses: self.uses,
            gathers: self.gathers,
            rpc_prefixes: self.rpc_prefixes,
            policy_sections: self.policy_sections,
            rule_prefixes: self.rule_prefixes,
            areas: self.areas,
            rpc_labels: self.rpc_labels,
            applies: self.applies,
            applies_to_all: self.applies_to_all,
            steps_apply: self.steps_apply,
            data_in: self.data_in,
            guides: self.guides,
            api_examples: self.api_examples,
            without_guide: self.without_guide,
            report_group: self.report_group,
            summary: self.summary,
            values_from: self.values_from,
            unprinted: self.unprinted,
            personal_data: self.personal_data,
            audit_entities: self.audit_entities,
            of_tests: self.of_tests,
            tier: self.tier,
            state: PhantomData,
        }
    }

    /// The module's identity. Only the builder takes it (`add_module` → [`ModuleBuilder`]): a
    /// module gets its own from [`ModuleBuilder::id`] and cannot forge another module's identity
    /// from a manifest it makes itself (`engine-seal`: `module_builder_forged.rs`).
    ///
    /// [`ModuleBuilder`]: crate::ModuleBuilder
    /// [`ModuleBuilder::id`]: crate::ModuleBuilder::id
    pub(crate) fn id(&self) -> ModuleId {
        ModuleId(self.code)
    }

    /// Sets the «Звіти» group that lists the module's reports when it differs from the module
    /// label: the reports of «Закриття періоду» and «Фінансова звітність» share «Закриття і
    /// фінзвітність» (`system.info.get` → `modules[].reportGroup`).
    // surface: The group of «Звіти» the reports of the module are listed in, when it is not the
    // module label
    pub fn report_group(mut self, label: &'static str) -> Self {
        self.report_group = Some(label.to_string());
        self
    }

    /// Declares the module over-ledger ([`ModuleTier::Extension`]). The `module-sdk` bridge
    /// (`module-host`) calls it for every module it registers. A regulated module does not call it:
    /// the build rejects a module of this tier that declares anything in the ledger.
    // surface: the over-ledger tier, set by the module-sdk bridge; the database keeps it so that a
    // database opens without such a module
    pub fn extension(mut self) -> Self {
        self.tier = ModuleTier::Extension;
        self
    }

    /// One line about the module for `api.overview` (`modules[].summary`): what it does, without
    /// its name. The label is shown next to it, in the overview and in the client's «Опис API»
    /// contents, where the line explains the name («Закупівля, продаж, повернення, розрахунки» for
    /// «Продаж і закупівля»). A line that equals the label or starts with it is a D13 error. The
    /// composition root puts it into the OpenRPC document (the module describes itself).
    // surface: One line about the module for `api.overview` (`modules[].summary`)
    pub fn summary(mut self, summary: &'static str) -> Self {
        self.summary = Some(summary.to_string());
        self
    }

    /// Declares that method `source` lists the values of param `param` of `method` (a name, or a
    /// prefix ending with a dot) (`x-valuesFrom`); `what` says what a value is («код форми
    /// (editions[].form)»). A module names the source of the values it lists: for its own methods,
    /// or for a core param whose values come from it (the templates of `system.reset`).
    // surface: The values of the param `param` of `method` (a name, or a prefix ending with a dot)
    // are listed by the method `source` (`x-valuesFrom`)
    pub fn values_from(
        mut self,
        method: &'static str,
        param: &'static str,
        source: &'static str,
        what: &'static str,
    ) -> Self {
        self.values_from.push((
            method.to_string(),
            param.to_string(),
            source.to_string(),
            what.to_string(),
        ));
        self
    }

    /// Declares the module's object kinds whose changes the journal of changes records and the feed
    /// of changes announces (`WriteCtx::notify`, `AuditEntry::entity`): the list `E`
    /// ([`crate::audit::AuditEntities`]). A kind from a list that no manifest names is rejected by
    /// the call that writes it; a code that belongs to the core or to another module is a `build`
    /// error (D02).
    // surface: The module's object kinds in the journal of changes and the feed of changes: the
    // registry that the writer, the journal filters and `audit.kind.list` read
    pub fn audit_entities<E: crate::audit::AuditEntities>(mut self) -> Self {
        self.audit_entities
            .extend(crate::audit::EntityKind::all_of::<E>());
        self
    }

    /// Marks a document type of the module that has no separate print form (ст. 9 Закону 996-XIV;
    /// the check D13 of `platform::declare`): an explicit exception naming the finding that records
    /// the gap (`finding`: the report and its section). It is a product gap, not a choice: the
    /// exception is removed once the type prints, and an exception for a type that prints, or that
    /// the module does not register, fails `build`.
    // surface: A document type of the module without its own print form
    pub fn unprinted(mut self, document: &'static str, finding: &'static str) -> Self {
        self.unprinted.push((document, finding));
        self
    }

    /// Declares that the module's objects (document types, reports, catalogs and print forms) carry
    /// personal data of natural persons (`what`: «зарплата і кадрові дані працівників»). Every
    /// export of one of them to a file (PDF, XLSX) is recorded in the database's journal of
    /// changes: who, when, which form or report, the period and the format, never the data itself
    /// (Типовий порядок обробки персональних даних, наказ Уповноваженого ВР з прав людини
    /// № 1/02-14, п. 3.11: «будь-яку передачу (копіювання)» фіксує автоматизована система, і
    /// інформація зберігається рік після закінчення року операції).
    // surface: a module declares that its objects carry personal data, so their exports to files
    // are journaled
    pub fn personal_data(mut self, what: &'static str) -> Self {
        self.personal_data = Some(what);
        self
    }

    /// Marks the module as test registrations rather than an application module: its object codes
    /// need no prefix (D03 for object codes) and it has no module obligations (D13: a print form,
    /// the marker, a menu place for each type), because a test type stands in for some module's
    /// type to exercise the core. The `test` module of `TestAppBuilder::configure` is already
    /// marked; a module that a test (or a fixture of the accounting scenarios) declares for itself
    /// calls this. No application module calls it: the test `server/tests/it/declarations.rs`
    /// rejects it in the full application.
    // surface: The module is the registrations of a test, not a module of the application
    pub fn of_tests(mut self) -> Self {
        self.of_tests = true;
        self
    }

    /// Whether the module is the registrations of a test ([`Manifest::of_tests`]).
    // surface: Whether the module is the registrations of a test ([`Manifest::of_tests`])
    pub fn is_of_tests(&self) -> bool {
        self.of_tests
    }

    // surface: the version of a module in its manifest (the build and the catalog of modules show it)
    pub fn version(mut self, version: &'static str) -> Self {
        self.version = Some(version.to_string());
        self
    }

    /// The module reads the service `P` (a point [`One`]): `build` fails without its
    /// contribution, and `App::service::<P>()` is never an error in the module.
    // surface: The module reads the service `P` (a point [`One`])
    pub fn requires<P: ?Sized + Point<Arity = One>>(mut self) -> Self {
        self.requires.push(PointRef::of::<P>());
        self
    }

    /// The module reads the optional point `P` ([`Optional`]) when a module contributes: without
    /// it the concept is absent.
    // surface: The module reads the optional point `P` ([`Optional`]) when a module contributes
    pub fn uses<P: ?Sized + Point<Arity = Optional>>(mut self) -> Self {
        self.uses.push(PointRef::of::<P>());
        self
    }

    /// The module reads the contributions to the point `P` ([`Many`]).
    // surface: The module reads the contributions to the point `P` ([`Many`])
    pub fn gathers<P: ?Sized + Point<Arity = Many>>(mut self) -> Self {
        self.gathers.push(PointRef::of::<P>());
        self
    }

    /// The module also registers RPC methods under `prefix.` (`profitTax` → `profitTax.*` of
    /// `closing`). Its code is its prefix without it.
    // surface: The module also registers RPC methods under `prefix.` (`profitTax` → `profitTax.*`
    // of `closing`)
    pub fn owns_rpc_prefix(mut self, prefix: &'static str) -> Self {
        self.rpc_prefixes.push(prefix.to_string());
        self
    }

    /// Adds a module area with its own RPC prefix: a cohesive part with its own menu section (`hr`
    /// «Кадри» of `payroll`). The module owns the prefix `code.` ([`Manifest::owns_rpc_prefix`]);
    /// API discovery shows the area (`api.module {code}`: kind `AREA`, its methods and the objects
    /// placed in its section; the OpenRPC tag `ns.<code>` with its label).
    // surface: A module area with its own RPC prefix
    pub fn area(mut self, code: &'static str, label: &'static str) -> Self {
        if !self.rpc_prefixes.iter().any(|p| p == code) {
            self.rpc_prefixes.push(code.to_string());
        }
        if !self.areas.iter().any(|(c, _)| c == code) {
            self.areas.push((code.to_string(), label.to_string()));
        }
        self
    }

    /// Sets the label of the module's RPC namespace `prefix.*` in API discovery (`x-namespaces` of
    /// `rpc.discover`) when it says more than the module label (`payroll.*`: «Зарплата: розрахунок,
    /// виплата, звіти» of «Зарплата і кадри»). It is not an area: it adds no menu section and no
    /// `areaOf`. The module owns the prefix ([`Manifest::owns_rpc_prefix`]).
    // surface: The label of the module's RPC namespace `prefix.*` in API discovery (`x-namespaces`
    // of `rpc.discover`) when it says more than the module label
    pub fn rpc_label(mut self, prefix: &'static str, label: &'static str) -> Self {
        if !self.rpc_prefixes.iter().any(|p| p == prefix) {
            self.rpc_prefixes.push(prefix.to_string());
        }
        if !self.rpc_labels.iter().any(|(p, _)| p == prefix) {
            self.rpc_labels
                .push((prefix.to_string(), label.to_string()));
        }
        self
    }

    /// The label that [`Manifest::rpc_label`] gave to one of the module's RPC namespaces.
    // surface: The label that [`Manifest::rpc_label`] gave to one of the module's RPC namespaces
    pub fn rpc_label_of(&self, prefix: &str) -> Option<&str> {
        self.rpc_labels
            .iter()
            .find(|(p, _)| p == prefix)
            .map(|(_, l)| l.as_str())
    }

    /// Adds an `api.guide` recipe: the YAML text of an `openrpc::guides::Guide` whose `module` is
    /// this module, usually `include_str!("../guides/<topic>.yaml")`. The composition root parses
    /// every module's recipes into the OpenRPC document (`x-guides`, `api.guide`); a test runs each
    /// of them on a demo database.
    // surface: A recipe of `api.guide`
    pub fn guide(mut self, yaml: &'static str) -> Self {
        self.guides.push(yaml.to_string());
        self
    }

    /// Adds the examples of the module's method `method`: the JSON text of an examples file in the
    /// form the scenario runner writes to `docs/api/examples/` for the methods of the open build,
    /// usually `include_str!("../api-examples/<method>.json")`. The composition root registers them
    /// like the embedded files of the open build (`examples` / `x-errorExamples` of the Method
    /// Object), so a module of another edition brings the examples of its methods with it.
    // surface: the method examples of a module of another edition, which the server of the open
    // build does not embed
    pub fn api_examples(mut self, method: &'static str, json: &'static str) -> Self {
        self.api_examples.push((method, json));
        self
    }

    /// Declares that the module has no `api.guide` recipe; `reason` says why and where an agent
    /// finds its way instead («шлях — api.module inventory: звіти stock_balance, …»; the check D13
    /// of `platform::declare`). It is a gap that an agent works around with `api.module`, not a
    /// choice: every application module that an agent sees has a recipe or this exception, and an
    /// exception for a module that has a recipe fails `build`.
    // surface: The module has no `api.guide` recipe; `reason` says why and where an agent finds its
    // way instead
    pub fn without_guide(mut self, reason: &'static str) -> Self {
        self.without_guide = Some(reason);
        self
    }

    /// The label of an area of the module.
    // surface: The label of an area of the module
    pub fn area_label(&self, code: &str) -> Option<&str> {
        self.areas
            .iter()
            .find(|(c, _)| c == code)
            .map(|(_, l)| l.as_str())
    }

    /// The module owns the section `policy.<section>` of the accounting policy.
    // surface: The module owns the section `policy.<section>` of the accounting policy
    pub fn owns_policy_section(mut self, section: &'static str) -> Self {
        self.policy_sections.push(section.to_string());
        self
    }

    /// The module applies to an organization whose profile meets `when`. This is the single
    /// declaration that every surface reads through [`crate::App::applicability`]: the menu,
    /// «Довідники», «Створити», «На підставі», the fields, the accounting policy and the closing
    /// steps (a step of a module that does not apply is not run). With several conditions, all must
    /// hold; the module's objects can only narrow it. `reason` names the condition for the
    /// accountant («виробництво»).
    // surface: The module applies to an organization whose profile meets `when`
    pub fn applies(self, when: Visibility, reason: &'static str) -> Manifest<Declared> {
        let mut m = self.declared();
        m.applies.push((when, reason.to_string()));
        m
    }

    /// A further condition for the closing steps of the module only (the closing of a legal
    /// entity, the VAT control of a payer): the module itself applies, its steps do not
    /// ([`Manifest::applies`]).
    // surface: A further condition for the closing steps of the module only (the closing of a legal
    // entity, the VAT control of a payer)
    pub fn steps_apply(mut self, when: Visibility, reason: &'static str) -> Self {
        self.steps_apply.push((when, reason.to_string()));
        self
    }

    /// Declares registers of other modules whose movements count as data of the module's area
    /// (inventory stock, which trade purchases and sales move). An organization whose card does not
    /// say it keeps the area but that has movements in them still runs the module's steps. The
    /// module's own documents and registers count without a declaration.
    // surface: a module declares the registers of other modules that are the data of its area
    // (inventory stock moved by trade); an organization with movements in them runs its closing
    // steps even if the card flag is off
    pub fn data_in(mut self, registers: &[&'static str]) -> Self {
        self.data_in.extend_from_slice(registers);
        self
    }
}

impl Manifest {
    /// The first [`Manifest::applies`] condition that fails for `p`, with its reason (`None` means
    /// the module applies).
    pub(crate) fn failing(&self, p: &dyn ProfileFacts) -> Option<(&Visibility, &str)> {
        first_failing(&self.applies, p)
    }

    /// The first condition of the closing steps of the module that fails for `p`: the module's,
    /// then its [`Manifest::steps_apply`].
    pub(crate) fn steps_failing(&self, p: &dyn ProfileFacts) -> Option<(&Visibility, &str)> {
        self.failing(p)
            .or_else(|| first_failing(&self.steps_apply, p))
    }

    /// Why the module does not apply to the organization of `p` (`None` if it applies).
    // surface: Why the module does not apply to the organization of `p` (`None` if it applies)
    pub fn not_applicable(&self, p: &dyn ProfileFacts) -> Option<&str> {
        self.failing(p).map(|(_, r)| r)
    }

    /// Why its closing steps do not apply to the organization of `p`.
    // surface: Why its closing steps do not apply to the organization of `p`
    pub fn steps_not_applicable(&self, p: &dyn ProfileFacts) -> Option<&str> {
        self.steps_failing(p).map(|(_, r)| r)
    }
}

/// The «Звіти» group of the module of `manifest` ([`Manifest::report_group`]).
pub(crate) fn report_group_of(manifest: &Manifest) -> String {
    manifest
        .report_group
        .clone()
        .unwrap_or_else(|| manifest.label.to_string())
}

/// The first condition that fails for `p`, with its reason.
fn first_failing<'a>(
    conditions: &'a [(Visibility, String)],
    p: &dyn ProfileFacts,
) -> Option<(&'a Visibility, &'a str)> {
    conditions
        .iter()
        .find(|(when, _)| !when.holds(p))
        .map(|(when, reason)| (when, reason.as_str()))
}

/// A point a manifest names ([`Manifest::requires`], [`Manifest::uses`], [`Manifest::gathers`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PointRef {
    pub(crate) key: TypeId,
    /// The code of the point ([`Point::NAME`]).
    pub name: &'static str,
    /// The Rust type of the point (`dyn engine::…::Staffing`).
    pub type_name: &'static str,
    pub arity: ArityKind,
}

impl PointRef {
    /// The reference to the point `P`.
    pub fn of<P: ?Sized + Point>() -> PointRef {
        PointRef {
            key: TypeId::of::<P>(),
            name: P::NAME,
            type_name: type_name::<P>(),
            arity: <P::Arity as Arity>::KIND,
        }
    }
}

impl App {
    /// The manifests of the modules, in registration order.
    pub fn manifests(&self) -> &[Manifest] {
        &self.manifests
    }

    /// The registry of object kinds for the journal of changes and the feed of changes: the core's
    /// ([`crate::audit::AuditEntity`]), then those of the modules, in registration order
    /// ([`Manifest::audit_entities`]).
    pub fn audit_entities(&self) -> impl Iterator<Item = crate::audit::EntityKind> + '_ {
        crate::audit::EntityKind::all_of::<crate::audit::AuditEntity>().chain(
            self.manifests
                .iter()
                .flat_map(|m| m.audit_entities.iter().copied()),
        )
    }

    /// The object kind in the registry with code `code`.
    pub fn audit_entity(&self, code: &str) -> Option<crate::audit::EntityKind> {
        self.audit_entities().find(|e| e.code() == code)
    }

    /// `entity` is of the registry: a list that no manifest names is an error of the call that
    /// writes it (its module forgot [`Manifest::audit_entities`]).
    pub(crate) fn declared_entity(&self, entity: crate::audit::EntityKind) -> crate::Result<()> {
        self.declared_entity_of(entity.code()).map(|_| ())
    }

    /// The kind of objects of the registry with the code `code` of a change; a code off the
    /// registry is an error of the call that wrote it.
    pub(crate) fn declared_entity_of(&self, code: &str) -> crate::Result<crate::audit::EntityKind> {
        self.audit_entity(code).ok_or_else(|| {
            crate::Error::internal(format!(
                "вид об'єкта «{code}» журналу змін не оголошено в маніфесті жодного модуля"
            ))
        })
    }

    pub fn manifest(&self, module: &str) -> Option<&Manifest> {
        self.manifests.iter().find(|m| m.code == module)
    }

    /// The registers whose movements count as data of the area of `module`: its own and those it
    /// declares ([`Manifest::data_in`]).
    pub fn area_registers(&self, module: &str) -> Vec<&str> {
        let declared = self
            .manifest(module)
            .into_iter()
            .flat_map(|m| m.data_in.iter().copied());
        let own = self
            .register_modules
            .iter()
            .filter(|(_, m)| m.as_str() == module)
            .map(|(r, _)| r.as_str());
        declared.chain(own).collect()
    }

    /// The area `code` of a module ([`Manifest::area`]): its manifest and its label.
    pub fn area(&self, code: &str) -> Option<(&Manifest, &str)> {
        self.manifests
            .iter()
            .find_map(|m| m.area_label(code).map(|label| (m, label)))
    }
}

/// The subject of an applicability question: an object of the application, found by its code, whose
/// module the application knows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Applied<'a> {
    /// A module by its code.
    Module(&'a str),
    /// A document type.
    Document(&'a str),
    /// A catalog type.
    Catalog(&'a str),
    /// A report.
    Report(&'a str),
    /// A processor (обробка) of a section.
    Processor(&'a str),
    /// A closing step: subject to the conditions of its module, of the module's closing steps
    /// ([`Manifest::steps_apply`]) and of legal entity accounting.
    ClosingStep(&'a str),
}

/// Why an object does not apply to an organization: the reason for the accountant
/// and, when switching on flags of the card makes it apply, those flags and the hint.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct NotApplicable {
    /// The reason («платник ПДВ», «юридична особа»): what the organization is not.
    pub reason: String,
    /// The flags of the card that make the object apply when switched on; empty when no
    /// change of the card does.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub switch_on: Vec<crate::platform::meta::sections::ProfileFlag>,
    /// What to switch on, in words («увімкніть у картці організації: «Є наймані працівники»»).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
}

impl NotApplicable {
    /// The reason `reason` of the condition `when` that fails for `p`, with the flags of the card
    /// that would make it hold.
    pub fn of(reason: &str, when: &Visibility, p: &dyn ProfileFacts) -> Self {
        let switch_on = when.card_switches(p);
        let hint = match switch_on.as_slice() {
            [] => None,
            [one] => one.how_to_switch_on(),
            many => Some(format!(
                "увімкніть у картці організації: {}",
                many.iter()
                    .filter_map(|f| f.card_label())
                    .map(|l| format!("«{l}»"))
                    .collect::<Vec<_>>()
                    .join(", ")
            )),
        };
        NotApplicable {
            reason: reason.to_string(),
            switch_on,
            hint,
        }
    }
}

/// Whether an object applies to an organization on a date: the result of the single rule,
/// [`App::applicability`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Applicability {
    Applies,
    NotApplicable(NotApplicable),
}

impl Applicability {
    pub fn applies(&self) -> bool {
        matches!(self, Applicability::Applies)
    }

    /// Why it does not apply (`None` if it applies).
    pub fn not_applicable(&self) -> Option<&NotApplicable> {
        match self {
            Applicability::Applies => None,
            Applicability::NotApplicable(n) => Some(n),
        }
    }

    /// The condition `when` of an object narrows the applicability: it applies when both do.
    pub fn and(self, when: Option<&Visibility>, p: &dyn ProfileFacts) -> Self {
        match (self, when) {
            (Applicability::Applies, Some(w)) if !w.holds(p) => {
                Applicability::NotApplicable(NotApplicable::of(&w.describe(), w, p))
            }
            (a, _) => a,
        }
    }
}

impl App {
    /// The module of an object (`None` if the application has no such object).
    pub fn module_of(&self, item: Applied<'_>) -> Option<&str> {
        match item {
            Applied::Module(m) => self.manifest(m).map(|m| m.code),
            Applied::Document(c) => self.document_meta(c).map(|m| m.module.as_str()),
            Applied::Catalog(c) => self.catalog_meta(c).map(|m| m.module.as_str()),
            Applied::Report(c) => self.report_meta(c).map(|m| m.module.as_str()),
            Applied::Processor(c) => self
                .processors()
                .find(|p| p.code == c)
                .map(|p| p.module.as_str()),
            Applied::ClosingStep(c) => self.closing_step_module(c),
        }
    }

    /// The object's own condition that narrows the applicability of its module (a document type, a
    /// catalog, a report or a processor).
    fn own_condition(&self, item: Applied<'_>) -> Option<Visibility> {
        match item {
            Applied::Module(_) => None,
            Applied::ClosingStep(c) => self
                .closing_steps()
                .iter()
                .find(|s| s.code() == c)
                .and_then(|s| s.applies()),
            Applied::Document(c) => self.document_meta(c).and_then(|m| m.applies.clone()),
            Applied::Catalog(c) => self.catalog_meta(c).and_then(|m| m.applies.clone()),
            Applied::Report(c) => self.report_meta(c).and_then(|m| m.applies.clone()),
            Applied::Processor(c) => self
                .processors()
                .find(|p| p.code == c)
                .and_then(|p| p.visible.clone()),
        }
    }

    /// Whether `item` applies to the organization of profile `p` on the profile's date, narrowed by
    /// `narrow` (the condition of a placement, a field, a list value or an accounting policy
    /// option): the single rule for every surface. The module declares applicability in its
    /// manifest ([`Manifest::applies`] / [`Manifest::applies_to_all`]); the type, step, placement,
    /// field and value only narrow it. An object the application does not know does not apply.
    pub fn applicability(
        &self,
        item: Applied<'_>,
        narrow: Option<&Visibility>,
        p: &dyn ProfileFacts,
    ) -> Applicability {
        let Some(manifest) = self.module_of(item).and_then(|m| self.manifest(m)) else {
            return Applicability::NotApplicable(NotApplicable {
                reason: "об'єкта немає в програмі".to_string(),
                switch_on: Vec::new(),
                hint: None,
            });
        };
        let failing = match item {
            Applied::ClosingStep(_) => manifest.steps_failing(p),
            Applied::Module(_)
            | Applied::Document(_)
            | Applied::Catalog(_)
            | Applied::Report(_)
            | Applied::Processor(_) => manifest.failing(p),
        };
        if let Some((when, reason)) = failing {
            return Applicability::NotApplicable(NotApplicable::of(reason, when, p));
        }
        if let Applied::ClosingStep(code) = item
            && self.closing_step_legal_entity_only(code)
            && !Visibility::legal_entity().holds(p)
        {
            return Applicability::NotApplicable(NotApplicable::of(
                crate::platform::closing::LEGAL_ENTITY,
                &Visibility::legal_entity(),
                p,
            ));
        }
        Applicability::Applies
            .and(self.own_condition(item).as_ref(), p)
            .and(narrow, p)
    }

    /// The module that owns the policy section `key`, matched by its code, one of its areas or a
    /// section it names ([`Manifest::owns_policy_section`]).
    pub fn policy_section_module(&self, key: &str) -> Option<&str> {
        self.manifests
            .iter()
            .find(|m| {
                m.code == key
                    || m.areas.iter().any(|(a, _)| a == key)
                    || m.policy_sections.iter().any(|s| s == key)
            })
            .map(|m| m.code)
    }

    /// Whether the policy section `key` with its own condition `when` applies to the organization
    /// of `p`: the owning module's applicability narrowed by the condition. A section that no
    /// module owns applies by its own condition.
    pub fn policy_section_applies(
        &self,
        key: &str,
        when: Option<&Visibility>,
        p: &dyn ProfileFacts,
    ) -> bool {
        match self.policy_section_module(key) {
            Some(m) => self.applies(Applied::Module(m), when, p),
            None => when.is_none_or(|w| w.holds(p)),
        }
    }

    /// Every applicability condition the application declares, with the module of the object it
    /// belongs to (`None` for a core section): conditions of modules, sections, processors, types
    /// and their placements, fields, list values, and accounting policy options and sections.
    fn conditions(&self) -> Vec<(Option<&str>, &Visibility)> {
        fn fields<'f>(
            module: &'f str,
            fs: &'f [crate::meta::FieldMeta],
        ) -> Vec<(Option<&'f str>, &'f Visibility)> {
            fs.iter()
                .flat_map(|f| {
                    f.applies.iter().chain(
                        f.enum_values
                            .iter()
                            .flatten()
                            .filter_map(|v| v.visible.as_ref()),
                    )
                })
                .map(|v| (Some(module), v))
                .collect()
        }
        let mut out: Vec<(Option<&str>, &Visibility)> = Vec::new();
        for m in &self.manifests {
            out.extend(m.applies.iter().map(|(v, _)| (Some(m.code), v)));
        }
        out.extend(
            self.sections()
                .into_iter()
                .filter_map(|s| s.visible.as_ref())
                .map(|v| (None, v)),
        );
        out.extend(
            self.processors()
                .filter_map(|p| p.visible.as_ref().map(|v| (Some(p.module.as_str()), v))),
        );
        for m in self.document_metas() {
            let module = Some(m.module.as_str());
            out.extend(m.applies.iter().map(|v| (module, v)));
            out.extend(
                m.placements
                    .iter()
                    .filter_map(|p| p.visible.as_ref())
                    .map(|v| (module, v)),
            );
            out.extend(fields(&m.module, &m.fields));
            for t in &m.tables {
                out.extend(fields(&m.module, &t.fields));
            }
        }
        for m in self.catalog_metas() {
            let module = Some(m.module.as_str());
            out.extend(m.applies.iter().map(|v| (module, v)));
            out.extend(
                m.placements
                    .iter()
                    .filter_map(|p| p.visible.as_ref())
                    .map(|v| (module, v)),
            );
            out.extend(fields(&m.module, &m.fields));
        }
        for m in self.report_metas() {
            let module = Some(m.module.as_str());
            out.extend(m.applies.iter().map(|v| (module, v)));
            out.extend(
                m.placements
                    .iter()
                    .filter_map(|p| p.visible.as_ref())
                    .map(|v| (module, v)),
            );
        }
        out
    }

    /// Whether switching on the card flag `flag` makes anything in the application apply to the
    /// organization of `p`: some condition that names the flag holds with the flag on, together
    /// with the condition of its object's module. «Є наймані працівники» switches nothing on for a
    /// ФОП of the 1st group, so his card does not show it. A flag of a module for legal entities
    /// only would be hidden from a ФОП the same way; fixed assets and production are a ФОП's too,
    /// so his card shows their flags.
    pub fn flag_switches_something(&self, flag: ProfileFlag, p: &dyn ProfileFacts) -> bool {
        let on = |f: ProfileFlag| f == flag || p.holds(f);
        let off = |f: ProfileFlag| f != flag && p.holds(f);
        let module_holds = |m: Option<&str>| {
            m.and_then(|m| self.manifest(m))
                .is_none_or(|m| m.applies.iter().all(|(v, _)| v.holds_by(&on)))
        };
        // The flag switches the condition: it holds with the flag on but not with it off (a
        // condition that holds either way, such as «є транспорт або ОЗ юрособи» for a ФОП with
        // transport, is no reason to show «Є основні засоби і НМА»).
        self.conditions().into_iter().any(|(m, c)| {
            c.flags().contains(&flag) && c.holds_by(&on) && !c.holds_by(&off) && module_holds(m)
        })
    }

    /// The organization card checkboxes ([`ProfileFlag::card_label`]) that switch something on for
    /// the organization of `p` ([`Self::flag_switches_something`]), in [`ProfileFlag::ALL`] order.
    /// The card shows only these, and the «Нова організація» wizard asks only for these on its
    /// draft (`setup.profileDefault.get` `switchingFlags`). One rule serves both, so the client
    /// needs no separate rule about which kind of person gets a flag.
    pub fn card_flags_switching(&self, p: &dyn ProfileFacts) -> Vec<ProfileFlag> {
        ProfileFlag::ALL
            .into_iter()
            .filter(|f| f.card_label().is_some() && self.flag_switches_something(*f, p))
            .collect()
    }

    /// Whether `item` applies ([`App::applicability`]).
    pub fn applies(
        &self,
        item: Applied<'_>,
        narrow: Option<&Visibility>,
        p: &dyn ProfileFacts,
    ) -> bool {
        self.applicability(item, narrow, p).applies()
    }
}

/// A profile read by its dated facts only: every card and policy flag counts as set, because a
/// module's bookkeeping rule judges the data that exists, regardless of the card.
pub(crate) struct DatedOnly<'p>(pub(crate) &'p dyn ProfileFacts);

impl crate::platform::meta::sections::private::Sealed for DatedOnly<'_> {}

impl ProfileFacts for DatedOnly<'_> {
    fn holds(&self, flag: ProfileFlag) -> bool {
        use crate::platform::meta::sections::FlagSource;
        matches!(flag.source(), FlagSource::Card | FlagSource::Policy) || self.0.holds(flag)
    }

    fn on(&self) -> chrono::NaiveDate {
        self.0.on()
    }
}

/// Whether module `module` applies to `org` on `date` by the profile's dated facts: the kind of
/// person, the tax system, VAT payer status, Дія Сіті (the VAT module's bookkeeping rules do not
/// judge a non-payer). A module without a condition reads no profile; `cache` keeps the answers of
/// one run. With no organization, it applies. A profile that cannot be read (a card that the
/// profile rules reject) narrows nothing: the rules judge every module, so nothing is left
/// unjudged, and the error is reported (the same card fails the surfaces that read its profile,
/// such as the menu and the closing, with 1001).
pub(crate) fn module_applies_dated(
    ctx: &crate::ctx::ReadCtx<'_>,
    module: &str,
    org: &kernel::Id,
    date: chrono::NaiveDate,
    cache: &mut std::collections::HashMap<(String, kernel::Id, chrono::NaiveDate), bool>,
) -> crate::error::Result<bool> {
    let app = ctx.app();
    let Some(manifest) = app.manifest(module).filter(|m| !m.applies.is_empty()) else {
        return Ok(true);
    };
    let key = (module.to_string(), *org, date);
    if let Some(v) = cache.get(&key) {
        return Ok(*v);
    }
    let applies = match ctx.profile_facts(org, date) {
        Ok(Some(p)) => manifest.failing(&DatedOnly(p.as_ref())).is_none(),
        Ok(None) => true,
        Err(e) => {
            tracing::warn!(
                "профіль організації {org} на {date} не прочитано ({e}): правила модуля {module} \
                 судять без відбору за застосовністю"
            );
            true
        }
    };
    cache.insert(key, applies);
    Ok(applies)
}

/// What is wrong with a module's line (`Manifest::summary`, the line of `api.overview.modules[]`)
/// next to its `label`, or `None`. This is the only rule for the line: D13 applies it to an
/// application's modules, and a server test applies it to every module of the build, including the
/// core and server levels. The line says what the module does, without its name, which is shown
/// next to it in the overview and in the client's «Опис API» contents. It is wrong in these cases:
///
/// - no line, or the line is the label;
/// - the line starts with the label («ПДВ: податкові накладні», in any case, whole words);
/// - an area name before what the module does («Торгівля: закупівля, …», «Друк: PDF …», «Склад –
///   переміщення, списання»), which the label check misses when the area is not the label word for
///   word (`area_ahead`).
pub fn module_line_problem(label: &str, summary: Option<&str>) -> Option<String> {
    let name = label.trim();
    let Some(line) = summary
        .map(str::trim)
        .filter(|l| !l.is_empty() && *l != name)
    else {
        return Some("немає рядка опису модуля для агента (назва модуля — не опис)".to_string());
    };
    let (lower, lower_name) = (line.to_lowercase(), name.to_lowercase());
    let opens_with_name = !lower_name.is_empty()
        && lower
            .strip_prefix(&lower_name)
            .is_some_and(|rest| !rest.starts_with(char::is_alphanumeric));
    if opens_with_name {
        return Some(format!(
            "рядок опису модуля повторює його назву «{name}» на початку: «{line}»"
        ));
    }
    area_ahead(line).map(|area| {
        format!(
            "рядок опису модуля починається з назви ділянки «{area}» (як «<Ділянка>: перелік»), а не \
             з того, що модуль уміє: «{line}»"
        )
    })
}

/// The area name that prefixes a line, «<Ділянка>: перелік»: the text before a colon or a spaced
/// dash («—», «–», «-») in the first item (no comma or semicolon before it), with any number of
/// words («Податок на прибуток і податок на виведений капітал: …» is an area too). A colon between
/// two digits is a time or a ratio, not a separator («Розрахунки о 10:00, …»). A dash counts only
/// when a list follows: «Будь-який звіт — рецепт custom_report» says what the module does, while
/// «Торгівля — закупівля, продаж» names an area.
///
/// The check looks at the form rather than comparing with the area and module names in the
/// metadata, because names such as «Торгівля», «Гроші», «Друк» and «Фінзвітність» belong to no
/// section, report group or area.
fn area_ahead(line: &str) -> Option<String> {
    let first = match line.split([',', ';']).next() {
        Some(item) => item,
        None => line,
    };
    let mut heads = Vec::new();
    // The first colon that is not between two digits.
    let parts: Vec<&str> = first.split(':').collect();
    for (k, pair) in parts.windows(2).enumerate() {
        let before = pair
            .first()
            .is_some_and(|p| p.ends_with(|c: char| c.is_ascii_digit()));
        let after = pair
            .get(1)
            .is_some_and(|p| p.starts_with(|c: char| c.is_ascii_digit()));
        if !(before && after) {
            heads.push(
                parts
                    .iter()
                    .take(k + 1)
                    .copied()
                    .collect::<Vec<_>>()
                    .join(":"),
            );
            break;
        }
    }
    for sep in [" — ", " – ", " - "] {
        if let Some((head, rest)) = line.split_once(sep)
            && !head.contains([',', ';'])
            && rest.contains([',', ';'])
        {
            heads.push(head.to_string());
        }
    }
    heads
        .into_iter()
        .map(|head| head.trim().to_string())
        .filter(|head| !head.is_empty())
        .min_by_key(String::len)
}

/// What is wrong with a module's label, or `None`: a label is a short name, not «<Ділянка>: що
/// модуль уміє», which belongs in the line ([`module_line_problem`]).
pub fn module_label_problem(label: &str) -> Option<String> {
    label.contains(": ").then(|| {
        format!(
            "назва модуля «{}» має вигляд «<Ділянка>: …»: назва — коротка, що модуль уміє, каже \
             рядок опису",
            label.trim()
        )
    })
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::app::{AppBuilder, Module};

    trait Pricing: Send + Sync {}
    struct Fixed;
    impl Pricing for Fixed {}

    impl Point for dyn Pricing {
        type Item = dyn Pricing;
        type Arity = One;
        const NAME: &'static str = "pricing";
    }

    impl<T: Pricing + 'static> crate::platform::app::Accepts<T> for dyn Pricing {
        fn item(value: T) -> Arc<dyn Pricing> {
            Arc::new(value)
        }
    }

    struct Shop {
        requires: bool,
        outside: bool,
    }
    impl Module for Shop {
        fn manifest(&self) -> Manifest {
            // Test registrations need no description for an agent (D13).
            let m = Manifest::new("shop", "Магазин")
                .applies_to_all("тестова реєстрація")
                .version("0.1.0")
                .owns_rpc_prefix("shop")
                .of_tests();
            if self.requires {
                m.requires::<dyn Pricing>()
            } else {
                m
            }
        }
        fn register(&self, m: &mut crate::platform::app::ModuleBuilder<'_>) {
            let mut app = m.app().core();
            app.rpc(
                "shop.ping",
                "Перевірка",
                crate::usecase::Access::Public,
                |_, _| Ok(serde_json::json!(true)),
            );
            if self.outside {
                app.rpc(
                    "store.ping",
                    "Перевірка",
                    crate::usecase::Access::Public,
                    |_, _| Ok(serde_json::json!(true)),
                );
            }
        }
    }

    /// The extension point's owner (the core in the application).
    struct Owner;
    impl Module for Owner {
        fn manifest(&self) -> Manifest {
            Manifest::new("owner", "owner")
                .applies_to_all("тестова реєстрація")
                .version("0.1.0")
        }
        fn register(&self, m: &mut crate::platform::app::ModuleBuilder<'_>) {
            m.app().core().point::<dyn Pricing>();
        }
    }

    struct PricingModule;
    impl Module for PricingModule {
        fn manifest(&self) -> crate::platform::manifest::Manifest {
            crate::platform::manifest::Manifest::new("pricing", "pricing")
                .applies_to_all("тестова реєстрація")
                .version("0.1.0")
        }
        fn register(&self, m: &mut crate::platform::app::ModuleBuilder<'_>) {
            let mut app = m.app().core();
            app.contribute::<dyn Pricing>(Fixed);
        }
    }

    #[test]
    fn a_required_port_needs_a_provider() {
        let err = match AppBuilder::new()
            .module(Owner)
            .module(Shop {
                requires: true,
                outside: false,
            })
            .build()
        {
            Err(e) => e.to_string(),
            Ok(_) => panic!("must fail"),
        };
        assert!(
            err.contains("D09 [shop] маніфест вимагає точку «pricing» (`dyn "),
            "{err}"
        );
        assert!(
            err.contains("Pricing`), але жоден модуль застосунку її не вносить"),
            "{err}"
        );
        // The provider may come before or after the consumer.
        let app = AppBuilder::new()
            .module(Shop {
                requires: true,
                outside: false,
            })
            .module(PricingModule)
            .module(Owner)
            .build()
            .expect("provided");
        assert!(app.service::<dyn Pricing>().is_ok());
        // A service read without the declaration and without a contribution: the error of the arity
        // (the xtask `ports` finds such a reading statically).
        let app = AppBuilder::new()
            .module(Owner)
            .module(Shop {
                requires: false,
                outside: false,
            })
            .build()
            .expect("not required");
        let err = match app.service::<dyn Pricing>() {
            Err(e) => e.to_string(),
            Ok(_) => panic!("no contribution"),
        };
        assert!(
            err.contains("точка «pricing» без внеску: модуль не оголосив requires"),
            "{err}"
        );
    }

    #[test]
    fn methods_outside_the_namespace_of_the_module_fail_the_build() {
        let err = match AppBuilder::new()
            .module(Shop {
                requires: false,
                outside: true,
            })
            .build()
        {
            Err(e) => e.to_string(),
            Ok(_) => panic!("must fail"),
        };
        assert!(
            err.contains("D03 [shop] метод «store.ping» поза простором модуля (shop)"),
            "{err}"
        );
        let app = AppBuilder::new()
            .module(Shop {
                requires: false,
                outside: false,
            })
            .build()
            .unwrap();
        assert_eq!(app.manifest("shop").unwrap().label, "Магазин");
    }

    #[test]
    fn an_area_owns_its_prefix_and_has_a_label() {
        let m = Manifest::new("payroll", "Зарплата і кадри")
            .applies_to_all("тестова реєстрація")
            .owns_rpc_prefix("payroll")
            .area("hr", "Кадри")
            .area("hr", "Кадри");
        assert_eq!(m.areas, [("hr".to_string(), "Кадри".to_string())]);
        assert_eq!(m.rpc_prefixes, ["payroll", "hr"]);
        assert_eq!(m.area_label("hr"), Some("Кадри"));
        assert_eq!(m.area_label("payroll"), None);
    }

    #[test]
    fn the_applicability_is_the_first_failing_condition() {
        use crate::accounting::profile_flags::TestProfile;
        use crate::platform::meta::sections::ProfileFlag::*;
        let m = Manifest::new("shop", "Магазин")
            .applies(Visibility::legal_entity(), "юридична особа")
            .applies(Visibility::flag(HasRetail), "роздрібна торгівля")
            .steps_apply(Visibility::flag(VatPayer), "ПДВ");
        let fop = TestProfile::of(&[Fop, SingleTax3]);
        assert_eq!(m.not_applicable(&fop), Some("юридична особа"));
        assert_eq!(m.steps_not_applicable(&fop), Some("юридична особа"));
        let shop = TestProfile::of(&[HasRetail]);
        assert_eq!(m.not_applicable(&shop), None);
        assert_eq!(m.steps_not_applicable(&shop), Some("ПДВ"));
        let payer = TestProfile::of(&[HasRetail, VatPayer]);
        assert_eq!(m.steps_not_applicable(&payer), None);
        // A module that applies to every organization states why, and it applies.
        let all = Manifest::new("x", "X").applies_to_all("тестова реєстрація");
        assert_eq!(all.steps_not_applicable(&fop), None);
        assert_eq!(all.applies_to_all.as_deref(), Some("тестова реєстрація"));
    }

    /// A failing condition gives its reason and the card flags that would make it hold, with a hint
    /// on what to switch on; a dated fact or the kind of person cannot be switched.
    #[test]
    fn a_failing_condition_says_what_to_switch_on() {
        use crate::accounting::profile_flags::TestProfile;
        use crate::platform::meta::sections::ProfileFlag::*;
        let fop1 = TestProfile::of(&[Fop, SingleTax1]);
        let employees = Visibility::flag(HasEmployees);
        let n = NotApplicable::of("наймані працівники", &employees, &fop1);
        assert_eq!(n.switch_on, [HasEmployees]);
        assert_eq!(
            n.hint.as_deref(),
            Some("увімкніть у картці організації: «Є наймані працівники»")
        );
        // A condition of a legal entity with a flag: no switch of the card makes a ФОП one.
        let legal = Visibility::all([Visibility::legal_entity(), Visibility::flag(HasEmployees)]);
        let n = NotApplicable::of("юрособа з працівниками", &legal, &fop1);
        assert!(
            n.switch_on.is_empty(),
            "a ФОП switches no flag into a legal entity"
        );
        assert_eq!(n.hint, None);
        let vat = Visibility::flag(VatPayer);
        assert!(NotApplicable::of("ПДВ", &vat, &fop1).switch_on.is_empty());
        assert_eq!(legal.describe(), "юридична особа, є наймані працівники");
        // The fixed assets: the flag switches them on for a ФОП too.
        let assets = Visibility::flag(HasFixedAssets);
        let n = NotApplicable::of("основні засоби", &assets, &fop1);
        assert_eq!(n.switch_on, [HasFixedAssets]);
    }

    #[test]
    fn a_namespace_label_owns_its_prefix_and_is_not_an_area() {
        let m = Manifest::new("payroll", "Зарплата і кадри")
            .applies_to_all("тестова реєстрація")
            .owns_rpc_prefix("payroll")
            .rpc_label("payroll", "Зарплата: розрахунок")
            .rpc_label("payroll", "інша назва")
            .rpc_label("salary", "Виплати");
        assert_eq!(m.rpc_prefixes, ["payroll", "salary"]);
        assert_eq!(m.rpc_label_of("payroll"), Some("Зарплата: розрахунок"));
        assert_eq!(m.rpc_label_of("salary"), Some("Виплати"));
        assert_eq!(m.rpc_label_of("hr"), None);
        assert!(m.areas.is_empty());
    }

    /// Module labels and lines: `(label, old line «<Ділянка>: …», line now)`. Every old line breaks
    /// the [`module_line_problem`] rule and no current one does: the rule enforces the form rather
    /// than relying on agreement.
    const LINES: &[(&str, &str, &str)] = &[
        (
            "Ядро",
            "Ядро: довідники, документи, проведення, план рахунків, звіти ГК",
            "Довідники, документи, проведення, план рахунків, звіти ГК",
        ),
        (
            "Друковані форми",
            "Друк: PDF документів і звітів, XLSX",
            "PDF документів і звітів, XLSX",
        ),
        (
            "Регламентована звітність",
            "Звітність до ДПС: XML за XSD, перевірка, журнал подань",
            "XML для ДПС за XSD, перевірка, журнал подань",
        ),
        (
            "Конструктор звітів",
            "Конструктор звітів: будь-який звіт за рахунками, регістрами й документами — рецепт custom_report",
            "Будь-який звіт за рахунками, регістрами й документами — рецепт custom_report",
        ),
        (
            "Продаж і закупівля",
            "Торгівля: закупівля, продаж, повернення, розрахунки",
            "Закупівля, продаж, повернення, розрахунки",
        ),
        (
            "Склад і собівартість",
            "Склад: переміщення, списання, інвентаризація, собівартість",
            "Переміщення, списання, інвентаризація, собівартість",
        ),
        (
            "Виробництво",
            "Виробництво: специфікації, випуск, собівартість",
            "Специфікації, випуск, собівартість",
        ),
        (
            "Роздрібна торгівля",
            "Роздріб: Z-звіти, торгова націнка",
            "Z-звіти, торгова націнка",
        ),
        (
            "Банк і каса",
            "Гроші: банк, каса, виписки, підзвітні особи",
            "Банк, каса, виписки, підзвітні особи",
        ),
        (
            "ПДВ",
            "ПДВ: податкові накладні, ЄРПН, декларація",
            "Податкові накладні, ЄРПН, декларація",
        ),
        (
            "Необоротні активи",
            "Необоротні активи: введення, амортизація, вибуття",
            "Введення, амортизація, вибуття",
        ),
        (
            "Зарплата і кадри",
            "Зарплата й кадри: нарахування, податки, ЄСВ, табель",
            "Нарахування, податки, ЄСВ, табель",
        ),
        (
            "ФОП і єдиний податок",
            "ФОП: єдиний податок, книга доходів, декларація",
            "Єдиний податок, книга доходів, декларація",
        ),
        (
            "Кредити, депозити й оренда",
            "Фінанси: кредити, депозити, оренда",
            "Графік платежів, відсотки, оренда фінансова й операційна, дивіденди",
        ),
        (
            "Місцеві податки",
            "Місцеві податки: земля, нерухомість, транспорт",
            "Земля, нерухомість, транспорт",
        ),
        (
            "Транспорт і ПММ",
            "Транспорт: подорожні листи, ПММ",
            "Подорожні листи, ПММ",
        ),
        (
            "Комісія і переробка",
            "Комісія й переробка: передача комісіонеру, його звіт і повернення, давальницька сировина, запаси в агентів",
            "Передача комісіонеру, його звіт і повернення, давальницька сировина, запаси в агентів",
        ),
        (
            "Фінансова звітність",
            "Фінзвітність: баланс, звіт про фінрезультати, перевірка, затвердження",
            "Баланс, звіт про фінрезультати, перевірка, затвердження",
        ),
        ("Демо-дані", "Демо-дані: шаблони баз", "Шаблони демо-баз"),
        (
            "Перенесення з BAS / 1С",
            "Перенесення з BAS / 1С: довідники й залишки з файлів XLSX і CSV",
            "Довідники й залишки з файлів XLSX і CSV",
        ),
        (
            "Сервер",
            "Сервер: бази (режим app), вхід, сеанси",
            "Бази (режим app), вхід, сеанси",
        ),
        (
            "Відповідальне зберігання (шаблон модуля)",
            "Відповідальне зберігання: цінності поклажодавців на субрахунку 023",
            "Цінності поклажодавців на субрахунку 023",
        ),
    ];

    #[test]
    fn a_module_line_says_what_the_module_does_without_its_name() {
        for (label, old, now) in LINES {
            assert!(
                module_line_problem(label, Some(old)).is_some(),
                "{label}: «{old}»"
            );
            assert_eq!(
                module_line_problem(label, Some(now)),
                None,
                "{label}: «{now}»"
            );
            assert_eq!(module_label_problem(label), None, "{label}");
        }
        // A line that does not repeat the module name, with « — » after the first comma.
        assert_eq!(
            module_line_problem(
                "Закриття періоду",
                Some(
                    "Податок на прибуток і ПнВК (profitTax.*), річні коригування, журнал закриття; \
                 закриття місяця й року — closing.* ядра"
                )
            ),
            None
        );
        // Three more breaks: the name in another case and a dash, an area with a dash, the area of
        // the first item past a semicolon-free list.
        for (label, line) in [
            (
                "Продаж і закупівля",
                "продаж і закупівля — рахунки, накладні",
            ),
            (
                "Продаж і закупівля",
                "Продаж й закупівля: рахунки, накладні",
            ),
            ("Склад і собівартість", "Склад — переміщення; списання"),
            // The short dash, a hyphen with spaces, a colon without a space.
            ("Продаж і закупівля", "Торгівля – закупівля, продаж"),
            ("Продаж і закупівля", "Торгівля - закупівля, продаж"),
            ("Продаж і закупівля", "Торгівля:закупівля, продаж"),
            // An area of any number of words before the colon or the dash.
            (
                "Перенесення з BAS / 1С",
                "Довідники з 1С: Підприємство, залишки",
            ),
            (
                "Необоротні активи",
                "Облік основних засобів підприємства: введення, амортизація",
            ),
            (
                "Закриття періоду",
                "Податок на прибуток і податок на виведений капітал — декларація, ПнВК",
            ),
            (
                "Банк і каса",
                "Виписки банку за форматом клієнт-банку: імпорт, звірка",
            ),
            // A time before the area does not hide it.
            ("Банк і каса", "Каса о 10:00: виписки, звірка"),
        ] {
            assert!(
                module_line_problem(label, Some(line)).is_some(),
                "{label}: «{line}»"
            );
        }
        // A line, not an area: a dash with no list after it, a dash past the first item, a colon
        // between digits (a time), a hyphen inside a word.
        for (label, line) in [
            (
                "Конструктор звітів",
                "Будь-який звіт — рецепт custom_report",
            ),
            (
                "Конструктор звітів",
                "Будь-який звіт за рахунками, регістрами й документами — рецепт custom_report",
            ),
            ("Банк і каса", "Розрахунки о 10:00, виписки, звірка"),
            ("Роздрібна торгівля", "Z-звіти, торгова націнка"),
        ] {
            assert_eq!(
                module_line_problem(label, Some(line)),
                None,
                "{label}: «{line}»"
            );
        }
        assert!(module_line_problem("ПДВ", None).is_some());
        assert!(module_line_problem("ПДВ", Some("")).is_some());
        assert!(module_line_problem("ПДВ", Some(" ПДВ ")).is_some());
        // A label in the old form is a separate finding.
        assert!(module_label_problem("Сервер: бази, вхід, сеанси").is_some());
    }
}
