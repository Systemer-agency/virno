//! The module trait and what the application knows about a registered module.

use std::marker::PhantomData;

use super::*;
use crate::meta::capabilities::Capability;
use crate::platform::acting::Scoped;
use crate::platform::ledger::norms::NormDef;
use crate::platform::manifest::{Manifest, ModuleId};
use crate::platform::policy::{OptionClass, OptionUse};
use crate::platform::settings::SettingDef;
use crate::typed::{TypedCatalog, TypedDocument};

/// A functional module. Every `mod-*` crate exports `pub struct XxxModule;` implementing it.
/// Object-safe: the application registers `&dyn Module`.
pub trait Module {
    /// What the module is and needs: its code and label (the only source of both), its ports and
    /// its namespaces (RPC prefixes, policy sections, table prefixes). See
    /// [`crate::platform::manifest`].
    // surface: What the module is and needs
    fn manifest(&self) -> Manifest;
    /// Registers what the module owns (migrations, catalogs, documents, registers, calculators,
    /// closing steps, reports, RPC methods, seeders) through its builder: every [`ModuleBuilder`]
    /// verb writes as this module ([`ModuleBuilder::id`]).
    // surface: Registers what the module owns (migrations, catalogs, documents, registers,
    // calculators, closing steps, reports, RPC methods, seeders) through its builder
    fn register(&self, m: &mut ModuleBuilder<'_>);

    /// The Rust path of the module type: its first segment is the crate of the module, which
    /// owns the marker types of the types the module registers (`engine::typed::Kind`).
    /// Not to be overridden.
    #[doc(hidden)]
    // surface: The Rust path of the module type
    fn type_path(&self) -> &'static str {
        std::any::type_name::<Self>()
    }
}

/// What a module registers through: the application builder seen as module [`ModuleBuilder::id`].
/// Its verbs declare only what the module owns; the owner is not written out, the builder supplies
/// it.
///
/// It gives the module nothing else: no method returns the [`AppBuilder`] or a [`CoreBuilder`], so
/// the type itself keeps core-only registrations out of a module's reach. A platform-level crate
/// registers as the core in [`PlatformModule::register_core`].
pub struct ModuleBuilder<'a> {
    pub(super) app: &'a mut AppBuilder,
    pub(super) id: ModuleId,
}

impl<'a> ModuleBuilder<'a> {
    /// The builder of the module `id` over `app` (only `AppBuilder::add_module` makes one: a
    /// module cannot write as another).
    pub(crate) fn new(app: &'a mut AppBuilder, id: ModuleId) -> Self {
        ModuleBuilder { app, id }
    }

    /// The module this builder registers as.
    // surface: The module this builder registers as
    pub fn id(&self) -> ModuleId {
        self.id
    }

    /// The underlying application builder, for the engine itself (the verbs implemented in other
    /// engine files, and its own tests).
    pub(crate) fn app(&mut self) -> &mut AppBuilder {
        self.app
    }

    /// [`ModuleBuilder::app`] to read.
    pub(crate) fn app_ref(&self) -> &AppBuilder {
        self.app
    }
}

/// Information about a registered module (`system.info.get`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct ModuleInfo {
    pub code: String,
    pub label: String,
    /// The group of «Звіти» the reports of the module are listed in ([`Manifest::report_group`];
    /// the module label when it names none).
    ///
    /// [`Manifest::report_group`]: crate::platform::manifest::Manifest::report_group
    #[serde(rename = "reportGroup", default)]
    pub report_group: String,
}

/// The verbs: each declares something the module owns and writes it as module [`ModuleBuilder::id`]
/// into the [`AppBuilder`] registries, in call order. A verb returns either the builder or a handle
/// for further declarations about the object (`m.document(X).typed::<K>()`). The core registers its
/// own objects with the same verbs ([`CoreBuilder`] derefs to its `ModuleBuilder`). Defined
/// elsewhere: `usecase` (`api::usecase`), `demo` (`demo`), `extend` (`extension`), `contribute`
/// ([`super::point`]), and the typed handles' `invariants`, `based_on`, `basis_field`
/// (`typed::aggregate`).
impl<'a> ModuleBuilder<'a> {
    /// A document type of the module; the handle declares its marker, its invariants, «на
    /// підставі», its print form and its legal operations.
    // surface: A document type of the module
    pub fn document(&mut self, ty: impl DocumentType + 'static) -> DocDecl<'_> {
        let app = &mut *self.app;
        let ty: Arc<dyn DocumentType> = Arc::new(ty);
        let ty: Arc<dyn DocumentType> = match app.registering_module() {
            Some(m) => Arc::new(Scoped::new(m, ty)),
            None => ty,
        };
        let mut meta = ty.meta();
        declare::document(app, &meta);
        if meta.module.is_empty() {
            meta.module = app.current_module.clone();
        }
        let code = meta.code.clone();
        if app.documents.contains_key(&meta.code) || app.catalogs.contains_key(&meta.code) {
            let first = app.object_module(&meta.code);
            let text = crate::platform::declare::d02_unique::twice(
                &app.current_module,
                "тип документа",
                &meta.code,
                first,
            );
            app.errors.push(text);
        } else {
            app.documents.insert(
                code.clone(),
                DocEntry {
                    ty,
                    meta,
                    row_keys: Vec::new(),
                    row_value_keys: Vec::new(),
                },
            );
        }
        DocDecl { app, code }
    }

    /// A catalog type of the module (a [`CatalogTypeMeta`] is a type without its own behaviour).
    // surface: A catalog type of the module (a [`CatalogTypeMeta`] is a type without its own
    // behaviour)
    pub fn catalog(&mut self, ty: impl CatalogType + 'static) -> CatDecl<'_> {
        let app = &mut *self.app;
        let ty: Arc<dyn CatalogType> = Arc::new(ty);
        let ty: Arc<dyn CatalogType> = match app.registering_module() {
            Some(m) => Arc::new(Scoped::new(m, ty)),
            None => ty,
        };
        let mut meta = ty.meta();
        declare::catalog(app, &meta);
        if meta.module.is_empty() {
            meta.module = app.current_module.clone();
        }
        if meta.org_scoped && !meta.fields.iter().any(|f| f.name == "org") {
            meta.fields.insert(
                0,
                FieldMeta::reference("org", "Організація", "organization").required(),
            );
        }
        let code = meta.code.clone();
        if app.catalogs.contains_key(&meta.code) || app.documents.contains_key(&meta.code) {
            let first = app.object_module(&meta.code);
            let text = crate::platform::declare::d02_unique::twice(
                &app.current_module,
                "довідник",
                &meta.code,
                first,
            );
            app.errors.push(text);
        } else {
            app.catalogs.insert(code.clone(), CatalogEntry { ty, meta });
        }
        CatDecl { app, code }
    }

    /// A register of the module: an accumulation register ([`RegisterDef`]) or a periodic
    /// information register ([`InfoRegisterDef`]: the meaning of its dimensions and values for the
    /// report builder and `meta.infoRegisters`).
    // surface: A register of the module
    pub fn register(&mut self, def: impl Into<RegisterSpec>) -> RegDecl<'_> {
        let app = &mut *self.app;
        let code = match def.into() {
            RegisterSpec::Accumulation(def) => accumulation_register(app, def),
            RegisterSpec::Info(def) => {
                let code = def.code.clone();
                if app.info_registers.contains_key(&def.code) {
                    let first = app.info_register_modules.get(&def.code).map(String::as_str);
                    let text = crate::platform::declare::d02_unique::twice(
                        &app.current_module,
                        "регістр відомостей",
                        &def.code,
                        first,
                    );
                    app.errors.push(text);
                } else {
                    app.errors.extend(crate::info_meta::check(&def));
                    // Only core registers may have class `analytic`: a register that a build does
                    // not know is read as `closing_input`, so a database's regulated fingerprint is
                    // the same with and without a module (a register of an over-ledger module is
                    // `protected`, that is, not read, either way: `extension_module::findings`,
                    // `modules_seen::is_of_absent`).
                    if def.class == crate::typed::DataClass::Analytic
                        && app.registering_module().is_some()
                    {
                        app.errors.push(format!(
                            "D05 [{}] регістр відомостей «{}»: лише відомості ядра аналітики закриття переносить без читання; відомість регламентованого модуля — вхід закриття, модуля над обліком — закриттям не читається",
                            app.current_module, def.code
                        ));
                    }
                    app.info_register_modules
                        .insert(def.code.clone(), app.current_module.clone());
                    app.info_registers.insert(def.code.clone(), def);
                }
                code
            }
        };
        RegDecl { app, code }
    }

    /// A report of the module. Its results pass the presentation rules of report columns
    /// ([`crate::platform::report::Arranged`]) whoever runs it: `report.run`, a print form, the
    /// XLSX export.
    // surface: A report of the module
    pub fn report(&mut self, r: impl Report + 'static) -> RepDecl<'_> {
        let app = &mut *self.app;
        let ty: Arc<dyn Report> = Arc::new(crate::platform::report::Arranged(r));
        let ty: Arc<dyn Report> = match app.registering_module() {
            Some(m) => Arc::new(Scoped::new(m, ty)),
            None => ty,
        };
        let mut meta = ty.meta();
        declare::report(app, &meta);
        if meta.module.is_empty() {
            meta.module = app.current_module.clone();
        }
        let code = meta.code.clone();
        if let Some(first) = app.reports.get(&meta.code) {
            let text = crate::platform::declare::d02_unique::twice(
                &app.current_module,
                "звіт",
                &meta.code,
                Some(&first.meta.module),
            );
            app.errors.push(text);
        } else {
            app.reports.insert(code.clone(), ReportEntry { ty, meta });
        }
        RepDecl { app, code }
    }

    /// A print form whose every target is a document type, catalog type or report of the module or
    /// the core. Another module's target gives D06, `Any*` gives D05: forms for every document or
    /// report belong to the core (`CoreBuilder::print_form`). The call order is the order of a
    /// type's forms in `meta`; a form with one target may be declared on its handle instead
    /// (`.print(f)`), if that keeps the order.
    // surface: A print form whose every target is a document type, catalog type or report of the
    // module or the core (another module's target gives D06, `Any*` gives D05)
    pub fn print_form(&mut self, f: impl PrintForm + 'static) -> &mut Self {
        let code = f.meta().code;
        self.app.print_form(f);
        crate::platform::declare::verbs::own_targets(self.app, &code);
        self
    }

    /// A ledger rule of the module: document rules are checked before every commit for the changed
    /// recorders, state rules by `integrity.start`. The handle declares which documents are its
    /// legal operations.
    // surface: A ledger rule of the module
    pub fn rule(&mut self, r: impl Invariant + 'static) -> RuleDecl<'_> {
        let code = r.code().to_string();
        push_rule(self.app, Box::new(r));
        RuleDecl {
            app: &mut *self.app,
            code,
        }
    }

    /// A «Перевірка обліку» check: it reads the books and produces remarks that block nothing; the
    /// screen and the panel show them. `build` checks its declaration (D02, D03, D05, D06, D13,
    /// D15).
    // surface: the review, thresholds and deadlines verbs, which register a module's «Перевірка
    // обліку» checks
    pub fn review(&mut self, r: impl crate::platform::review::Review + 'static) -> &mut Self {
        let app = &mut *self.app;
        let mut meta = r.meta();
        meta.owner = app.current_module.clone();
        let r: Arc<dyn crate::platform::review::Review> = Arc::new(r);
        let r: Arc<dyn crate::platform::review::Review> = match app.registering_module() {
            Some(m) => Arc::new(Scoped::new(m, r)),
            None => r,
        };
        app.slot_mut::<crate::platform::review::ReviewRegistry>()
            .reviews
            .push(crate::platform::review::registry_entry(r, meta));
        self
    }

    /// Versions of the module's review thresholds: a data file in its crate, compiled into the
    /// binary (`m.thresholds(engine::threshold_data!("review/x.yaml"))`). A new version is a line
    /// in the file, not code.
    // surface: the review, thresholds and deadlines verbs, which register a module's «Перевірка
    // обліку» checks
    pub fn thresholds(&mut self, data: crate::platform::review::ThresholdData) -> &mut Self {
        let app = &mut *self.app;
        let module = app.current_module.clone();
        app.slot_mut::<crate::platform::review::ReviewRegistry>()
            .files
            .push((data, module));
        self
    }

    /// A source of deadlines for the «Потребує уваги» panel: what to file, pay or register, and by
    /// which date. Not a remark: it has no mark.
    // surface: the review, thresholds and deadlines verbs, which register a module's «Перевірка
    // обліку» checks
    pub fn deadlines(
        &mut self,
        s: impl crate::platform::review::DeadlineSource + 'static,
    ) -> &mut Self {
        let app = &mut *self.app;
        let mut meta = s.meta();
        meta.owner = app.current_module.clone();
        let s: Arc<dyn crate::platform::review::DeadlineSource> = Arc::new(s);
        let s: Arc<dyn crate::platform::review::DeadlineSource> = match app.registering_module() {
            Some(m) => Arc::new(Scoped::new(m, s)),
            None => s,
        };
        app.slot_mut::<crate::platform::review::ReviewRegistry>()
            .deadlines
            .push(crate::platform::review::deadline_entry(s, meta));
        self
    }

    /// A signal for the sections' «Потребує уваги» panels (a section's workplace): a module counter
    /// of the work waiting in its area. Read-only; `build` checks the declaration
    /// (`declare/d16_workspace.rs`).
    // surface: «Робоче місце ділянки»: the signals and deadline_signal verbs, which declare a
    // module's signals for the sections' «Потребує уваги» panels
    pub fn signals(
        &mut self,
        s: impl crate::platform::review::SignalSource + 'static,
    ) -> &mut Self {
        let app = &mut *self.app;
        let mut meta = s.meta();
        meta.owner = app.current_module.clone();
        let s: Arc<dyn crate::platform::review::SignalSource> = Arc::new(s);
        let s: Arc<dyn crate::platform::review::SignalSource> = match app.registering_module() {
            Some(m) => Arc::new(Scoped::new(m, s)),
            None => s,
        };
        app.slot_mut::<crate::platform::review::ReviewRegistry>()
            .signals
            .push(crate::platform::review::signal::source_entry(s, meta));
        self
    }

    /// Shows the deadlines of one of the module's sources (`m.deadlines`) as a signal in the
    /// section panels ([`crate::platform::review::DeadlineSignal`]): the core counts them during
    /// the «Потребує уваги» panel run, with the source's rights.
    // surface: «Робоче місце ділянки»: the signals and deadline_signal verbs, which declare a
    // module's signals for the sections' «Потребує уваги» panels
    pub fn deadline_signal(&mut self, g: crate::platform::review::DeadlineSignal) -> &mut Self {
        let app = &mut *self.app;
        let module = app.current_module.clone();
        app.slot_mut::<crate::platform::review::ReviewRegistry>()
            .signals
            .push(crate::platform::review::signal::deadline_entry(g, &module));
        self
    }

    /// A calculator of derived movements. In every round calculators run in the order `build` sets:
    /// a stable topological sort by their [`Calculator::after`] declarations (`calc::run_order`),
    /// not module order.
    // surface: A calculator of derived movements
    pub fn calculator(&mut self, c: impl Calculator + 'static) -> &mut Self {
        let app = &mut *self.app;
        if let Some(i) = app.calculators.iter().position(|x| x.code() == c.code()) {
            let first = app.calculator_modules.get(i).map(String::as_str);
            let text = crate::platform::declare::d02_unique::twice(
                &app.current_module,
                "калькулятор",
                c.code(),
                first,
            );
            app.errors.push(text);
            return self;
        }
        let c: Arc<dyn Calculator> = Arc::new(c);
        let c: Arc<dyn Calculator> = match app.registering_module() {
            Some(m) => Arc::new(Scoped::new(m, c)),
            None => c,
        };
        app.calculators.push(c);
        app.calculator_modules.push(app.current_module.clone());
        self
    }

    /// Registers written on behalf of every document that moves register `lead`, regardless of
    /// which module owns the document: either a calculator that follows `lead` (a single tax
    /// payer's income book follows the nature of money) or a record that the movement constructor
    /// of `lead` writes with it (the nature of money with `cash`). They join the `related` of every
    /// type that moves `lead`, including a manual operation and a Z-report.
    // surface: registers written on behalf of every document that moves a register: the nature of
    // money follows `cash` and a single tax payer's income book follows the nature, for every type
    // that moves money, whichever module owns it
    pub fn moves_with(
        &mut self,
        lead: crate::extension::RegisterKey,
        followers: &[crate::extension::RegisterKey],
    ) -> &mut Self {
        for f in followers {
            let pair = (lead.code().to_string(), f.code().to_string());
            if !self.app.register_followers.contains(&pair) {
                self.app.register_followers.push(pair);
            }
        }
        self
    }

    /// A month or year closing step.
    // surface: A month or year closing step
    pub fn closing_step(&mut self, s: impl ClosingStep + 'static) -> &mut Self {
        let app = &mut *self.app;
        if let Some(i) = app.closing_steps.iter().position(|x| x.code() == s.code()) {
            let first = app.closing_step_modules.get(i).map(String::as_str);
            let text = crate::platform::declare::d02_unique::twice(
                &app.current_module,
                "крок закриття",
                s.code(),
                first,
            );
            app.errors.push(text);
            return self;
        }
        // Deadlines of the step's diagnostics are applied on the business date.
        let s: Arc<dyn ClosingStep> = Arc::new(crate::platform::closing::RegisteredStep(s));
        let s: Arc<dyn ClosingStep> = match app.registering_module() {
            Some(m) => Arc::new(Scoped::new(m, s)),
            None => s,
        };
        app.closing_steps.push(s);
        app.closing_step_modules.push(app.current_module.clone());
        self
    }

    /// A step of `org.create`, the wizard «Нове підприємство». Steps run in `order` inside
    /// one transaction; see [`SetupStep`].
    // surface: A step of `org.create`, the wizard «Нове підприємство»
    pub fn setup_step(&mut self, s: impl SetupStep + 'static) -> &mut Self {
        let app = &mut *self.app;
        if app.setup_steps.iter().any(|x| x.code() == s.code()) {
            let text = crate::platform::declare::d02_unique::twice(
                &app.current_module,
                "крок майстра «Нова організація»",
                s.code(),
                None,
            );
            app.errors.push(text);
            return self;
        }
        app.setup_step_modules
            .push((s.code().to_string(), app.current_module.clone()));
        let s: Arc<dyn SetupStep> = Arc::new(s);
        let s: Arc<dyn SetupStep> = match app.registering_module() {
            Some(m) => Arc::new(Scoped::new(m, s)),
            None => s,
        };
        app.setup_steps.push(s);
        self
    }

    /// The legal norms the module declares (`norms.list`, the checks of `norms.versions.set`): the
    /// accounting core declares the norms of Ukrainian law, and a module declares its own. The
    /// registry records the module as the owner of each ([`App::norm_owner`]). A code declared
    /// twice is D02, a `build` error; a module's norm code is in its namespace (D03).
    // surface: The norms of the legislation the module declares (`norms.list`, the checks of
    // `norms.versions.set`)
    pub fn norms(&mut self, defs: &'static [NormDef]) -> &mut Self {
        let app = &mut *self.app;
        for d in defs {
            if let Some(i) = app.hooks.norm_defs.iter().position(|x| x.code == d.code) {
                let text = crate::platform::declare::d02_unique::twice(
                    &app.current_module,
                    "норму законодавства",
                    d.code,
                    app.hooks.norm_owners.get(i).map(String::as_str),
                );
                app.errors.push(text);
                continue;
            }
            app.hooks.norm_defs.push(*d);
            app.hooks.norm_owners.push(app.current_module.clone());
        }
        self
    }

    /// Reference data sets the module reads: classifiers and details that the state publishes and
    /// changes independently of the program, so they ship in a signed pack next to the program, not
    /// in its code. A set is stored in the cards of a catalog or in the database's reference table;
    /// the registry records the module as its owner. A code declared twice is D02, a `build` error;
    /// a module's set code is in its namespace (D03).
    // surface: a module's reference data sets: the classifiers live in the `.oblikdata` pack, not
    // in the code
    pub fn reference_sets(
        &mut self,
        defs: &'static [crate::platform::reference::ReferenceSetDef],
    ) -> &mut Self {
        let app = &mut *self.app;
        for d in defs {
            if let Some((_, owner)) = app
                .hooks
                .reference_sets
                .iter()
                .find(|(x, _)| x.code == d.code)
            {
                let text = crate::platform::declare::d02_unique::twice(
                    &app.current_module,
                    "набір довідкових даних",
                    d.code,
                    Some(owner.as_str()),
                );
                app.errors.push(text);
                continue;
            }
            if let Some(catalog) = d.catalog()
                && let Some((_, owner)) = app
                    .hooks
                    .reference_sets
                    .iter()
                    .find(|(x, _)| x.catalog() == Some(catalog))
            {
                app.errors.push(format!(
                    "набір довідкових даних «{}» заповнює довідник «{catalog}», який уже заповнює набір модуля «{owner}»",
                    d.code
                ));
                continue;
            }
            app.hooks
                .reference_sets
                .push((*d, app.current_module.clone()));
        }
        self
    }

    /// Built-in versions of the norms the module declares: a data file in its crate, compiled into
    /// the binary (`m.norm_data(engine::norm_data!("norms/vat.yaml"))`). `build` checks every
    /// version against its norm's declaration; the seeder `engine.norms_sync` brings the program
    /// layer of every database in line with the files. A new norm version is a line in the file,
    /// not code.
    // surface: a module's built-in norm versions are a data file in its crate, compiled in
    // (`m.norm_data(engine::norm_data!(..))`), not values in Rust seeders (`m.seed(..)`)
    pub fn norm_data(&mut self, data: crate::platform::ledger::norm_data::NormData) -> &mut Self {
        let app = &mut *self.app;
        let module = app.current_module.clone();
        app.hooks.norm_data.push((data, module));
        self
    }

    /// Registers the rule `code` of the module's derived fields
    /// ([`crate::meta::FieldMeta::derived`]): it gives its answer for the form around the field,
    /// and the registration says how to read `None` ([`crate::platform::meta::derived::or_gone`],
    /// `or_undecided`, `offers`). A code registered twice, or named by a field but registered by
    /// nobody, is a `build` error.
    // surface: a derived field is declared in the metadata and derived by the rule of its owning
    // module (a row's VAT rate, an employee's expense account): one mechanism rather than per-type
    // «when blank» fills
    pub fn derive_rule(
        &mut self,
        code: &'static str,
        rule: crate::platform::meta::derived::DeriveFn,
    ) -> &mut Self {
        let app = &mut *self.app;
        if declare::one(app, &format!("derive_rule:{code}")) {
            app.slot_mut::<crate::platform::meta::derived::DeriveRules>()
                .0
                .insert(code, rule);
        }
        self
    }

    /// Declares a code generator for card type `catalog`, used instead of the core's numbering for
    /// a new card saved without a code (e.g. an employee's tab number from the organization's
    /// numbering). `None` from the generator keeps the core's numbering. One generator per type (a
    /// second one is a `build` error).
    // surface: a module numbers a type's cards through a declaration, not by filling the blank code
    // from its extension
    pub fn code_generator(
        &mut self,
        catalog: &'static str,
        generator: crate::platform::catalog::CodeGeneratorFn,
    ) -> &mut Self {
        let app = &mut *self.app;
        if declare::one(app, &format!("code_generator:{catalog}")) {
            app.slot_mut::<crate::platform::catalog::CodeGenerators>()
                .0
                .push((catalog.to_string(), generator));
        }
        self
    }

    /// Makes field `field` of another layer's card type `catalog` derived by the module's rule
    /// `rule` from the card fields `from`, e.g. «Код КП» on the core position from payroll's
    /// «Професія». The field's metadata names the rule and the module
    /// ([`crate::meta::derived::Derive::module`]). A field that already has a rule (from its type
    /// or another module), or an unknown type or field, is a `build` error.
    // surface: a module makes a core card field derived by its rule rather than filling it «when
    // blank» from its extension
    pub fn derive_field(
        &mut self,
        catalog: &'static str,
        field: &'static str,
        rule: &'static str,
        from: &[&'static str],
    ) -> &mut Self {
        self.push_derive_field(catalog, field, None, rule, from)
    }

    /// [`Self::derive_field`] for one part of a composite field
    /// ([`crate::meta::derived::Derive::part`]): the item «Амортизація» of the cost address of a
    /// fixed asset of the core (`analytics.expense_item`), its account typed.
    // surface: a module derives a part of a composite field of a core card
    pub fn derive_field_part(
        &mut self,
        catalog: &'static str,
        field: &'static str,
        part: &str,
        rule: &'static str,
        from: &[&'static str],
    ) -> &mut Self {
        self.push_derive_field(catalog, field, Some(part), rule, from)
    }

    fn push_derive_field(
        &mut self,
        catalog: &'static str,
        field: &'static str,
        part: Option<&str>,
        rule: &'static str,
        from: &[&'static str],
    ) -> &mut Self {
        let app = &mut *self.app;
        let module = app.current_module.clone();
        app.hooks
            .derive_fields
            .push(crate::platform::meta::derived::DeriveField {
                catalog,
                field,
                derive: crate::platform::meta::derived::Derive {
                    rule: rule.to_string(),
                    from: from.iter().map(|f| f.to_string()).collect(),
                    module: Some(module),
                    part: part.map(str::to_string),
                },
            });
        self
    }

    /// The forced value of the derived fields with the module's rule `code`: what the law sets
    /// regardless of what the accountant typed (the zero rate for exported goods). It is asked
    /// before the rule. A code forced twice is a `build` error.
    // surface: a forced value of a derived field (a rate the law sets) overrides a typed one and
    // lets go once its reason is gone
    pub fn derive_force(
        &mut self,
        code: &'static str,
        rule: crate::platform::meta::derived::ForceFn,
    ) -> &mut Self {
        let app = &mut *self.app;
        if declare::one(app, &format!("derive_force:{code}")) {
            app.slot_mut::<crate::platform::meta::derived::DeriveForces>()
                .0
                .insert(code, rule);
        }
        self
    }

    /// The program settings the module declares (`settings.list`, `api.module`, the checks of
    /// `settings.set`): program behaviour with a good default that no law prescribes. The registry
    /// records the module as the owner of each ([`App::setting_owner`]). These are `build` errors:
    /// a code declared twice (D02), a module's setting code outside its namespace (D03), and a
    /// declaration without a label, a description or a default within its bounds (D14).
    // surface: the settings verb, which declares a module's program settings
    pub fn settings(&mut self, defs: &'static [SettingDef]) -> &mut Self {
        let app = &mut *self.app;
        for d in defs {
            if let Some(i) = app.hooks.setting_defs.iter().position(|x| x.code == d.code) {
                let text = crate::platform::declare::d02_unique::twice(
                    &app.current_module,
                    "налаштування програми",
                    d.code,
                    app.hooks.setting_owners.get(i).map(String::as_str),
                );
                app.errors.push(text);
                continue;
            }
            app.hooks.setting_defs.push(*d);
            app.hooks.setting_owners.push(app.current_module.clone());
        }
        self
    }

    /// The module's notice catalogue ([`crate::notice`]): a closed enum written with
    /// [`crate::notices!`]. `build` checks every code (D17: in the module's namespace, Ukrainian
    /// texts, an action and a confirmation that exist; D02: declared once); `notices.list` lists
    /// them.
    // surface: the notices verb, which declares a module's notice catalogue (`engine::notices!`,
    // D17, `notices.list`)
    pub fn notices<C: crate::notice::NoticeCatalog>(&mut self) -> &mut Self {
        let module = self.app.current_module.clone();
        self.app
            .slot_mut::<crate::platform::notice::NoticeRegistry>()
            .add::<C>(&module);
        self
    }

    /// An analytic type of the module: a row in «Види аналітики» (`analytic_type`) with source
    /// `MODULE`, written by the core types seeder once per revision of the declarations. The code
    /// is `<module>.<snake_case>`; a code outside the module's namespace or declared twice fails
    /// the application build. For «Може бути об'єктом витрат» and «Регламентований», see
    /// [`crate::platform::analytics::decl`]. Writes nothing to the books.
    // surface: the analytic_type verb, by which a module declares its analytic type (its own list
    // or from a catalog, cost object, hierarchy, regulated by the open version only); the
    // declaration becomes a seeded row of «Види аналітики»
    pub fn analytic_type(
        &mut self,
        decl: impl crate::platform::analytics::TypeDeclaration,
    ) -> &mut Self {
        use crate::platform::analytics::decl::{DeclaredType, DeclaredTypes, refusal};
        let spec = decl.into_spec();
        let shortcut = crate::platform::analytics::decl::shortcut(&spec);
        let app = &mut *self.app;
        let module = app.current_module.clone();
        let known = app.slot_mut::<DeclaredTypes>();
        match refusal(&module, spec.code, known) {
            Some(text) => app.errors.push(text),
            None => {
                known.0.push(DeclaredType { module, spec });
                // `place`: a shortcut to the type's values in the module's section
                if let Some(p) = shortcut {
                    self.menu(Menu::processor(p));
                }
            }
        }
        self
    }

    /// The predefined items of `catalog` the module seeds (`engine::seeding::ensure_catalog_item`)
    /// and finds by their `codes`: the save of a card refuses to change the code of one
    /// («Предопределенные» of 1С).
    // surface: the module's predefined items (their codes are stable; a seeder creates only them)
    pub fn predefined<'c>(
        &mut self,
        catalog: &str,
        codes: impl IntoIterator<Item = &'c str>,
    ) -> &mut Self {
        self.app
            .slot_mut::<crate::platform::catalog::predefined::PredefinedItems>()
            .add(catalog, codes);
        self
    }

    /// A module seeder ([`Seed`]): it runs once per database, in registration order, inside a
    /// transaction; a revised one runs once per revision of the data it keeps up to date.
    // surface: A seeder of the module ([`Seed`])
    pub fn seed(&mut self, s: Seed) -> &mut Self {
        let Seed {
            name,
            run,
            revision,
            epoch,
            reads_sets,
        } = s;
        let app = &mut *self.app;
        if let Some(problem) = past_epoch(&name, epoch) {
            app.errors.push(problem);
            return self;
        }
        if app.seeders.iter().any(|s| s.name == name) {
            let first = crate::platform::declare::d02_unique::claimant(app, "seeder", &name);
            let text = crate::platform::declare::d02_unique::twice(
                &app.current_module,
                "початкове заповнення",
                &name,
                first,
            );
            app.errors.push(text);
            return self;
        }
        declare::seeder(app, &name);
        // A seeder writes on behalf of its module, so the owner checks of information registers and
        // calculators see the module, as for its RPC methods (a seeder registered outside a module,
        // as in a builder test, has none).
        let module = app.current_module.clone();
        app.seeders.push(Seeder {
            name: name.clone(),
            run: Arc::new(move |tx| {
                if module.is_empty() {
                    run(tx)
                } else {
                    tx.as_module(&module, |c| run(c))
                }
            }),
            revision,
            key: name,
            reads_sets,
        });
        self
    }

    /// A section, an option or a clause of the order on the accounting policy ([`Policy`]).
    // surface: A section, an option or a clause of the order on the accounting policy ([`Policy`])
    pub fn policy(&mut self, p: Policy) -> &mut Self {
        let app = &mut *self.app;
        match p.0 {
            #[cfg(feature = "test-stubs")]
            PolicyItem::StubOption {
                section,
                label,
                field,
            } => {
                let section = section.unwrap_or_else(|| app.current_module.clone());
                push_policy_option(
                    app,
                    &section,
                    label.as_deref(),
                    *field,
                    None,
                    OptionAt::plain(OptionClass::OrgSetting),
                );
            }
            PolicyItem::Section(s) => policy_section(app, s),
            PolicyItem::ClauseIn { section, option } => {
                let section = section.unwrap_or_else(|| app.current_module.clone());
                // saturate: a clause outside a typed section that declares no class is an element
                // (the documented meaning of `NumberedOption::class` = `None`)
                let at = OptionAt::plain(option.class.unwrap_or(OptionClass::Element));
                policy_clause_in(app, &section, *option, at, None);
            }
            PolicyItem::Typed(t) => policy_typed(app, *t),
            PolicyItem::Statement {
                section,
                no,
                name,
                text,
                norm,
                printed,
            } => push_policy_statement(
                app,
                &section,
                no,
                &name,
                (StatementKind::Fixed, printed),
                &text,
                norm,
            ),
            PolicyItem::Key(key) => push_policy_key(app, *key),
        }
        self
    }

    /// A client menu item ([`Menu`]: a section, a processor or the place of a module object).
    // surface: A client menu item ([`Menu`])
    pub fn menu(&mut self, m: Menu) -> &mut Self {
        let app = &mut *self.app;
        match m.0 {
            MenuItem::Section(s) => {
                if app.sections.contains_key(&s.code) {
                    let text = crate::platform::declare::d02_unique::twice(
                        &app.current_module,
                        "розділ меню",
                        &s.code,
                        None,
                    );
                    app.errors.push(text);
                } else {
                    // The section's module: its bricks belong to the module
                    // (`access::Part::OwnSections`).
                    let module = app.current_module.clone();
                    app.slot_mut::<crate::platform::access::catalog::SectionOwners>()
                        .0
                        .insert(s.code.clone(), module);
                    app.sections.insert(s.code.clone(), s);
                }
            }
            MenuItem::Processor(mut p) => {
                declare::processor(app, &p);
                if p.module.is_empty() {
                    p.module = app.current_module.clone();
                }
                if let Some(first) = app.processors.get(&p.code) {
                    let text = crate::platform::declare::d02_unique::twice(
                        &app.current_module,
                        "обробку",
                        &p.code,
                        Some(&first.module),
                    );
                    app.errors.push(text);
                } else {
                    app.processors.insert(p.code.clone(), p);
                }
            }
            MenuItem::Place(item, placement) => {
                crate::platform::declare::verbs::own_place(app, item.kind, item.code);
                place(app, item.kind, item.code, placement);
            }
            MenuItem::Action(mut a) => {
                a.module = app.current_module.clone();
                app.slot_mut::<crate::platform::meta::workspace::Actions>()
                    .0
                    .push(a);
            }
        }
        self
    }

    /// The module's schema migrations, applied in registration order.
    // surface: The module's schema migrations, applied in registration order
    pub fn migrations(&mut self, m: &'static [Migration]) -> &mut Self {
        crate::platform::declare::migrations(self.app, m);
        self.app.migrations.extend_from_slice(m);
        self
    }

    /// The module's tables whose rows are inputs of period closing
    /// ([`crate::platform::storage::DatedTable`]): each is one of [`ModuleBuilder::tables`], and
    /// its rows are written only inside [`crate::WriteCtx::write_own`].
    // surface: the tables of a module whose rows are inputs of the closing (DatedTable) — written
    // only through WriteCtx::write_own, the period lock is the core's
    pub fn dated_tables(
        &mut self,
        tables: &'static [crate::platform::storage::DatedTable],
    ) -> &mut Self {
        for t in tables {
            self.app
                .dated_tables
                .push((*t, self.app.current_module.clone()));
        }
        self
    }

    /// The module's tables: every table its migrations create, declared with [`store::table!`] with
    /// the module as owner (`build` checks both, D03).
    // surface: a module registers its tables as declarations table!{tier, owner,
    // entity}; replaces Manifest::table_prefix (the owner is read from the name)
    pub fn tables(&mut self, tables: &'static [crate::platform::storage::Table]) -> &mut Self {
        for t in tables {
            crate::platform::declare::d02_unique::claim(self.app, "table", t.name());
            self.app
                .tables
                .push(crate::platform::storage::DeclaredTable {
                    table: *t,
                    module: self.app.current_module.clone(),
                });
        }
        self
    }

    /// A mark on the module's documents, by their key ([`crate::platform::marks`]): the write keeps
    /// it, and a reader of the module reads the marked documents of an organization.
    // surface: a mark on a module's documents by their key (engine::marks: drv_core_document_marks,
    // recomputed by its rule when the transaction that touches its sources commits), read in
    // O(marked) instead of scanning the documents
    pub fn document_mark(&mut self, m: &'static crate::platform::marks::DocMark) -> &mut Self {
        self.app.document_marks.push(m);
        self
    }

    // surface: a kind of memoized read of a module, whose results readers take ready-made
    // (`engine::verdict::memo`, `drv_core_read_memos`): its code is in the module's namespace, and
    // it says how a stored slot is recomputed (`ledgerd bases derived check`)
    pub fn memo(&mut self, kind: crate::platform::verdict::memo::MemoKind) -> &mut Self {
        let app = &mut *self.app;
        let module = app.current_module.clone();
        if !kind.code.starts_with(&format!("{module}.")) {
            app.errors.push(format!(
                "{} [{module}] запам'ятоване читання «{}»: код — у просторі модуля ({module}.…)",
                crate::platform::declare::Check::D03.code(),
                kind.code
            ));
            return self;
        }
        let id = app.registering_module();
        let twice = app
            .slot_ref::<crate::platform::verdict::memo::MemoKinds>()
            .is_some_and(|kinds| kinds.0.iter().any(|(k, _)| k.code == kind.code));
        if twice {
            let text = crate::platform::declare::d02_unique::twice(
                &module,
                "запам'ятоване читання",
                kind.code,
                None,
            );
            app.errors.push(text);
            return self;
        }
        app.slot_mut::<crate::platform::verdict::memo::MemoKinds>()
            .0
            .push((kind, id));
        self
    }

    /// Declares derived data of the module: how its `drv_*` tables are rebuilt from the books, and
    /// the version of that rebuild ([`crate::platform::storage::Derived`]). Every `drv_*` table
    /// that the module declares with [`ModuleBuilder::tables`] is covered by one (`build` checks
    /// it). When a database is opened, a declaration it does not hold at its version is rebuilt.
    // surface: a module declares the derived tables drv_* it keeps and how they are rebuilt from
    // the books (fold or replay); `storage::tiers`: every drv_* table is covered by exactly one
    // declaration, and opening rebuilds a stale version
    pub fn derived(&mut self, d: &'static crate::platform::storage::Derived) -> &mut Self {
        self.app
            .derived
            .push(crate::platform::storage::DeclaredDerived {
                derived: d,
                module: self.app.current_module.clone(),
            });
        self
    }
}

/// The accumulation register `def` (spec name): its code.
fn accumulation_register(app: &mut AppBuilder, def: RegisterDef) -> String {
    let code = def.code.clone();
    if app.registers.contains_key(&def.code) {
        let first = app.register_modules.get(&def.code).map(String::as_str);
        let text = crate::platform::declare::d02_unique::twice(
            &app.current_module,
            "регістр",
            &def.code,
            first,
        );
        app.errors.push(text);
        return code;
    }
    if def.dims.len() > 6 || def.resources.len() > 4 {
        app.errors.push(format!(
            "register `{}`: at most 6 dimensions and 4 resources are supported",
            def.code
        ));
        return code;
    }
    for r in &def.resources {
        let Some(dim) = &r.currency_of else { continue };
        if r.kind != ResourceKind::Amount {
            app.errors.push(format!(
                "register `{}`: `currencyOf` on `{}` that is not an amount",
                def.code, r.name
            ));
        }
        if !def.dims.iter().any(|d| &d.name == dim) {
            app.errors.push(format!(
                "register `{}`: `{}` has `currencyOf` unknown dimension `{dim}`",
                def.code, r.name
            ));
        }
    }
    app.register_modules
        .insert(def.code.clone(), app.current_module.clone());
    app.registers.insert(def.code.clone(), def);
    code
}

/// A ledger rule of the module being registered ([`ModuleBuilder::rule`], the rules of a mirror,
/// [`CoreBuilder::invariant_boxed`]).
pub(super) fn push_rule(app: &mut AppBuilder, rule: Box<dyn Invariant>) {
    if let Some((_, first)) = app.invariants.iter().find(|(r, _)| r.code() == rule.code()) {
        let text = crate::platform::declare::d02_unique::twice(
            &app.current_module,
            "правило",
            rule.code(),
            Some(first),
        );
        app.errors.push(text);
        return;
    }
    let rule: Arc<dyn Invariant> = Arc::from(rule);
    let rule: Arc<dyn Invariant> = match app.registering_module() {
        Some(m) => Arc::new(Scoped::new(m, rule)),
        None => rule,
    };
    app.invariants.push((rule, app.current_module.clone()));
}

/// Adds a register's ledger mirror ([`RegDecl::mirror`], [`CoreBuilder::mirror_declared`]); `build`
/// checks that each of its rules is registered.
pub(super) fn push_mirror(app: &mut AppBuilder, mut mirror: crate::platform::integrity::Mirror) {
    mirror.module = app.current_module.clone();
    app.mirrors.push(mirror);
}

/// A placement applied by `build` to the type `code` of `kind` when that type is registered and
/// declares no placements itself ([`Menu::place`], [`CoreBuilder::place`]).
pub(super) fn place(
    app: &mut AppBuilder,
    kind: ItemKind,
    code: &str,
    placement: crate::meta::Placement,
) {
    declare::placement(app, kind, code);
    app.default_placements
        .push((kind, code.to_string(), placement));
}

/// Places the object `code` of `kind`, just registered by its module, from the verb's handle
/// (`m.document(X).place(section, order)`): the object's own place, in the group of its kind
/// (`documents`, `catalogs`, `reports`). An object's placements keep the call order, and an object
/// placed this way gets none of the default layout ([`Menu::place`], [`CoreBuilder::place`]). Type
/// metadata has no separate placement to write: the module that registers the object owns both the
/// object and its place.
fn place_own(app: &mut AppBuilder, kind: ItemKind, code: &str, section: &str, order: u32) {
    let (placements, group) = match kind {
        ItemKind::Document => (
            app.documents.get_mut(code).map(|e| &mut e.meta.placements),
            "documents",
        ),
        ItemKind::Catalog => (
            app.catalogs.get_mut(code).map(|e| &mut e.meta.placements),
            "catalogs",
        ),
        ItemKind::Report => (
            app.reports.get_mut(code).map(|e| &mut e.meta.placements),
            "reports",
        ),
    };
    // A code declared twice fails `build` already (D02), whichever object its handle places.
    if let Some(placements) = placements {
        placements.push(crate::meta::Placement::new(section, group, order));
    }
}

/// Marks the object `code` of `kind`, just registered by its module, as restricted: the bricks of
/// its sections do not include it; only a brick named by a contribution grants it.
fn restrict(app: &mut AppBuilder, kind: ItemKind, code: &str) {
    app.slot_mut::<crate::platform::access::catalog::Marks>()
        .restricted
        .insert((kind, code.to_string()));
}

/// Declares the `doc_types` of the module being registered as legal operations of the ledger rule
/// `rule` («операція → документ»). The module that owns a document says which rule's accounts it
/// legally posts to, so the rule's owner (the core) does not have to list module codes. The types
/// are added to `RuleMeta::legal_paths`; a rule that is not registered (a module without its owner)
/// is skipped.
pub(crate) fn push_legal_path(app: &mut AppBuilder, rule: &str, doc_types: &[&str]) {
    app.legal_paths.push((
        rule.to_string(),
        doc_types.iter().map(|d| d.to_string()).collect(),
        app.current_module.clone(),
    ));
}

/// [`push_legal_path`] by capability: document types of any module that declare `cap` (e.g.
/// `Cap::SalaryPayout`, payroll's «Виплата зарплати», for a cash desk rule) are legal operations of
/// the rule. A module thus names another module's documents by what they do, not by their codes.
/// `build` resolves this after every module has registered its documents.
fn legal_path_of(app: &mut AppBuilder, rule: &str, cap: Capability) {
    app.legal_path_caps
        .push((rule.to_string(), cap, app.current_module.clone()));
}

/// An option of the accounting policy order in section `section`.
///
/// An option in the module's own section (`policy.<module>.<name>`) is drawn on the policy form
/// (`meta.policyOptions`), and `policy.set` checks its value against the metadata (kind,
/// enumeration, account), reporting every invalid option at once (1001). An option declared without
/// a clause is not a clause of the accounting policy order but a detail of the order itself. In a
/// separate section (`costs`: the cost accounting scheme) the form titles it `label` (`None`: the
/// declared section's title, otherwise the module's label).
fn push_policy_option(
    app: &mut AppBuilder,
    section: &str,
    label: Option<&str>,
    field: FieldMeta,
    clause: Option<PolicyClause>,
    at: OptionAt,
) {
    let module = section.to_string();
    let path = match &at.group {
        Some(g) => format!("{module}.{g}.{}", field.name),
        None => format!("{module}.{}", field.name),
    };
    if app
        .policy_options
        .iter()
        .any(|o| o.module == module && o.group == at.group && o.field.name == field.name)
        || (at.group.is_none()
            && app
                .policy_statements
                .iter()
                .any(|x| x.section == module && x.name == field.name))
    {
        let text = crate::platform::declare::d02_unique::twice(
            &app.current_module,
            "опцію облікової політики",
            &path,
            None,
        );
        app.errors.push(text);
        return;
    }
    // A group is one key of the section; its parts are names inside it.
    match &at.group {
        Some(g) => {
            if !app
                .policy_options
                .iter()
                .any(|o| o.module == module && o.group.as_ref() == Some(g))
            {
                declare::policy(app, section, g);
            }
        }
        None => declare::policy(app, section, &field.name),
    }
    let declared = app.policy_sections.iter().find(|s| s.key == module);
    let flat = declared.is_some_and(|s| s.flat);
    let module_label = label
        .map(str::to_string)
        .or_else(|| declared.map(|s| s.title.clone()))
        .unwrap_or_else(|| {
            app.modules
                .iter()
                .find(|m| m.code == module)
                .map(|m| m.label.clone())
                .unwrap_or_else(|| module.clone())
        });
    app.policy_options.push(PolicyOption {
        module,
        module_label,
        field,
        flat,
        clause,
        class: at.class,
        setup: at.setup,
        group: at.group,
        group_label: at.group_label,
        profile_default: at.profile_default,
        amounts: at.amounts,
    });
}

/// Where a form option is and what it is: its class, whether the wizard asks about it, the group it
/// is stored in.
struct OptionAt {
    /// The typical value by the profile of a new organization.
    profile_default: Option<crate::platform::policy::ProfileDefault>,
    class: OptionClass,
    setup: bool,
    group: Option<String>,
    group_label: Option<String>,
    /// Whether a setting of the organization changes the amounts (`OptionUse::Form::amounts`).
    amounts: Option<bool>,
}

impl OptionAt {
    /// An option of an untyped section (the accounting core) of the class `class`.
    fn plain(class: OptionClass) -> Self {
        OptionAt {
            profile_default: None,
            class,
            setup: false,
            group: None,
            group_label: None,
            amounts: None,
        }
    }
}

/// Clears `required` on a field with a default, and likewise on the parts of a group.
fn unrequire_defaulted(f: &mut FieldMeta) {
    if f.default.is_some() {
        f.required = false;
    }
    for p in &mut f.parts {
        unrequire_defaulted(p);
    }
}

/// Registers the options of a typed section ([`Policy::typed`]): every structure field, either on
/// the form (each part of a group at its nested path) or as a declared key with the reason it is
/// not on the form (`#[option(internal, reason)]`); the order clauses the module numbers; and the
/// section reader that `policy.set` checks a policy with.
fn policy_typed(app: &mut AppBuilder, t: TypedSection) {
    let TypedSection {
        key,
        flat,
        label,
        options,
        clauses,
        reader,
    } = t;
    for (mut meta, use_) in options {
        // An option the default of its metadata fills is never «required» on the form or in the
        // schema: not set, it reads as that default (a non-`Option` field of the structure).
        unrequire_defaulted(&mut meta);
        match use_ {
            OptionUse::Internal { reason } => {
                let mut field = meta;
                if field.hint.is_none() {
                    field.hint = Some(reason.to_string());
                }
                let k = if flat {
                    crate::platform::policy::PolicyKey::top(field)
                } else {
                    crate::platform::policy::PolicyKey::in_section(key, field)
                };
                push_policy_key(app, k);
            }
            OptionUse::Form {
                class,
                setup,
                group,
                amounts,
            } => {
                let group_label = group.then(|| meta.label.clone());
                let entries: Vec<(Option<String>, FieldMeta)> = if group {
                    meta.parts
                        .iter()
                        .map(|p| (Some(meta.name.clone()), p.clone()))
                        .collect()
                } else {
                    vec![(None, meta)]
                };
                for (g, field) in entries {
                    let at = OptionAt {
                        profile_default: None,
                        class,
                        setup,
                        group: g.clone(),
                        group_label: group_label.clone(),
                        amounts,
                    };
                    match clauses(g.as_deref(), field) {
                        PolicyEntry::Numbered(n) => {
                            if n.class.is_some_and(|c| c != class) {
                                app.errors.push(format!(
                                    "policy option `{key}.{}`: the class is that of its field (`#[option(…)]`), not of the clause",
                                    n.field.name
                                ));
                                continue;
                            }
                            policy_clause_in(app, key, *n, at, label);
                        }
                        PolicyEntry::Plain(f) => push_policy_option(app, key, label, *f, None, at),
                    }
                }
            }
        }
    }
    app.policy_readers.push(reader);
}

/// Registers a policy record key that is not a form field ([`Policy::key`]). Its name is unique
/// among the options, keys and described clauses of its section (D02), and its section (or the key
/// itself, at the top level of the record) is in the module's namespace (D03).
fn push_policy_key(app: &mut AppBuilder, key: crate::platform::policy::PolicyKey) {
    let name = key.field.name.clone();
    let repeated = match &key.section {
        Some(section) => {
            app.policy_options
                .iter()
                .any(|o| !o.flat && &o.module == section && o.field.name == name)
                || app
                    .policy_keys
                    .iter()
                    .any(|k| k.section.as_ref() == Some(section) && k.field.name == name)
        }
        None => {
            app.policy_options
                .iter()
                .any(|o| (o.flat && o.field.name == name) || (!o.flat && o.module == name))
                || app.policy_keys.iter().any(|k| match &k.section {
                    Some(section) => *section == name,
                    None => k.field.name == name,
                })
        }
    };
    if repeated {
        let text = crate::platform::declare::d02_unique::twice(
            &app.current_module,
            "ключ облікової політики",
            &key.path(),
            None,
        );
        app.errors.push(text);
        return;
    }
    match &key.section {
        Some(section) => declare::policy(app, section, &name),
        None => declare::policy(app, &name, ""),
    }
    app.policy_keys.push(key);
}

/// Registers a section of the accounting policy order: its permanent number and title, and the
/// organizations it applies to. The section's clauses are declared after it.
fn policy_section(app: &mut AppBuilder, section: PolicyOrderSection) {
    if section.no == 0 {
        app.errors.push(format!(
            "policy section `{}`: the number starts from 1",
            section.key
        ));
        return;
    }
    if let Some(taken) = app
        .policy_sections
        .iter()
        .find(|s| s.key == section.key || s.no == section.no)
    {
        app.errors.push(format!(
            "policy section `{}` (№ {}) repeats the section `{}` (№ {})",
            section.key, section.no, taken.key, taken.no
        ));
        return;
    }
    app.policy_sections.push(section);
}

/// Registers an option of the previously declared section `section` as a clause of the accounting
/// policy order (`FieldMeta::boolean(…).clause(3)`), with the permanent number `section.clause`.
fn policy_clause_in(
    app: &mut AppBuilder,
    section: &str,
    option: NumberedOption,
    at: OptionAt,
    label: Option<&str>,
) {
    let NumberedOption {
        no,
        field,
        norm,
        section: printed_in,
        class: _,
        value_notes,
        order_text,
        applies,
        describe,
        setup,
        printed_in_appendix,
        profile_default,
        amounts,
    } = option;
    let at = OptionAt {
        setup: at.setup || setup,
        profile_default: profile_default.or(at.profile_default),
        amounts: amounts.or(at.amounts),
        ..at
    };
    let who = format!("policy option `{section}.{}`", field.name);
    let printed_in = printed_in.unwrap_or_else(|| section.to_string());
    // The class decides what is printed: elements and taxpayer decisions are printed, organization
    // settings are not, unless the reference appendix prints them (`printed_in_appendix`: the
    // conditions of pay); outside an appendix the mark is an error.
    let appendix = app
        .policy_sections
        .iter()
        .any(|s| s.key == printed_in && s.appendix);
    if printed_in_appendix && !appendix {
        app.errors.push(format!(
            "{who}: `printed_in_appendix` — the section `{printed_in}` of the order is not an appendix"
        ));
    }
    let printed = at.class.printed() || (appendix && printed_in_appendix);
    // A group has one clause (its key names the group, `ClauseRef::key`).
    if at.group.is_some()
        && app
            .policy_options
            .iter()
            .any(|o| o.module == section && o.group == at.group && o.clause.is_some())
    {
        app.errors.push(format!(
            "{who}: a group of options is one clause of the order — its other options have no number"
        ));
        return;
    }
    if let Some(number) = policy_clause_number(app, &printed_in, no, &who) {
        let clause = PolicyClause {
            number,
            section: printed_in,
            no,
            norm,
            printed,
            value_notes,
            order_text,
            applies,
            tax_decision: at.class == OptionClass::TaxChoice,
            describe,
        };
        push_policy_option(app, section, label, field, Some(clause), at);
    }
}

/// `section.clause` of a new clause, or an error: the section is not declared, the number is
/// zero or taken.
fn policy_clause_number(app: &mut AppBuilder, section: &str, no: u16, who: &str) -> Option<String> {
    let Some(s) = app.policy_sections.iter().find(|s| s.key == section) else {
        app.errors.push(format!(
            "{who}: the section `{section}` of the order is not declared (`policy_section`)"
        ));
        return None;
    };
    let section_no = s.no;
    let taken = app
        .policy_options
        .iter()
        .filter_map(|o| o.clause.as_ref())
        .filter(|c| c.section == section)
        .map(|c| c.no)
        .chain(
            app.policy_statements
                .iter()
                .filter(|x| x.section == section)
                .map(|x| x.no),
        )
        .any(|n| n == no);
    if no == 0 || taken {
        app.errors.push(format!(
            "{who}: the clause number {section_no}.{no} is zero or taken"
        ));
        return None;
    }
    Some(format!("{section_no}.{no}"))
}

/// Registers a fixed clause of the order (a method the program applies one way for every
/// organization; a clause that prints a value the field metadata cannot describe). `name`
/// identifies the clause in the lock file (`section.name`).
fn push_policy_statement(
    app: &mut AppBuilder,
    section: &str,
    no: u16,
    name: &str,
    (kind, printed): (StatementKind, bool),
    text: &str,
    norm: Option<crate::platform::integrity::Basis>,
) {
    let who = format!("policy clause `{section}.{name}`");
    let repeated = app
        .policy_statements
        .iter()
        .any(|x| x.section == section && x.name == name)
        || app
            .policy_options
            .iter()
            .any(|o| o.module == section && o.field.name == name);
    if repeated {
        let text = crate::platform::declare::d02_unique::twice(
            &app.current_module,
            "пункт наказу про облікову політику",
            &format!("{section}.{name}"),
            None,
        );
        app.errors.push(text);
        return;
    }
    if let Some(number) = policy_clause_number(app, section, no, &who) {
        declare::policy(app, section, name);
        app.policy_statements.push(PolicyStatement {
            section: section.to_string(),
            name: name.to_string(),
            number,
            no,
            kind,
            text: text.to_string(),
            norm,
            printed,
        });
    }
}

/// What [`ModuleBuilder::register`] declares: an accumulation register or an information
/// register.
pub enum RegisterSpec {
    Accumulation(RegisterDef),
    Info(InfoRegisterDef),
}

impl From<RegisterDef> for RegisterSpec {
    fn from(def: RegisterDef) -> Self {
        RegisterSpec::Accumulation(def)
    }
}

impl From<InfoRegisterDef> for RegisterSpec {
    fn from(def: InfoRegisterDef) -> Self {
        RegisterSpec::Info(def)
    }
}

/// A seeder ([`ModuleBuilder::seed`]): it runs once per database, in registration order, inside a
/// transaction; a revised one runs once per revision of the data it keeps up to date. The name is
/// in the module's namespace (`<code>.…`, D03).
pub struct Seed {
    name: String,
    run: SeedFn,
    revision: Option<RevisionFn>,
    /// [`Seed::changing_rows`]: the format epoch of the databases whose rows the seeder changes.
    epoch: Option<i64>,
    /// [`Seed::reading`]: the sets of reference data the seeder reads.
    reads_sets: &'static [&'static str],
}

impl Seed {
    /// A seeder that runs once per database.
    pub fn run<F>(name: &str, f: F) -> Seed
    where
        F: Fn(&mut WriteCtx<'_>) -> Result<()> + Send + Sync + 'static,
    {
        Seed {
            name: name.to_string(),
            run: Arc::new(f),
            revision: None,
            epoch: None,
            reads_sets: &[],
        }
    }

    /// An unrevised seeder that changes rows already held by databases of format epoch `epoch`
    /// (rather than only filling a new database). It declares that epoch, and `build` rejects a
    /// seeder of a past epoch: a new epoch starts from a collapsed schema with no seeders for old
    /// databases, so the code that brought earlier-epoch databases up to date is removed along with
    /// them.
    pub fn changing_rows<F>(name: &str, epoch: i64, f: F) -> Seed
    where
        F: Fn(&mut WriteCtx<'_>) -> Result<()> + Send + Sync + 'static,
    {
        Seed {
            name: name.to_string(),
            run: Arc::new(f),
            revision: None,
            epoch: Some(epoch),
            reads_sets: &[],
        }
    }

    /// A seeder that runs once per database **and per revision** of the data it keeps up to date
    /// (`sys_core_seeders` stores `name@revision`). `build` computes `revision` once over the whole
    /// application (including every module's patches). When a newer build yields another revision,
    /// the seeder is pending again, the database is not current ([`App::is_current`]) and its next
    /// opening runs the seeder in the «Оновлено дані бази» journal operation. This is for system
    /// data that a release updates in existing databases (the attributes of the reference chart of
    /// accounts, `engine.chart_sync`).
    pub fn revised<R, F>(name: &str, revision: R, f: F) -> Seed
    where
        R: Fn(&App) -> String + Send + Sync + 'static,
        F: Fn(&mut WriteCtx<'_>) -> Result<()> + Send + Sync + 'static,
    {
        Seed {
            name: name.to_string(),
            run: Arc::new(f),
            revision: Some(Arc::new(revision)),
            epoch: None,
            reads_sets: &[],
        }
    }

    /// The seeder reads the reference data sets `codes` (`ReferenceSetDef::code`): in a database
    /// made without the pack it runs once more when one of them first arrives, so it must fill only
    /// what is still empty.
    pub fn reading(mut self, codes: &'static [&'static str]) -> Seed {
        self.reads_sets = codes;
        self
    }
}

/// The rejection message for a seeder of a past format epoch ([`Seed::changing_rows`]): its
/// declared epoch, or the epoch in its name (`…_e8_002`, the naming of the old databases' seeders),
/// is not the current one ([`store::FORMAT_EPOCH`]). `None` if the seeder is of the current epoch.
fn past_epoch(name: &str, declared: Option<i64>) -> Option<String> {
    let named = name
        .split(|c: char| !c.is_ascii_alphanumeric())
        .flat_map(|part| part.split('_'))
        .filter_map(|w| w.strip_prefix('e'))
        .find(|digits| !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit()));
    // Digits only, so parsing fails only for a number beyond `i64`; no epoch has such a name, so it
    // is rejected rather than read as «no epoch».
    let named = match named.map(str::parse::<i64>) {
        None => None,
        Some(Ok(epoch)) => Some(epoch),
        Some(Err(_)) => {
            return Some(format!(
                "початкове заповнення «{name}»: епоха в назві — не номер епохи формату"
            ));
        }
    };
    let epoch = declared.or(named)?;
    (epoch != store::FORMAT_EPOCH).then(|| {
        format!(
            "початкове заповнення «{name}» змінює рядки баз епохи e{epoch}, а формат програми — \
             e{}: заповнення баз минулої епохи прибирають разом зі згорнутою схемою",
            store::FORMAT_EPOCH
        )
    })
}

/// What [`ModuleBuilder::policy`] declares of the accounting policy order: one constructor per
/// `policy_*` function of `AppBuilder`, with the same arguments.
pub struct Policy(PolicyItem);

enum PolicyItem {
    #[cfg(feature = "test-stubs")]
    StubOption {
        section: Option<String>,
        label: Option<String>,
        field: Box<FieldMeta>,
    },
    Section(PolicyOrderSection),
    ClauseIn {
        /// `None` means the module's section.
        section: Option<String>,
        option: Box<NumberedOption>,
    },
    Typed(Box<TypedSection>),
    Statement {
        section: String,
        no: u16,
        name: String,
        text: String,
        norm: Option<crate::platform::integrity::Basis>,
        printed: bool,
    },
    Key(Box<crate::platform::policy::PolicyKey>),
}

impl Policy {
    /// The options of typed section `T` (`#[derive(DocFields, PolicySection)]`). Every structure
    /// field is either a form option of its class (each part of a group at its nested path,
    /// `closing.doubtfulDebts.method`) or a declared key with a reason
    /// (`#[option(internal, reason)]`). `clauses` numbers an option as a clause of the order
    /// (`f.clause(4).norm(…)`) or keeps it unnumbered (`f.into()`); it receives a part's group
    /// (`Some("doubtfulDebts")`) and the field metadata. `policy.set` reads the section with `T`
    /// ([`crate::platform::policy::read_section`]) and rejects its errors.
    pub fn typed<T: crate::platform::policy::PolicySection + 'static>(
        clauses: impl Fn(Option<&str>, FieldMeta) -> PolicyEntry + 'static,
    ) -> Policy {
        Policy(PolicyItem::Typed(Box::new(TypedSection {
            key: T::KEY,
            flat: T::FLAT,
            label: T::LABEL,
            options: T::options(),
            clauses: Box::new(clauses),
            reader: SectionReader {
                key: T::KEY,
                flat: T::FLAT,
                read: read_as::<T>,
                retired: T::RETIRED,
            },
        })))
    }

    /// [`Policy::typed`] with options numbered in the field order of `T`: clauses 1, 2, … of its
    /// section (the working chart accounts: `item_accounts`, `settlement_accounts`). Parts of a
    /// group are not fields of `T`, so they get no number.
    pub fn typed_numbered<T: crate::platform::policy::PolicySection + 'static>() -> Policy {
        let names: Vec<String> = T::field_metas().into_iter().map(|f| f.name).collect();
        Self::typed::<T>(move |group, f| {
            match (1u16..)
                .zip(&names)
                .find(|(_, name)| group.is_none() && **name == f.name)
            {
                Some((no, _)) => f.clause(no).into(),
                None => f.into(),
            }
        })
    }

    /// A section of the order.
    pub fn section(s: PolicyOrderSection) -> Policy {
        Policy(PolicyItem::Section(s))
    }

    /// A numbered option of the accounting core's previously declared section `section` (its class
    /// is [`NumberedOption::class`], an element by default). A module's options are fields of its
    /// typed section ([`Policy::typed`]).
    pub(crate) fn clause_in(section: &str, o: NumberedOption) -> Policy {
        Policy(PolicyItem::ClauseIn {
            section: Some(section.to_string()),
            option: Box::new(o),
        })
    }

    /// An untyped option of the module's section, for the probe modules of the tests only
    /// (`test-stubs`: a production module declares its options by its typed section,
    /// [`Policy::typed`]). A setting of the organization.
    #[cfg(feature = "test-stubs")]
    pub fn stub_option(field: FieldMeta) -> Policy {
        Policy(PolicyItem::StubOption {
            section: None,
            label: None,
            field: Box::new(field),
        })
    }

    /// [`Policy::stub_option`] in the section `section` titled `label`.
    #[cfg(feature = "test-stubs")]
    pub fn stub_option_in(section: &str, label: Option<&str>, field: FieldMeta) -> Policy {
        Policy(PolicyItem::StubOption {
            section: Some(section.to_string()),
            label: label.map(str::to_string),
            field: Box::new(field),
        })
    }

    /// An untyped numbered option of the module's section, for the probe modules of the tests
    /// only (`test-stubs`).
    #[cfg(feature = "test-stubs")]
    pub fn stub_clause(o: NumberedOption) -> Policy {
        Policy(PolicyItem::ClauseIn {
            section: None,
            option: Box::new(o),
        })
    }

    /// [`Policy::stub_clause`] in the section `section`.
    #[cfg(feature = "test-stubs")]
    pub fn stub_clause_in(section: &str, o: NumberedOption) -> Policy {
        Policy(PolicyItem::ClauseIn {
            section: Some(section.to_string()),
            option: Box::new(o),
        })
    }

    /// A fixed clause of the order.
    pub fn statement(
        section: &str,
        no: u16,
        name: &str,
        text: &str,
        norm: Option<crate::platform::integrity::Basis>,
    ) -> Policy {
        Policy(PolicyItem::Statement {
            section: section.to_string(),
            no,
            name: name.to_string(),
            text: text.to_string(),
            norm,
            printed: true,
        })
    }

    /// A fixed clause that the order does not print ([`Policy::statement`]): the rule of a former
    /// option that was not an element of the policy (a return setting, the source of a form's
    /// amounts). It keeps its number and text for the form and the explanations, and the order
    /// prints no clause for it, just as it printed none for the option.
    pub fn unprinted(mut self) -> Policy {
        if let PolicyItem::Statement { printed, .. } = &mut self.0 {
            *printed = false;
        }
        self
    }

    /// A policy record key that is not a policy form field: a list, a map, a nested structure, a
    /// value the form does not offer, or a key at the top level of the record
    /// ([`crate::platform::policy::PolicyKey`]). `policy.set` rejects a key that is neither an
    /// option nor a declared key.
    pub fn key(key: crate::platform::policy::PolicyKey) -> Policy {
        Policy(PolicyItem::Key(Box::new(key)))
    }
}

/// How [`Policy::typed`] declares an option of the form: a clause of the order or an option
/// without a number.
pub enum PolicyEntry {
    Numbered(Box<NumberedOption>),
    Plain(Box<FieldMeta>),
}

impl From<NumberedOption> for PolicyEntry {
    fn from(n: NumberedOption) -> Self {
        PolicyEntry::Numbered(Box::new(n))
    }
}

impl From<FieldMeta> for PolicyEntry {
    fn from(f: FieldMeta) -> Self {
        PolicyEntry::Plain(Box::new(f))
    }
}

/// How a typed section numbers its options ([`Policy::typed`]).
type ClausesFn = dyn Fn(Option<&str>, FieldMeta) -> PolicyEntry;

/// The stored object of a section read and written back by its typed reader.
pub type SectionRead = fn(
    Option<&serde_json::Map<String, serde_json::Value>>,
) -> Result<serde_json::Map<String, serde_json::Value>>;

/// A typed section as [`Policy::typed`] declares it.
struct TypedSection {
    key: &'static str,
    flat: bool,
    label: Option<&'static str>,
    options: Vec<(FieldMeta, OptionUse)>,
    clauses: Box<ClausesFn>,
    reader: SectionReader,
}

/// A typed section reader that the application keeps (`App::policy_readers`): `policy.set` checks a
/// policy with it, and the tests compare what `policy.get` returns with what the owner reads.
#[derive(Clone, Copy)]
pub struct SectionReader {
    /// The section key.
    pub key: &'static str,
    /// The options are top-level keys of the record.
    pub flat: bool,
    /// Reads the section from its stored object and writes it back as the owner reads it (the
    /// defaults of the metadata filled); the errors name the paths `policy.<key>.<name>`.
    pub read: SectionRead,
    /// Values that are no longer legal variants of its options: `policy.set` writes their legal
    /// code instead, with a warning (`PolicySection::RETIRED`).
    pub retired: &'static [crate::platform::policy::RetiredValue],
}

impl std::fmt::Debug for SectionReader {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "SectionReader({})", self.key)
    }
}

/// The section `T` read from its stored object and written back.
fn read_as<T: crate::platform::policy::PolicySection>(
    stored: Option<&serde_json::Map<String, serde_json::Value>>,
) -> Result<serde_json::Map<String, serde_json::Value>> {
    let t: T = crate::platform::policy::read_section(stored)?;
    Ok(crate::platform::policy::write_section(&t))
}

/// What [`ModuleBuilder::menu`] declares: one channel for sections, processors, the places of the
/// module's objects and the «Створити» actions of section workplaces.
pub struct Menu(MenuItem);

enum MenuItem {
    Section(SectionMeta),
    Processor(ProcessorMeta),
    Place(ItemRef, crate::meta::Placement),
    Action(crate::platform::meta::workspace::Action),
}

impl Menu {
    /// A section of the client: the engine registers the standard sections
    /// (`accounting::sections::standard_sections`); a module adds its own, ordered among them by
    /// `order`.
    pub fn section(s: SectionMeta) -> Menu {
        Menu(MenuItem::Section(s))
    }

    /// A processor (обробка) of a section: one with an RPC `method` that is not
    /// registered in the application is dropped by `build`.
    pub fn processor(p: ProcessorMeta) -> Menu {
        Menu(MenuItem::Processor(p))
    }

    /// Places a module object in a section; applied when the type declares no placement itself. A
    /// core object gives D05 (its place in a module's section is an attribute of the module's
    /// extension of it), another module's object D06.
    pub fn place(item: ItemRef, placement: crate::meta::Placement) -> Menu {
        Menu(MenuItem::Place(item, placement))
    }

    /// A «Створити» action of a section workplace: a new document of one of the module's types, or
    /// one of its processors or reports. Only the module's own object (a core object gives D05,
    /// another module's D06). The action grants no permission (section bricks come from the
    /// placements).
    pub fn action(a: crate::platform::meta::workspace::Action) -> Menu {
        Menu(MenuItem::Action(a))
    }
}

/// An object of the module a [`Menu::place`] places: a type by its marker, or a report.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ItemRef {
    kind: ItemKind,
    code: &'static str,
}

impl ItemRef {
    /// The catalog type or the document type of the marker `K`.
    pub fn of<K: crate::typed::Kind>() -> ItemRef {
        let kind = match K::TARGET {
            crate::typed::RefTarget::Catalog => ItemKind::Catalog,
            crate::typed::RefTarget::Document => ItemKind::Document,
        };
        ItemRef {
            kind,
            code: K::CODE,
        }
    }

    /// The report `code`.
    pub fn report(code: &'static str) -> ItemRef {
        ItemRef {
            kind: ItemKind::Report,
            code,
        }
    }
}

/// What is declared about a document type of the module ([`ModuleBuilder::document`]). The
/// type is registered already: the handle may be dropped.
pub struct DocDecl<'m> {
    pub(crate) app: &'m mut AppBuilder,
    code: String,
}

impl<'m> DocDecl<'m> {
    /// The code of the type.
    // surface: The code of the type
    pub fn code(&self) -> &str {
        &self.code
    }

    /// Sets the type's marker, its typed body, for the rule «тіло відповідає структурі»
    /// (`engine.body_matches_structure`: every stored document of the type is read with its
    /// structure). `K::CODE` must equal the type code (D02).
    // surface: The marker of the type
    pub fn typed<K: TypedDocument>(self) -> TypedDocDecl<'m, K> {
        if crate::platform::declare::verbs::marker::<K>(self.app, &self.code, "тип документа")
        {
            crate::platform::typed::bodies::register::<K>(self.app);
        }
        TypedDocDecl {
            app: self.app,
            _kind: PhantomData,
        }
    }

    /// A print form for this type only (for a form with several targets, use
    /// [`ModuleBuilder::print_form`]).
    // surface: A print form for this type only (for a form with several targets, use
    // [`ModuleBuilder::print_form`])
    pub fn print(self, f: impl PrintForm + 'static) -> Self {
        print_of(self.app, PrintTarget::Document(self.code.clone()), f);
        self
    }

    /// Places the type's journal in client section `section`, group «Документи», at `order`
    /// ([`place_own`]).
    // surface: the registration verb sets menu placement, not the metadata:
    // DocDecl/TypedDocDecl/CatDecl/TypedCatDecl/RepDecl::place (the metadata have no
    // section()/place())
    pub fn place(self, section: &str, order: u32) -> Self {
        place_own(self.app, ItemKind::Document, &self.code, section, order);
        self
    }

    /// Restricts the type: the bricks of its sections do not include it; only a brick named by a
    /// contribution to `engine::access::Grants` grants it (D13: some brick must).
    // surface: a restricted object is an attribute on the handle its registration returns (5
    // handles: DocDecl, TypedDocDecl, CatDecl, TypedCatDecl, RepDecl ::restricted). What the
    // registrations do not show is a contribution to the four extension points of permissions
    // (Specials, Bricks, RoleSeeds, Grants); there is no new verb
    pub fn restricted(self) -> Self {
        restrict(self.app, ItemKind::Document, &self.code);
        self
    }

    /// The type is a legal operation of the rule `rule` ([`push_legal_path`]).
    // surface: The type is a legal operation of the rule `rule` ([`push_legal_path`])
    pub fn legal_path(self, rule: &'static str) -> Self {
        push_legal_path(self.app, rule, &[&self.code]);
        self
    }

    /// [`DocDecl::legal_path`] of each rule of `rules`, in their order: a set the documents of a
    /// module share (`engine::settlements::register::RULES`, the deal of trade).
    // surface: [`DocDecl::legal_path`] of each rule of `rules`, in their order
    pub fn legal_paths(self, rules: &[&'static str]) -> Self {
        for rule in rules {
            push_legal_path(self.app, rule, &[&self.code]);
        }
        self
    }

    /// The type's rows are entry sides typed by hand at `place` (the core: «Ручна операція»,
    /// «Введення залишків»): `build` adds to its `related` the registers whose mirrors allow such a
    /// side, so that its movements are declared (`DocumentTypeMeta::moves`).
    // surface: The rows of the type type sides of entries at `place` (the core
    pub fn typed_side(self, place: crate::platform::integrity::Place) -> Self {
        self.app
            .typed_side_documents
            .push((self.code.clone(), place));
        self
    }

    /// Table `table` of the type, whose rows are themselves typed sides («Залишки по рахунках»,
    /// «Проводки»): the row fields of the mirror dimensions (`mirror::From::RowField`) become its
    /// columns.
    // surface: Table `table` of the type, whose rows are themselves typed sides («Залишки по
    // рахунках», «Проводки»)
    pub fn typed_side_rows(self, table: &'static str) -> Self {
        self.app
            .slot_mut::<TypedSideRows>()
            .0
            .push((self.code.clone(), table.to_string()));
        self
    }
}

/// What is declared about a typed document type of the module (`m.document(X).typed::<K>()`).
pub struct TypedDocDecl<'m, K: TypedDocument> {
    pub(crate) app: &'m mut AppBuilder,
    _kind: PhantomData<fn() -> K>,
}

impl<'m, K: TypedDocument> TypedDocDecl<'m, K> {
    /// The print form of this type alone.
    // surface: The print form of this type alone
    pub fn print(self, f: impl PrintForm + 'static) -> Self {
        print_of(self.app, PrintTarget::Document(K::CODE.to_string()), f);
        self
    }

    /// [`DocDecl::place`].
    // surface: the registration verb sets menu placement, not the metadata:
    // DocDecl/TypedDocDecl/CatDecl/TypedCatDecl/RepDecl::place (the metadata have no
    // section()/place())
    pub fn place(self, section: &str, order: u32) -> Self {
        place_own(self.app, ItemKind::Document, K::CODE, section, order);
        self
    }

    /// [`DocDecl::restricted`].
    // surface: a restricted object is an attribute on the handle its registration returns (5
    // handles: DocDecl, TypedDocDecl, CatDecl, TypedCatDecl, RepDecl ::restricted). What the
    // registrations do not show is a contribution to the four extension points of permissions
    // (Specials, Bricks, RoleSeeds, Grants); there is no new verb
    pub fn restricted(self) -> Self {
        restrict(self.app, ItemKind::Document, K::CODE);
        self
    }

    /// The type is a legal operation of the rule `rule` ([`push_legal_path`]).
    // surface: The type is a legal operation of the rule `rule` ([`push_legal_path`])
    pub fn legal_path(self, rule: &'static str) -> Self {
        push_legal_path(self.app, rule, &[K::CODE]);
        self
    }

    /// [`TypedDocDecl::legal_path`] of each rule of `rules`, in their order.
    // surface: [`TypedDocDecl::legal_path`] of each rule of `rules`, in their order
    pub fn legal_paths(self, rules: &[&'static str]) -> Self {
        for rule in rules {
            push_legal_path(self.app, rule, &[K::CODE]);
        }
        self
    }
}

/// What is declared about a catalog type of the module ([`ModuleBuilder::catalog`]).
pub struct CatDecl<'m> {
    app: &'m mut AppBuilder,
    code: String,
}

impl<'m> CatDecl<'m> {
    /// The code of the type.
    // surface: The code of the type
    pub fn code(&self) -> &str {
        &self.code
    }

    /// The marker of the type ([`TypedCatalog`]); `K::CODE` must be the code of the type (D02).
    // surface: The marker of the type ([`TypedCatalog`])
    pub fn typed<K: TypedCatalog>(self) -> TypedCatDecl<'m, K> {
        crate::platform::declare::verbs::marker::<K>(self.app, &self.code, "довідник");
        TypedCatDecl {
            app: self.app,
            _kind: PhantomData,
        }
    }

    /// The print form of this type alone.
    // surface: The print form of this type alone
    pub fn print(self, f: impl PrintForm + 'static) -> Self {
        print_of(self.app, PrintTarget::Catalog(self.code.clone()), f);
        self
    }

    /// Places the type in client section `section`, group «Довідники», at `order` ([`place_own`]).
    /// The main menu's «Довідники» lists every catalog type anyway.
    // surface: the registration verb sets menu placement, not the metadata:
    // DocDecl/TypedDocDecl/CatDecl/TypedCatDecl/RepDecl::place (the metadata have no
    // section()/place())
    pub fn place(self, section: &str, order: u32) -> Self {
        place_own(self.app, ItemKind::Catalog, &self.code, section, order);
        self
    }

    /// Restricts the type: the bricks of its sections, «Довідники» included, do not include it;
    /// only a brick named by a contribution grants it.
    // surface: a restricted object is an attribute on the handle its registration returns (5
    // handles: DocDecl, TypedDocDecl, CatDecl, TypedCatDecl, RepDecl ::restricted). What the
    // registrations do not show is a contribution to the four extension points of permissions
    // (Specials, Bricks, RoleSeeds, Grants); there is no new verb
    pub fn restricted(self) -> Self {
        restrict(self.app, ItemKind::Catalog, &self.code);
        self
    }

    /// Listing the type in «Довідники» (every catalog type is there) grants no permission through
    /// `catalogs_view` / `catalogs_work`. This is for cards with personal data (`employee`,
    /// `person`), whose permission comes from «Кадри» and «Зарплата» (`Placement::without_grant`
    /// for a listing that is not a placement of the type).
    pub(crate) fn unlisted(self) -> Self {
        self.app
            .slot_mut::<crate::platform::access::catalog::Marks>()
            .unlisted
            .insert(self.code.clone());
        self
    }

    /// The values the API shows for cards of this type (= `catalog_computed(code, f)`). Core only:
    /// a module gets it through a named core method on the handle
    /// (`engine::core_catalogs::AddressInResponses`), never through its own hook.
    pub(crate) fn computed(self, f: CatalogComputedFn) -> Self {
        self.app.catalog_computed.push((self.code.clone(), f));
        self
    }
}

/// What is declared about a typed catalog type of the module (`m.catalog(X).typed::<K>()`).
pub struct TypedCatDecl<'m, K: TypedCatalog> {
    pub(crate) app: &'m mut AppBuilder,
    _kind: PhantomData<fn() -> K>,
}

impl<'m, K: TypedCatalog> TypedCatDecl<'m, K> {
    /// The print form of this type alone.
    // surface: The print form of this type alone
    pub fn print(self, f: impl PrintForm + 'static) -> Self {
        print_of(self.app, PrintTarget::Catalog(K::CODE.to_string()), f);
        self
    }

    /// [`CatDecl::place`].
    // surface: the registration verb sets menu placement, not the metadata:
    // DocDecl/TypedDocDecl/CatDecl/TypedCatDecl/RepDecl::place (the metadata have no
    // section()/place())
    pub fn place(self, section: &str, order: u32) -> Self {
        place_own(self.app, ItemKind::Catalog, K::CODE, section, order);
        self
    }

    /// [`CatDecl::restricted`].
    // surface: a restricted object is an attribute on the handle its registration returns (5
    // handles: DocDecl, TypedDocDecl, CatDecl, TypedCatDecl, RepDecl ::restricted). What the
    // registrations do not show is a contribution to the four extension points of permissions
    // (Specials, Bricks, RoleSeeds, Grants); there is no new verb
    pub fn restricted(self) -> Self {
        restrict(self.app, ItemKind::Catalog, K::CODE);
        self
    }
}

/// What is declared about a register of the module ([`ModuleBuilder::register`]).
pub struct RegDecl<'m> {
    app: &'m mut AppBuilder,
    code: String,
}

impl<'m> RegDecl<'m> {
    /// Register code.
    // surface: The register code
    pub fn code(&self) -> &str {
        &self.code
    }

    /// The register's ledger mirror (template Т1) with its rules, one per compared resource, in
    /// order. The register side of «Ручна операція», «Введення залишків» and «Інша операція», the
    /// required subconto of its accounts and the month-end rule all follow from the declaration
    /// ([`crate::platform::integrity::mirror`]). The mirror must belong to this register (D05).
    // surface: The ledger mirror of the register (template Т1) with its rules, one per compared
    // resource, in their order
    pub fn mirror(self, m: crate::platform::integrity::Mirror) -> Self {
        if crate::platform::declare::verbs::mirror_of(self.app, &self.code, m.register) {
            for rule in m.rules() {
                push_rule(self.app, Box::new(rule));
            }
            push_mirror(self.app, m);
        }
        self
    }

    /// Declares the document types of any module with capability `cap` as legal operations of the
    /// rule `rule` of this register's mirror ([`legal_path_of`]): other modules' documents that
    /// move the register through one of the module's extension points, named by what they do. A
    /// rule that is not from this register's mirror gives D05.
    // surface: The document types of any module with capability `cap` are legal operations of the
    // rule `rule` of this register's mirror ([`legal_path_of`])
    pub fn legal_path_of(self, rule: &'static str, cap: impl Into<Capability>) -> Self {
        if crate::platform::declare::verbs::rule_of_mirror(self.app, &self.code, rule) {
            legal_path_of(self.app, rule, cap.into());
        }
        self
    }
}

/// What is declared about a report of the module ([`ModuleBuilder::report`]).
pub struct RepDecl<'m> {
    app: &'m mut AppBuilder,
    code: String,
}

impl<'m> RepDecl<'m> {
    /// Report code.
    // surface: The report code
    pub fn code(&self) -> &str {
        &self.code
    }

    /// The print form of this report alone.
    // surface: The print form of this report alone
    pub fn print(self, f: impl PrintForm + 'static) -> Self {
        print_of(self.app, PrintTarget::Report(self.code.clone()), f);
        self
    }

    /// Places the report in client section `section`, group «Звіти», at `order` ([`place_own`]).
    // surface: the registration verb sets menu placement, not the metadata:
    // DocDecl/TypedDocDecl/CatDecl/TypedCatDecl/RepDecl::place (the metadata have no
    // section()/place())
    pub fn place(self, section: &str, order: u32) -> Self {
        place_own(self.app, ItemKind::Report, &self.code, section, order);
        self
    }

    /// Restricts the report: the bricks of its sections do not include it; only a brick named by a
    /// contribution grants it (general ledger reports: `gl_reports`).
    // surface: a restricted object is an attribute on the handle its registration returns (5
    // handles: DocDecl, TypedDocDecl, CatDecl, TypedCatDecl, RepDecl ::restricted). What the
    // registrations do not show is a contribution to the four extension points of permissions
    // (Specials, Bricks, RoleSeeds, Grants); there is no new verb
    pub fn restricted(self) -> Self {
        restrict(self.app, ItemKind::Report, &self.code);
        self
    }

    /// Access for a report that opens only by drill-down (`drill_only`): it has no separate
    /// permission in the catalog, and running it requires `a` instead (a document's movements
    /// require `READ` on the document). On a report without `drill_only` it gives D05.
    // surface: RepDecl::drill_access: a report's drill-down access is an attribute on its verb's
    // handle, like `restricted`; no new verb
    pub fn drill_access(self, a: crate::usecase::Access) -> Self {
        let module = self.app.current_module.clone();
        self.app
            .slot_mut::<crate::platform::api::access::DrillAccess>()
            .0
            .insert(self.code.clone(), (module, a));
        self
    }
}

/// What is declared about a rule of the module ([`ModuleBuilder::rule`]).
pub struct RuleDecl<'m> {
    app: &'m mut AppBuilder,
    code: String,
}

impl<'m> RuleDecl<'m> {
    /// The rule code.
    // surface: The rule code
    pub fn code(&self) -> &str {
        &self.code
    }

    /// The document types with the capability `cap`, of any module, are legal operations of the
    /// rule ([`legal_path_of`]).
    // surface: The document types with the capability `cap`, of any module, are legal operations of
    // the rule ([`legal_path_of`])
    pub fn legal_path_of(self, cap: impl Into<Capability>) -> Self {
        legal_path_of(self.app, &self.code, cap.into());
        self
    }
}

/// Registers `f` as the print form of the single target `target` (a handle's `.print(f)`); a form
/// with other targets is a D05 finding.
fn print_of(app: &mut AppBuilder, target: PrintTarget, f: impl PrintForm + 'static) {
    let meta = f.meta();
    if crate::platform::declare::verbs::single_target(app, &meta, &target) {
        app.print_form(f);
    }
}

#[cfg(test)]
mod tests {
    use super::past_epoch;

    #[test]
    fn a_seeder_of_a_past_epoch_is_refused() {
        let now = store::FORMAT_EPOCH;
        // A seeder of a new database, in the current epoch.
        assert_eq!(past_epoch("engine.catalogs", None), None);
        assert_eq!(past_epoch("engine.rows", Some(now)), None);
        assert_eq!(past_epoch(&format!("payroll.kinds_e{now}_001"), None), None);
        // Declared or named after an earlier epoch.
        let declared = past_epoch("engine.rows", Some(now - 1)).expect("refused");
        assert!(
            declared.contains(&format!("епохи e{}", now - 1)),
            "{declared}"
        );
        assert!(past_epoch(&format!("payroll.accrual_kinds_e{}_002", now - 1), None).is_some());
        assert!(past_epoch(&format!("vat.kinds_e{}", now - 1), None).is_some());
        // A newer epoch is not of this program either.
        assert!(past_epoch("engine.rows", Some(now + 1)).is_some());
    }
}
