//! The builder of the application: [`AppBuilder`] collects the registrations of the modules and
//! `build` checks and resolves them into an [`App`].

use super::*;
use crate::platform::acting::Scoped;
use crate::platform::manifest::ModuleId;

/// See [`AppBuilder::negative_floor`]: `(ctx, org, control dimensions by name)` → the lowest
/// allowed balance of the key, scaled like the control resource.
pub type NegativeFloor = fn(
    &crate::ctx::ReadCtx<'_>,
    &kernel::Id,
    &serde_json::Map<String, serde_json::Value>,
) -> Result<i64>;

/// See [`AppBuilder::negative_scope`]: `(ctx, org, control dimensions by name)` → whether the
/// policy flag that allows negative balances of the register lifts the control on this key.
pub type NegativeScope = fn(
    &crate::ctx::ReadCtx<'_>,
    &kernel::Id,
    &serde_json::Map<String, serde_json::Value>,
) -> Result<bool>;

/// Collects registrations from modules.
#[derive(Default)]
pub struct AppBuilder {
    pub(crate) current_module: String,
    pub(crate) modules: Vec<ModuleInfo>,
    /// Codes of the platform-level crates ([`AppBuilder::add_platform_module`]), in registration
    /// order.
    pub(crate) platform_modules: Vec<String>,
    /// The crate of each registered module (`Module::type_path`), for the module boundaries of
    /// the typed references (`engine::typed::checks`).
    pub(crate) module_crates: HashMap<String, &'static str>,
    pub(crate) migrations: Vec<Migration>,
    /// The declared tables ([`crate::platform::storage`]), in registration order.
    pub(crate) tables: Vec<crate::platform::storage::DeclaredTable>,
    /// The declarations of the derived data ([`crate::platform::storage::tiers`]), in
    /// registration order.
    pub(crate) derived: Vec<crate::platform::storage::DeclaredDerived>,
    /// [`App::document_marks`].
    pub(crate) document_marks: Vec<&'static crate::platform::marks::DocMark>,
    /// The dated tables of the modules: `(table, module)`.
    pub(crate) dated_tables: Vec<(crate::platform::storage::DatedTable, String)>,
    /// Data classes of the fields that extensions add to classified cards
    /// ([`AppBuilder::card_field_classes`]).
    pub(crate) card_field_classes: Vec<super::CardFieldClass>,
    pub(crate) seeders: Vec<Seeder>,
    pub(crate) catalogs: IndexMap<String, CatalogEntry>,
    pub(crate) documents: IndexMap<String, DocEntry>,
    pub(crate) registers: IndexMap<String, RegisterDef>,
    pub(crate) info_registers: IndexMap<String, InfoRegisterDef>,
    /// The forms `register:<code>` of the information registers, made by `resolve_choice`.
    pub(crate) register_forms: IndexMap<String, Vec<FieldMeta>>,
    pub(crate) calculators: Vec<Arc<dyn Calculator>>,
    /// Module that registered each calculator (same index as `calculators`).
    pub(crate) calculator_modules: Vec<String>,
    pub(crate) closing_steps: Vec<Arc<dyn ClosingStep>>,
    pub(crate) invariants: Vec<(Arc<dyn Invariant>, String)>,
    /// Document types declared as legal operations of a rule by the module that owns them
    /// ([`AppBuilder::legal_path`]): `(rule, doc types, module)`.
    pub(crate) legal_paths: Vec<(String, Vec<String>, String)>,
    /// The legal operations of a rule named by a capability of the documents
    /// ([`AppBuilder::legal_path_of`]): `(rule, capability, module)`, resolved by `build`.
    pub(crate) legal_path_caps: Vec<(String, crate::meta::capabilities::Capability, String)>,
    /// The ledger mirrors of the registers ([`AppBuilder::mirror`]), in declaration order.
    pub(crate) mirrors: Vec<crate::platform::integrity::Mirror>,
    /// Document types whose rows are sides of entries typed in by hand
    /// ([`AppBuilder::typed_side_document`]).
    pub(crate) typed_side_documents: Vec<(String, crate::platform::integrity::Place)>,
    /// Form A keys of document headers, from `#[field(key)]` (`resolve_keys`).
    pub(crate) doc_header_keys: Vec<store::keys::DocHeaderKey>,
    /// Form A keys of card data, from `#[field(key)]` (`resolve_keys`).
    pub(crate) card_field_keys: Vec<store::keys::CardFieldKey>,
    /// Registers that follow another one ([`super::ModuleBuilder::moves_with`]), as
    /// `(lead, follower)`: a type that moves the lead also moves the follower.
    pub(crate) register_followers: Vec<(String, String)>,
    /// The standard chart the declarations of the mirrors are checked against.
    pub(crate) standard_chart: Option<fn() -> Vec<crate::platform::ledger::accounts::Account>>,
    pub(crate) negative_floors: IndexMap<String, NegativeFloor>,
    pub(crate) negative_scopes: IndexMap<String, NegativeScope>,
    pub(crate) reports: IndexMap<String, ReportEntry>,
    pub(crate) print_forms: IndexMap<String, PrintFormEntry>,
    pub(crate) rpc: rpc_kit::Registry<crate::usecase::Engine>,
    pub(crate) subconto_kinds: IndexMap<String, SubcontoKind>,
    pub(crate) closing_step_modules: Vec<String>,
    pub(crate) sections: IndexMap<String, SectionMeta>,
    pub(crate) processors: IndexMap<String, ProcessorMeta>,
    pub(crate) default_placements: Vec<(ItemKind, String, crate::meta::Placement)>,
    pub(crate) setup_steps: Vec<Arc<dyn SetupStep>>,
    /// `(code, module)` of every `org.create` step, in registration order (D03).
    pub(crate) setup_step_modules: Vec<(String, String)>,
    pub(crate) policy_options: Vec<PolicyOption>,
    /// Sections of the order on the accounting policy ([`AppBuilder::policy_section`]).
    pub(crate) policy_sections: Vec<PolicyOrderSection>,
    /// Fixed clauses of the order ([`AppBuilder::policy_statement`]).
    pub(crate) policy_statements: Vec<PolicyStatement>,
    /// Keys of the policy record that are not fields of the form (`Policy::key`).
    pub(crate) policy_keys: Vec<crate::platform::policy::PolicyKey>,
    /// Readers of the typed policy sections (`Policy::typed`).
    pub(crate) policy_readers: Vec<super::module::SectionReader>,
    pub(crate) catalog_warnings: Vec<(String, CatalogWarningFn)>,
    pub(crate) document_warnings: Vec<(String, DocumentWarningFn)>,
    pub(crate) catalog_before_save: Vec<(String, CatalogBeforeSaveFn)>,
    pub(crate) catalog_placements: Vec<(String, crate::meta::Placement)>,
    /// Catalog card commands that another module adds through an extension
    /// ([`crate::extension::ExtDecl::command`], e.g. «Створити бак» on the shared vehicle card).
    pub(crate) catalog_commands: Vec<(String, crate::meta::CommandMeta)>,
    pub(crate) catalog_validate: Vec<(String, CatalogValidateFn)>,
    pub(crate) catalog_field_states: Vec<(String, CatalogFieldStatesFn)>,
    pub(crate) catalog_computed: Vec<(String, CatalogComputedFn)>,
    pub(crate) catalog_extensions: Vec<PendingExtension>,
    pub(crate) choice_predicates: IndexMap<String, ChoicePredicate>,
    /// The module of each predicate a module contributed: its function runs as that module.
    pub(crate) choice_predicate_modules: HashMap<String, ModuleId>,
    pub(super) choice_predicate_values: PredicateValueLabels,
    pub(crate) field_choices: Vec<FieldChoice>,
    pub(crate) extensions: Extensions,
    pub(crate) hooks: PlatformHooks,
    /// Manifests of the modules, in registration order ([`Module::manifest`]).
    pub(crate) manifests: Vec<crate::platform::manifest::Manifest>,
    /// Module that registered each register / information register (`meta.registers`).
    pub(crate) register_modules: IndexMap<String, String>,
    pub(crate) info_register_modules: IndexMap<String, String>,
    pub(crate) today: Option<NaiveDate>,
    pub(crate) now: Option<DateTime<Utc>>,
    pub(crate) db_path: Option<String>,
    pub(crate) version: Option<String>,
    pub(crate) server_build: Option<String>,
    /// The packs of reference data of the installation ([`AppBuilder::reference_packs`]).
    pub(crate) reference_packs: Option<Arc<crate::platform::reference::PackStore>>,
    pub(crate) errors: Vec<String>,
}

/// A check-digit check of a field value ([`AppBuilder::field_check`]): `Some(notice)` of a
/// catalogue of notices when the value fails it; the platform puts it on the path of the field.
pub type FieldCheckFn = fn(&str) -> Option<crate::notice::Notice>;

/// A rule about the order of closing steps ([`AppBuilder::closing_order_rule`]): takes
/// `(code, order, posts_to)` of every registered step and returns the violation messages.
pub type ClosingOrderRule = fn(&[(&str, u32, &[String])]) -> Vec<String>;

/// Adds derived fields to an organization's profile ([`AppBuilder::org_profile_hook`]): receives
/// the `organization` item and the profile data gathered so far.
pub type OrgProfileHook = Arc<
    dyn Fn(
            &crate::ctx::ReadCtx<'_>,
            &crate::catalog::CatalogItem,
            &mut serde_json::Map<String, Value>,
        ) -> Result<()>
        + Send
        + Sync,
>;

/// An organization's profile on a date, which applicability reads
/// ([`CoreBuilder::profile_on_hook`]). The accounting core provides it
/// (`engine::tax_profile::profile_on`), and the platform reads it through
/// [`crate::ReadCtx::profile_facts`]. `None` if there is no such organization.
///
/// [`CoreBuilder::profile_on_hook`]: crate::app::CoreBuilder::profile_on_hook
pub type ProfileOnHook = Arc<
    dyn Fn(
            &crate::ctx::ReadCtx<'_>,
            &kernel::Id,
            chrono::NaiveDate,
        ) -> Result<Option<Box<dyn crate::platform::meta::sections::ProfileFacts>>>
        + Send
        + Sync,
>;

/// A step of [`AppBuilder::build`] supplied by the layer above ([`AppBuilder::build_step`]). It
/// sees everything every module registered, may complete the metadata (the values of an open
/// enumeration in field conditions) and reports configuration errors.
pub type BuildStep = fn(&mut AppBuilder, &mut Vec<String>);

/// Registries through which the layer above (the accounting core) and the modules supply what the
/// platform must not know itself: parameter descriptions, check-digit checks of fields, closing
/// order rules, an organization's profile and the groups of the change journal.
#[derive(Default, Clone)]
pub(crate) struct PlatformHooks {
    pub norm_defs: Vec<crate::platform::ledger::norms::NormDef>,
    /// The module that declared each of [`PlatformHooks::norm_defs`], in the same order.
    pub norm_owners: Vec<String>,
    pub norm_def_families: Vec<super::NormFamily>,
    /// The module that contributed each of [`PlatformHooks::norm_def_families`].
    pub norm_family_owners: Vec<String>,
    /// The data files of the built-in versions with the module that gave each
    /// ([`crate::ModuleBuilder::norm_data`]).
    pub norm_data: Vec<(crate::platform::ledger::norm_data::NormData, String)>,
    /// The built-in versions of every data file, checked by `build`
    /// ([`crate::platform::ledger::norm_data::settle`]).
    pub norm_builtin: Vec<crate::platform::ledger::norm_data::BuiltinVersion>,
    /// The sets of reference data the modules declare with the module of each
    /// (`ModuleBuilder::reference_sets`).
    pub reference_sets: Vec<(crate::platform::reference::ReferenceSetDef, String)>,
    /// The program settings that modules declare (`ModuleBuilder::settings`).
    pub setting_defs: Vec<crate::platform::settings::SettingDef>,
    /// The module that declared each of [`PlatformHooks::setting_defs`], in the same order.
    pub setting_owners: Vec<String>,
    pub field_checks: IndexMap<crate::meta::FieldSemantic, FieldCheckFn>,
    pub closing_order_rules: Vec<ClosingOrderRule>,
    /// The system document the closing steps write on behalf of
    /// ([`AppBuilder::closing_recorder`]).
    pub closing_recorder: Option<String>,
    pub org_profile_hooks: Vec<OrgProfileHook>,
    /// The fields of card types of other layers the modules made derived
    /// ([`crate::ModuleBuilder::derive_field`]).
    pub derive_fields: Vec<crate::platform::meta::derived::DeriveField>,
    /// An organization's profile on a date ([`ProfileOnHook`]).
    pub profile_on_hook: Option<ProfileOnHook>,
    /// `(method prefix, group)` pairs of the change journal; the longest matching prefix wins.
    pub audit_kinds: Vec<(String, crate::audit::AuditKind)>,
    /// The methods that upload files: what of their params the journal keeps
    /// (`Command::AUDIT_FILES`).
    pub audit_files: Vec<crate::platform::audit::redact::FileParams>,
    /// The modules' long writes, keyed by method (`ModuleBuilder::job`).
    pub jobs: IndexMap<String, Arc<dyn crate::platform::steps::Runner>>,
    /// The methods that print a document (`{id, form?}`) and a catalog item (`{type, id, form?}`).
    /// The print crate provides them (its contribution to the extension point `PrintMethods`), and
    /// the types' standard `PRINT` command calls them.
    pub print_methods: Option<(String, String)>,
    /// What the layer above resolves and checks once every module has registered
    /// ([`AppBuilder::build_step`]). These steps run in registration order, before the platform
    /// resolves the metadata.
    pub build_steps: Vec<BuildStep>,
    /// The milestones of the closing the layer above defines ([`AppBuilder::closing_milestone`]).
    pub closing_milestones: Vec<&'static str>,
    /// The demo data module's methods that `system.reset {seedDemo}` calls: the seeder
    /// (`{template?, year?}`) and the template list (`[{code, available}]`). That module provides
    /// them (its contribution to the extension point `DemoMethods`).
    pub demo_methods: Option<super::DemoSeeder>,
    /// The rule that gives a document's currency ([`AppBuilder::document_currency`]).
    pub document_currency: Option<DocumentCurrencyFn>,
    /// Whether the analytics of an account is derived from its subconto
    /// ([`super::CoreBuilder::derived_analytics`]).
    pub derived_analytics: Option<DerivedAnalyticsFn>,
}

/// The core's unique key on field `field` of one of the catalogs `types` (`tables::CARD_KEYS`). Its
/// index is the field's only index: a search key on the field would be a second index on the same
/// expression.
fn core_card_key_over(field: &str, types: &[&str]) -> Option<&'static store::keys::CardKey> {
    crate::platform::storage::tables::CARD_KEYS
        .iter()
        .find(|k| k.field == field && types.contains(&k.ty))
}

impl AppBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    /// The classes of the fields the extension of `module` adds to the classified card
    /// `catalog` (registered by `Of<K>::lower`).
    pub(crate) fn card_field_classes(
        &mut self,
        catalog: &'static str,
        module: &str,
        classes: Vec<(&'static str, crate::typed::DataClass)>,
    ) {
        for (key, class) in classes {
            self.card_field_classes.push(super::CardFieldClass {
                catalog,
                module: module.to_string(),
                key,
                class,
            });
        }
    }

    /// Registers a module (calls its `register`).
    pub fn module(mut self, module: impl Module) -> Self {
        self.add_module(&module);
        self
    }

    /// Registers a module passed by reference: takes its code and label from the manifest, then
    /// runs its `register` with a [`ModuleBuilder`] for that code.
    pub fn add_module(&mut self, module: &dyn Module) -> &mut Self {
        if let Some(id) = self.enter_module(module) {
            let previous = std::mem::replace(&mut self.current_module, id.as_str().to_string());
            module.register(&mut ModuleBuilder::new(self, id));
            self.current_module = previous;
        }
        self
    }

    /// Registers a platform-level crate: runs its `register` with a [`ModuleBuilder`], then its
    /// [`PlatformModule::register_core`] with a [`CoreBuilder`], both as that module, so the print
    /// forms and extension points it declares are attributed to it. The application lists it among
    /// [`App::platform_modules`].
    pub fn add_platform_module(&mut self, module: &dyn PlatformModule) -> &mut Self {
        if let Some(id) = self.enter_module(module) {
            self.platform_modules.push(id.as_str().to_string());
            let previous = std::mem::replace(&mut self.current_module, id.as_str().to_string());
            module.register(&mut ModuleBuilder::new(self, id));
            module.register_core(&mut CoreBuilder::new(self, id));
            self.current_module = previous;
        }
        self
    }

    /// [`AppBuilder::add_platform_module`] by value, in a chain.
    pub fn platform(mut self, module: impl PlatformModule) -> Self {
        self.add_platform_module(&module);
        self
    }

    /// Records a module's info, manifest and crate before it registers. Returns `None` (and adds a
    /// `build` error) if a module with the same code is already registered.
    fn enter_module(&mut self, module: &dyn Module) -> Option<ModuleId> {
        let manifest = module.manifest();
        let code = manifest.code;
        if crate::platform::analytics::codes::RESERVED_MODULE_CODES.contains(&code) {
            self.errors.push(format!(
                "D02 [{code}] код модуля «{code}» зарезервовано: user.* — види аналітики користувача, core — ядро"
            ));
            return None;
        }
        if self.modules.iter().any(|m| m.code == code) {
            self.errors
                .push(format!("D02 [{code}] модуль «{code}» зареєстровано двічі"));
            return None;
        }
        self.modules.push(ModuleInfo {
            code: code.to_string(),
            label: manifest.label.to_string(),
            report_group: crate::platform::manifest::report_group_of(&manifest),
        });
        let id = manifest.id();
        self.manifests.push(manifest);
        self.module_crates.insert(
            code.to_string(),
            crate::typed::origin::crate_of(module.type_path()),
        );
        Some(id)
    }

    /// Code of the module currently registering (empty outside `Module::register`).
    pub(crate) fn current_module(&self) -> &str {
        &self.current_module
    }

    /// The module that objects registered now run as ([`Scoped`], the guard of module tables), if
    /// it is a module of the build. `None` for the core, a platform crate (`print` and `regforms`
    /// run as the platform; `regforms` enters its own tables itself) and the composition root.
    pub(crate) fn registering_module(&self) -> Option<ModuleId> {
        let id = self.current_id();
        (id != ModuleId::NONE && !crate::platform::declare::CORE_MODULES.contains(&id.as_str()))
            .then_some(id)
    }

    /// Fixes "today" (tests, demos). By default the business date in Kyiv is used.
    pub fn today(mut self, date: NaiveDate) -> Self {
        self.today = Some(date);
        self
    }

    /// Fixes the clock for the timestamps shown to the user (a month closing run, «Виконано …» in
    /// the closing journal), for output that must be byte-for-byte identical between runs
    /// (`ledgerd print-samples`). By default the current moment is used.
    pub fn now(mut self, moment: DateTime<Utc>) -> Self {
        self.now = Some(moment);
        self
    }

    /// The reference data packs the application applies to its databases. The server passes the
    /// store built from the places it searches; without a store the application takes
    /// [`crate::platform::reference::PackStore::fallback`] (the test pack in a test build, none
    /// otherwise).
    pub fn reference_packs(mut self, store: Arc<crate::platform::reference::PackStore>) -> Self {
        self.reference_packs = Some(store);
        self
    }

    /// Database path reported by `system.info.get`.
    pub fn db_path(mut self, path: impl Into<String>) -> Self {
        self.db_path = Some(path.into());
        self
    }

    /// Version reported by `system.info.get` and `/health` (defaults to the engine crate version).
    pub fn version(mut self, version: impl Into<String>) -> Self {
        self.version = Some(version.into());
        self
    }

    /// The server build that `changes.since` reports (`build`, as in `/health`). The server passes
    /// its own (`server::BUILD`), so a client notices a restarted or updated server without a
    /// socket. Defaults to the version. It is part of the revision ([`App::revision`]): a database
    /// from another build is not current, and opening it rebuilds every derived declaration.
    pub fn server_build(&mut self, build: impl Into<String>) -> &mut Self {
        self.server_build = Some(build.into());
        self
    }

    /// The module of the document type or catalog `code` (they share one code space), used in the
    /// error about a code registered twice.
    pub(super) fn object_module(&self, code: &str) -> Option<&str> {
        match (self.documents.get(code), self.catalogs.get(code)) {
            (Some(e), _) => Some(e.meta.module.as_str()),
            (None, Some(e)) => Some(e.meta.module.as_str()),
            (None, None) => None,
        }
    }

    /// A `build` step that runs once every module has registered ([`BuildStep`]). The accounting
    /// core checks there what spans modules (a valued register and the provider of its valuation)
    /// and completes the metadata of open enumerations.
    pub(crate) fn build_step(&mut self, step: BuildStep) -> &mut Self {
        self.hooks.build_steps.push(step);
        self
    }

    /// Adds warnings to the items of a catalog type that another module or the core registered (the
    /// item is saved and the API returns `warnings`). Example: the statements warn when
    /// `organization.reportingFramework` is simpler than the enterprise category they computed
    /// (ст. 11 Закону № 996-XIV).
    pub(crate) fn catalog_warnings<F>(&mut self, catalog_type: &str, hook: F) -> &mut Self
    where
        F: Fn(
                &crate::ctx::ReadCtx<'_>,
                &crate::catalog::CatalogItem,
            ) -> Result<Vec<crate::error::FieldError>>
            + Send
            + Sync
            + 'static,
    {
        self.catalog_warnings
            .push((catalog_type.to_string(), Arc::new(hook)));
        self
    }

    /// Adds warnings to the documents of a type that another module or the core registered (the
    /// document is saved and posted, and the API returns `warnings`). Example: the single tax
    /// module warns on a money receipt that income exceeds the group limit (п. 291.4, 293.4 ПКУ). A
    /// `doc_type` of `"*"` means every document type; the hook then selects the documents itself
    /// (by a capability, `crate::caps`).
    pub(crate) fn document_warnings<F>(&mut self, doc_type: &str, hook: F) -> &mut Self
    where
        F: Fn(
                &dyn crate::posting::BoundedReads,
                &crate::document::Document,
            ) -> Result<Vec<crate::error::FieldError>>
            + Send
            + Sync
            + 'static,
    {
        self.document_warnings
            .push((doc_type.to_string(), Arc::new(hook)));
        self
    }

    /// Normalizes items of a catalog type that another module or the core registered, before they
    /// are checked (after the type's own `before_save`), e.g. to set the default of a field the
    /// module added with [`Self::catalog_extension`].
    pub(crate) fn catalog_before_save<F>(&mut self, catalog_type: &str, hook: F) -> &mut Self
    where
        F: Fn(&crate::ctx::ReadCtx<'_>, &mut crate::catalog::CatalogItem) -> Result<()>
            + Send
            + Sync
            + 'static,
    {
        self.catalog_before_save
            .push((catalog_type.to_string(), Arc::new(hook)));
        self
    }

    /// Places a catalog type registered by another module or by the core in a section of this
    /// module too (e.g. the shared «Транспортні засоби» in «Місцеві податки»).
    pub(crate) fn catalog_placement(
        &mut self,
        catalog_type: &str,
        placement: crate::meta::Placement,
    ) -> &mut Self {
        self.catalog_placements
            .push((catalog_type.to_string(), placement));
        self
    }

    /// This module's rules for items of a catalog type that another module or the core registered,
    /// e.g. payroll rules on the core card `employee` for the fields mod-payroll added with
    /// [`Self::catalog_extension`]. They work like the type's own
    /// [`crate::catalog::CatalogType::validate`]: they run on save only, right after the type's own
    /// rules, with the generic card checks (on the card without the values those checks reject).
    /// Their `Error::Validation` messages join the type's (all fields at once, in registration
    /// order, one message per field, as for the type's own); any other error aborts the save.
    /// Unlike the `validate` of a [`CatalogExtension`], they do not run when an item is read.
    pub(crate) fn catalog_validate<F>(&mut self, catalog_type: &str, hook: F) -> &mut Self
    where
        F: Fn(&crate::ctx::ReadCtx<'_>, &crate::catalog::CatalogItem) -> Result<()>
            + Send
            + Sync
            + 'static,
    {
        self.catalog_validate
            .push((catalog_type.to_string(), Arc::new(hook)));
        self
    }

    /// Field states that depend on the module's data, for cards of a catalog type that another
    /// module or the core registered (`fieldStates` of `catalog.get`). They are merged after the
    /// type's own [`crate::catalog::CatalogType::field_states`]: e.g. mod-assets makes the account
    /// on the core card `fixed_asset` read-only once the asset is in use. The module enforces them
    /// in its rules ([`Self::catalog_validate`]).
    pub(crate) fn catalog_field_states<F>(&mut self, catalog_type: &str, hook: F) -> &mut Self
    where
        F: Fn(
                &crate::ctx::ReadCtx<'_>,
                &crate::catalog::CatalogItem,
            ) -> Result<Vec<(String, crate::field_states::FieldState)>>
            + Send
            + Sync
            + 'static,
    {
        self.catalog_field_states
            .push((catalog_type.to_string(), Arc::new(hook)));
        self
    }

    /// Computed fields of items of a catalog type that another module or the core registered: the
    /// API returns these values (`catalog.get`, `catalog.list`, the result of `catalog.save`)
    /// instead of the stored ones, e.g. the tax status of `organization` as of today, from its
    /// dated history. The stored item does not change, and a version of the item
    /// (`catalog.version.get`) is returned as stored. The layer that computes a field makes it
    /// read-only ([`Self::catalog_field_states`]) and preserves it on save
    /// ([`Self::catalog_before_save`]). Hooks run in registration order.
    pub(crate) fn catalog_computed<F>(&mut self, catalog_type: &str, hook: F) -> &mut Self
    where
        F: Fn(
                &crate::ctx::ReadCtx<'_>,
                &crate::catalog::CatalogItem,
                &mut serde_json::Map<String, Value>,
            ) -> Result<()>
            + Send
            + Sync
            + 'static,
    {
        self.catalog_computed
            .push((catalog_type.to_string(), Arc::new(hook)));
        self
    }

    /// The applicability condition from the manifest of `module` ([`crate::Manifest::applies`]);
    /// `None` if the module applies to every organization or does not exist.
    pub(crate) fn module_condition(
        &self,
        module: &str,
    ) -> Option<crate::platform::meta::sections::Visibility> {
        let m = self.manifests.iter().find(|m| m.code == module)?;
        match m.applies.as_slice() {
            [] => None,
            [(one, _)] => Some(one.clone()),
            many => Some(crate::platform::meta::sections::Visibility::all(
                many.iter().map(|(v, _)| v.clone()),
            )),
        }
    }

    pub(crate) fn push_catalog_extension(
        &mut self,
        catalog_type: &str,
        anchor: Option<FieldAnchor>,
        mut ext: CatalogExtension,
    ) -> &mut Self {
        declare::catalog_extension(self, catalog_type, &ext);
        if ext.module.is_empty() {
            ext.module = self.current_module.clone();
        }
        self.catalog_extensions.push(PendingExtension {
            catalog_type: catalog_type.to_string(),
            anchor,
            ext,
        });
        self
    }

    /// Registers a print form. Its targets must be registered document types / reports (checked by
    /// `build`).
    pub(crate) fn print_form(&mut self, form: impl PrintForm + 'static) -> &mut Self {
        let form: Arc<dyn PrintForm> = Arc::new(form);
        let form: Arc<dyn PrintForm> = match self.registering_module() {
            Some(m) => Arc::new(Scoped::new(m, form)),
            None => form,
        };
        let mut meta = form.meta();
        declare::print_form(self, &meta);
        if meta.module.is_empty() {
            meta.module = self.current_module.clone();
        }
        if let Some(first) = self.print_forms.get(&meta.code) {
            let text = declare::d02_unique::twice(
                &self.current_module,
                "друковану форму",
                &meta.code,
                Some(&first.meta.module),
            );
            self.errors.push(text);
            return self;
        }
        if meta.targets.is_empty() && meta.derived_targets.is_none() {
            self.errors
                .push(format!("print form `{}` has no targets", meta.code));
            return self;
        }
        self.print_forms
            .insert(meta.code.clone(), PrintFormEntry { form, meta });
        self
    }

    /// Fills `printForms` / `printable` of document types and reports from the print forms.
    fn resolve_print_forms(&mut self, errors: &mut Vec<String>) {
        for (code, entry) in &self.print_forms {
            for t in &entry.meta.targets {
                match t {
                    PrintTarget::Document(d) => {
                        if !self.documents.contains_key(d) {
                            errors.push(format!(
                                "print form `{code}`: document type `{d}` is not registered"
                            ));
                        }
                    }
                    PrintTarget::Report(r) => {
                        if !self.reports.contains_key(r) {
                            errors.push(format!(
                                "print form `{code}`: report `{r}` is not registered"
                            ));
                        }
                    }
                    // A form of a catalog that is not registered would never be offered
                    // (`print.catalogItem`), as a form of a missing document type.
                    PrintTarget::Catalog(c) => {
                        if !self.catalogs.contains_key(c) {
                            errors.push(format!(
                                "print form `{code}`: catalog type `{c}` is not registered"
                            ));
                        }
                    }
                    PrintTarget::AnyDocument | PrintTarget::AnyReport => {}
                }
            }
        }
        let metas: Vec<PrintFormMeta> = self.print_forms.values().map(|e| e.meta.clone()).collect();
        for (code, entry) in self.documents.iter_mut() {
            entry.meta.print_forms = crate::platform::print::forms_for(metas.iter(), |f| {
                crate::platform::print::document_applicability(f, code)
            });
            entry.meta.printable = !entry.meta.print_forms.is_empty();
        }
        for (code, entry) in self.reports.iter_mut() {
            entry.meta.print_forms = crate::platform::print::forms_for(metas.iter(), |f| {
                crate::platform::print::report_applicability(f, code)
            });
        }
    }

    /// Registers a method for the module being registered: a use case ([`AppBuilder::usecase`]), a
    /// method whose name is built at run time ([`crate::usecase::method_at_run_time`]) or a raw
    /// core method (`CoreBuilder::rpc`). A name that is already taken (D02) or malformed
    /// ([`rpc_kit::name_problem`]) fails `build`; the first method registered under a name stays.
    pub(crate) fn rpc_usecase(&mut self, method: RpcMethod) -> &mut Self {
        let module = self.current_module.clone();
        let method = method.with_info(|info| info.ext.module = module);
        // Only the core may hold the writer for long, from a closed list of classes. The seal
        // (`engine-seal`: `long_hold_in_module`) closes their names but not their values: the
        // classes of the engine's public methods are constants a module can copy
        // (`<JobStep as Command>::HOLD`). Every one of them goes through the class a method is
        // registered with, so a module's long class is rejected here, whatever its source.
        if self.registering_module().is_some()
            && let crate::usecase::Hold::Long(_) = method.ext().hold
        {
            self.errors.push(format!(
                "модуль «{}»: метод «{}» тримає записувача довгим класом {} — довгі класи (місяць закриття, налаштування організації, частина демо-даних) називає лише ядро; довга робота модуля — задача кроками (`Job` з `Hold::Step`), M6 §8.1",
                self.current_module,
                method.name(),
                method.ext().hold.code(),
            ));
        }
        if let Err(rejected) = self.rpc.insert(method) {
            let text = match &rejected.finding {
                rpc_kit::Finding::Twice { name } => declare::d02_unique::twice(
                    &self.current_module,
                    "метод",
                    name,
                    self.rpc.get(name).map(|first| first.ext().module.as_str()),
                ),
                rpc_kit::Finding::BadName { .. } => {
                    format!("модуль «{}»: {}", self.current_module, rejected.finding)
                }
            };
            self.errors.push(text);
        }
        self
    }

    /// The slot of type `T` of the core, created empty on first use (the registries of the
    /// core: the patches of the chart, the typed bodies, the hooks of the closing …).
    #[expect(
        clippy::expect_used,
        reason = "every extension slot is keyed by the `TypeId` of the value it holds (filled only here and by `provide`, `ports.rs`), so the slot of `T` holds a `T`"
    )]
    pub(crate) fn slot_mut<T: Any + Default + Send + Sync>(&mut self) -> &mut T {
        self.extensions
            .entry(TypeId::of::<T>())
            .or_insert_with(|| Box::new(T::default()))
            .downcast_mut::<T>()
            .expect("an extension slot holds the type it is keyed by")
    }

    /// The core slot of type `T`, if it was filled.
    pub(crate) fn slot_ref<T: Any + Send + Sync>(&self) -> Option<&T> {
        self.extensions
            .get(&TypeId::of::<T>())
            .and_then(|b| b.downcast_ref::<T>())
    }

    /// Adds a choice condition to a field of a form that another module registers, when that
    /// form is in the application. Payroll uses it for `division.responsible`
    /// (engine), `retail_store.responsible` (retail) and the employee of money documents (cash): those
    /// modules do not depend on payroll and cannot name its predicate `@employedOn` themselves.
    ///
    /// `form` is `document:<type>`, `catalog:<type>`, `report:<code>` or `policy:<module>`;
    /// `field` is `name` (header, data, params) or `<table>.<name>`. A form that is not registered
    /// is skipped: its module is not in the application. An unknown field, or a field that already
    /// has a condition with the same `param`, is an `App::build` error.
    pub(crate) fn field_choice(
        &mut self,
        form: &str,
        field: &str,
        param: ChoiceParam,
    ) -> &mut Self {
        self.field_choices.push(FieldChoice {
            module: self.current_module.clone(),
            form: form.to_string(),
            field: field.to_string(),
            param,
            by_capability: false,
        });
        self
    }

    /// [`Self::field_choice`] for the field `field` of every document type with the capability
    /// `cap`, from any module, in registration order (types of modules outside the build get
    /// nothing). It is the choice condition of a document extension (`ExtDecl::choice`). The module
    /// names no other module's type, so the condition is not a reference into it (D06).
    pub(crate) fn field_choice_with(
        &mut self,
        cap: crate::meta::capabilities::Capability,
        field: &str,
        param: ChoiceParam,
    ) -> &mut Self {
        let module = self.current_module.clone();
        self.slot_mut::<CapChoices>()
            .0
            .push((cap, module, field.to_string(), param));
        self
    }

    /// Turns [`Self::field_choice_with`] into conditions on the types that have the capability
    /// (first thing in `build`, once every type is registered).
    fn resolve_cap_choices(&mut self) {
        let pending = std::mem::take(&mut self.slot_mut::<CapChoices>().0);
        for (cap, module, field, param) in pending {
            for code in self.documents_with(cap.clone()) {
                self.field_choices.push(FieldChoice {
                    module: module.clone(),
                    form: format!("document:{code}"),
                    field: field.clone(),
                    param: param.clone(),
                    by_capability: true,
                });
            }
        }
    }

    /// Checks that the registers the closing steps declare ([`ClosingStep::registers`]) exist and
    /// adds them to the `moves` of the closing recorder ([`AppBuilder::closing_recorder`]): in step
    /// registration order, after the registers from its own metadata.
    fn resolve_closing_recorder(&mut self, errors: &mut Vec<String>) {
        let mut registers: Vec<String> = Vec::new();
        for (s, module) in self.closing_steps.iter().zip(&self.closing_step_modules) {
            for register in s.registers() {
                if !self.registers.contains_key(*register) {
                    errors.push(format!(
                        "D05 [{module}] крок закриття «{}»: регістр запису «{register}» \
                         (ClosingStep::registers) не існує",
                        s.code()
                    ));
                } else if !registers.iter().any(|r| r == register) {
                    registers.push(register.to_string());
                }
            }
        }
        let Some(recorder) = self.hooks.closing_recorder.clone() else {
            return;
        };
        let Some(entry) = self.documents.get_mut(&recorder) else {
            errors.push(format!(
                "closing recorder `{recorder}` is not a registered document type"
            ));
            return;
        };
        for register in registers {
            let declared = entry.meta.related.iter().any(|r| {
                r.kind == crate::meta::RelatedKind::Register
                    && r.code.as_deref() == Some(register.as_str())
            });
            if !declared {
                entry
                    .meta
                    .related
                    .push(crate::meta::RelatedMeta::register(&register));
            }
        }
    }

    /// Resolves the documents' search keys (`#[field(key)]`) from the type metadata. A key on a
    /// header field has form A, a generated database index ([`store::keys::DocHeaderKey`]): a
    /// reference gets one index on the field for all types, any other value gets an index on the
    /// types that declared it. A key on a table field that references a catalog is kept in the
    /// document reference index (`drv_core_document_refs`, form B), and its path `<table>.<field>`
    /// goes into [`super::DocEntry::row_keys`]. A row key that is a date, a month, a code or a
    /// string is kept in the row key index (`drv_core_document_keys`, form B,
    /// [`super::DocEntry::row_value_keys`]). `build` rejects a key of a kind that a stored value
    /// cannot be compared by (a decimal, a text, a list), a field that one type keys as a reference
    /// and another as a value, and a row key of any other kind.
    fn resolve_keys(&mut self, errors: &mut Vec<String>) {
        use crate::meta::FieldKind as K;
        // Header field → (is it a reference?, the types).
        let mut header: std::collections::BTreeMap<String, (bool, Vec<String>)> =
            std::collections::BTreeMap::new();
        for (code, entry) in self.documents.iter_mut() {
            for f in entry.meta.fields.iter().filter(|f| f.key) {
                let reference = f.kind == K::Ref;
                let comparable = matches!(
                    f.kind,
                    K::Ref
                        | K::Enum
                        | K::Date
                        | K::Period
                        | K::String
                        | K::Int
                        | K::Bool
                        | K::Account
                );
                if !comparable || f.multiple {
                    errors.push(format!(
                        "key `{}` of `{code}`: a key of search compares one stored value — a reference, a code, a date, a month, a string, an integer, a yes/no or an account, not a {:?}{}",
                        f.name,
                        f.kind,
                        if f.multiple { " list" } else { "" }
                    ));
                    continue;
                }
                let e = header
                    .entry(f.name.clone())
                    .or_insert((reference, Vec::new()));
                if e.0 != reference {
                    errors.push(format!(
                        "key `{}` of `{code}`: another type keys the field as {} — one field of the headers is one key",
                        f.name,
                        if e.0 { "a reference" } else { "a value" }
                    ));
                    continue;
                }
                e.1.push(code.clone());
            }
            let (mut rows, mut values): (Vec<String>, Vec<String>) = (Vec::new(), Vec::new());
            for t in &entry.meta.tables {
                for f in t.fields.iter().filter(|f| f.key) {
                    let path = format!("{}.{}", t.name, f.name);
                    let catalog = (f.kind == K::Ref)
                        .then_some(f.ref_type.as_deref())
                        .flatten()
                        .filter(|r| self.catalogs.contains_key(*r));
                    if catalog.is_some() && !f.multiple {
                        rows.push(path);
                    } else if matches!(f.kind, K::Date | K::Period | K::Enum | K::String)
                        && !f.multiple
                    {
                        values.push(path);
                    } else {
                        errors.push(format!(
                            "key `{path}` of `{code}`: a key of a row is a reference to a catalog (the index of the references of the documents) or a date, a month, a code or a string (the index of the keys of the rows)"
                        ));
                    }
                }
            }
            entry.row_keys = rows;
            entry.row_value_keys = values;
        }
        for (field, (reference, types)) in header {
            let types: Vec<&str> = types.iter().map(String::as_str).collect();
            let key = if reference {
                store::keys::DocHeaderKey::reference(&field)
            } else {
                store::keys::DocHeaderKey::typed(&field, &types)
            };
            match key {
                Some(k) => self.doc_header_keys.push(k),
                None => errors.push(format!(
                    "key `{field}`: the name of the field or of a type is not a plain name of SQL"
                )),
            }
        }
        // Keys on card data: one index per field across the catalogs that declare it.
        let mut cards: std::collections::BTreeMap<String, Vec<String>> =
            std::collections::BTreeMap::new();
        for (code, entry) in &self.catalogs {
            for f in entry.meta.fields.iter().filter(|f| f.key) {
                let comparable = matches!(
                    f.kind,
                    K::Ref
                        | K::Enum
                        | K::Date
                        | K::Period
                        | K::String
                        | K::Int
                        | K::Bool
                        | K::Account
                );
                if !comparable || f.multiple {
                    errors.push(format!(
                        "key `{}` of the catalog `{code}`: a key of search compares one stored value — a reference, a code, a date, a month, a string, an integer, a yes/no or an account, not a {:?}{}",
                        f.name,
                        f.kind,
                        if f.multiple { " list" } else { "" }
                    ));
                    continue;
                }
                cards.entry(f.name.clone()).or_default().push(code.clone());
            }
        }
        let declared = crate::platform::storage::key_indexes::declared();
        for (field, types) in cards {
            let types: Vec<&str> = types.iter().map(String::as_str).collect();
            // A core unique key on the same catalog field already serves as its index
            // (`tables::CARD_KEYS`); a second index on the same expression would add cost to every
            // write.
            if let Some(core) = core_card_key_over(&field, &types) {
                errors.push(format!(
                    "key `{field}` of the catalog `{}`: the unique key of the core `{}` already indexes the field — a key of search would be a second index over the same expression",
                    core.ty, core.what
                ));
                continue;
            }
            match store::keys::CardFieldKey::new(&field, &types) {
                Some(k) if declared.contains(&k.index_name()) => errors.push(format!(
                    "key `{field}` of the catalogs: its index `{}` is a key of the core declared in `table!`",
                    k.index_name()
                )),
                Some(k) => self.card_field_keys.push(k),
                None => errors.push(format!(
                    "key `{field}` of the catalogs: the name of the field or of a type is not a plain name of SQL"
                )),
            }
        }
        // A `searchBy` reference is found through the card it names and then by the field's key
        // (`catalog::texts`), never by reading the data of every card of the type.
        for (code, entry) in &self.catalogs {
            for (field, _) in crate::platform::catalog::texts::referenced_requisites(&entry.meta) {
                let keyed = entry.meta.fields.iter().any(|f| f.name == field && f.key);
                if !keyed {
                    errors.push(format!(
                        "catalog `{code}`: the reference `{field}` of searchBy is not a key of the card (`#[field(key)]`): a search by it would read the data of every card"
                    ));
                }
            }
        }
    }

    /// For each document type with typed sides ([`AppBuilder::typed_side_document`]), adds to its
    /// `related` the registers of the mirrors whose [`crate::platform::integrity::EntryPolicy`]
    /// allows a typed side at that place, after its own registers and in declaration order. The row
    /// fields of their dimensions (`mirror::From::RowField`) are added to the tables of typed
    /// sides.
    fn resolve_typed_sides(&mut self, errors: &mut Vec<String>) {
        use crate::platform::integrity::Allow;
        let rows: Vec<(String, String)> = self
            .slot_ref::<TypedSideRows>()
            .map(|r| r.0.clone())
            // saturate: a module without typed side rows contributes none
            .unwrap_or_default();
        for (doc, place) in self.typed_side_documents.clone() {
            let Some(entry) = self.documents.get_mut(&doc) else {
                errors.push(format!(
                    "typed side document `{doc}` is not a registered document type"
                ));
                continue;
            };
            for m in &self.mirrors {
                if m.policy.at(place) == Allow::None || !m.has_typed_side() {
                    continue;
                }
                // Row dimensions (`From::RowField`): a column in the tables whose rows are typed
                // sides (`typed_side_rows`).
                for (field, label, reference) in m.row_fields() {
                    if !self.catalogs.contains_key(reference) {
                        errors.push(format!(
                            "mirror of `{}`: the row field `{field}` refers to unknown catalog `{reference}`",
                            m.register
                        ));
                        continue;
                    }
                    for t in entry.meta.tables.iter_mut() {
                        if !rows.iter().any(|(d, tb)| *d == doc && *tb == t.name)
                            || t.fields.iter().any(|f| f.name == field)
                        {
                            continue;
                        }
                        t.fields.push(FieldMeta::reference(field, label, reference).hint(
                            "Обов'язково для рахунку, регістр якого веде розрахунки за цим об'єктом (місцевий податок на 641 — громада бюджету)",
                        ));
                    }
                }
                let declared = entry.meta.related.iter().any(|r| {
                    r.kind == crate::meta::RelatedKind::Register
                        && r.code.as_deref() == Some(m.register)
                });
                if !declared {
                    entry
                        .meta
                        .related
                        .push(crate::meta::RelatedMeta::register(m.register));
                }
            }
        }
    }

    /// Fills `meta.documentTypes[].movements` ([`crate::meta::TypeMovements::of`]) once every
    /// register a type moves is in its `related` (its own `moves`, the grants of other modules, the
    /// steps of the closing recorder, the mirrors of typed sides, the followers). With
    /// [`crate::meta::DocumentTypeMeta::writes_entries`] a posted type that moves no register
    /// declares that it writes entries; on a type that is not posted or that moves a register it
    /// means nothing and is an error.
    fn resolve_movements(&mut self, errors: &mut Vec<String>) {
        for (code, entry) in self.documents.iter_mut() {
            let meta = &mut entry.meta;
            if meta.entries_declared && !meta.postable {
                errors.push(format!(
                    "document `{code}`: `writes_entries` on a type that is not posted"
                ));
            }
            if meta.entries_declared && meta.moves_registers() {
                errors.push(format!(
                    "document `{code}`: `writes_entries` on a type that moves registers (it posts its entries with them)"
                ));
            }
            meta.movements = crate::meta::TypeMovements::of(meta);
        }
    }

    /// Adds the following registers ([`super::ModuleBuilder::moves_with`]) to the `related` of
    /// every type that moves the lead, right after the lead (and after the followers already
    /// added): the register of the nature of money follows `cash`, and the income book of a single
    /// tax payer follows the nature. Chains are resolved in declaration order, repeating until
    /// nothing new is added.
    fn resolve_register_followers(&mut self) {
        let is = |r: &crate::meta::RelatedMeta, code: &str| {
            r.kind == crate::meta::RelatedKind::Register && r.code.as_deref() == Some(code)
        };
        let followers = self.register_followers.clone();
        for entry in self.documents.values_mut() {
            let related = &mut entry.meta.related;
            loop {
                let mut joined = false;
                for (lead, follower) in &followers {
                    let Some(at) = related.iter().rposition(|r| is(r, lead)) else {
                        continue;
                    };
                    if related.iter().any(|r| is(r, follower)) {
                        continue;
                    }
                    // After the lead and the followers that already joined it.
                    let mut place = at + 1;
                    while place < related.len()
                        && followers
                            .iter()
                            .any(|(l, f)| l == lead && related.get(place).is_some_and(|r| is(r, f)))
                    {
                        place += 1;
                    }
                    related.insert(place, crate::meta::RelatedMeta::register(follower));
                    joined = true;
                }
                if !joined {
                    break;
                }
            }
        }
    }

    /// Resolves cross-module links in document metadata (after the optional «на підставі»
    /// sources and the references by capability, `meta::capabilities`): `ref` fields pointing
    /// to document types get `refKind = document`.
    fn resolve_document_links(&mut self) {
        let doc_codes: std::collections::HashSet<String> = self.documents.keys().cloned().collect();
        let is_doc_ref = |f: &FieldMeta| {
            f.kind == FieldKind::Ref
                && f.ref_kind.is_none()
                && f.ref_type
                    .as_deref()
                    .is_some_and(|t| t == "document" || doc_codes.contains(t))
        };
        let kinds: Vec<EnumValue> = self
            .subconto_kinds
            .values()
            .map(|k| EnumValue {
                value: k.code.clone(),
                label: k.label.clone(),
                ..Default::default()
            })
            .collect();
        // The analytic types: the kinds, the base type «Об'єкт витрат» and the types the modules
        // declared (`ModuleBuilder::analytic_type`).
        let mut types = kinds.clone();
        if !types.iter().any(|k| k.value == "cost_object") {
            types.push(EnumValue {
                value: "cost_object".to_string(),
                label: "Об'єкт витрат".to_string(),
                ..Default::default()
            });
        }
        if let Some(declared) = self.slot_ref::<crate::platform::analytics::decl::DeclaredTypes>() {
            // Sorted by code, not registration order, so that the API description and the database
            // do not depend on the order of the modules (`module_order::`).
            let mut of_modules: Vec<EnumValue> = declared
                .0
                .iter()
                .map(|t| EnumValue {
                    value: t.spec.code.to_string(),
                    label: t.spec.name_one.to_string(),
                    ..Default::default()
                })
                .collect();
            of_modules.sort_by(|a, b| a.value.cmp(&b.value));
            types.extend(of_modules);
        }
        let mark = |fields: &mut Vec<FieldMeta>| {
            for f in fields.iter_mut() {
                if is_doc_ref(f) {
                    f.ref_kind = Some(RefKind::Document);
                }
                if f.analytic_types {
                    f.enum_values = Some(types.clone());
                } else if f.subconto_kinds {
                    f.enum_values = Some(kinds.clone());
                }
            }
        };
        for entry in self.documents.values_mut() {
            let meta = &mut entry.meta;
            mark(&mut meta.fields);
            for t in &mut meta.tables {
                mark(&mut t.fields);
            }
        }
        for entry in self.catalogs.values_mut() {
            mark(&mut entry.meta.fields);
        }
        for entry in self.reports.values_mut() {
            mark(&mut entry.meta.params);
        }
    }

    /// Fills `enumValues` of fields with an [`crate::meta::EnumSource`] (registers): either the
    /// registers in registration order, or the dimensions of all registers without duplicates (a
    /// name with several labels takes the label of the module with the most such registers, D12).
    fn resolve_enum_sources(&mut self) {
        use crate::meta::EnumSource;
        let registers: Vec<EnumValue> = self
            .registers
            .values()
            .map(|r| EnumValue {
                value: r.code.clone(),
                label: r.label.clone(),
                ..Default::default()
            })
            .collect();
        // A dimension name used by several registers with different labels (`warehouse`: «Склад» in
        // the core, «Склад магазину» in retail; `order`: «Виробниче замовлення» in production,
        // «Документ утримання» in payroll) gets the core's label if a core register has the name.
        // Otherwise it gets the label of the module with the most registers that have it (on a tie,
        // the first by module code). Within a module, the label comes from its first registered
        // register. It is not the label of the module registered first (D12: module order does not
        // decide a label; the core is always first, and the order inside a module is its own). The
        // names are listed in the order of first appearance.
        let mut dims: Vec<EnumValue> = Vec::new();
        // Name → module → (registers with the name, the label of the first of them).
        let mut by_module: std::collections::BTreeMap<
            &str,
            std::collections::BTreeMap<&str, (usize, &str)>,
        > = std::collections::BTreeMap::new();
        for r in self.registers.values() {
            // `register_register` records the module of every register; a register without a module
            // stands for itself
            let module = match self.register_modules.get(&r.code) {
                Some(m) => m.as_str(),
                None => r.code.as_str(),
            };
            for d in &r.dims {
                by_module
                    .entry(d.name.as_str())
                    .or_default()
                    .entry(module)
                    .or_insert((0, d.label.as_str()))
                    .0 += 1;
                if !dims.iter().any(|e| e.value == d.name) {
                    dims.push(EnumValue {
                        value: d.name.clone(),
                        label: d.label.clone(),
                        ..Default::default()
                    });
                }
            }
        }
        let core = crate::platform::manifest::ModuleId::ENGINE.as_str();
        for e in &mut dims {
            let Some(modules) = by_module.get(e.value.as_str()) else {
                continue;
            };
            // The core; else the most registers, of equal counts the first module by its code (the
            // map is sorted, and a later module wins only with more).
            let best = match modules.get(core) {
                Some(&(_, label)) => Some(label),
                None => modules
                    .values()
                    .fold(
                        None,
                        |best: Option<(usize, &str)>, &(n, label)| match best {
                            Some((m, _)) if m >= n => best,
                            _ => Some((n, label)),
                        },
                    )
                    .map(|(_, label)| label),
            };
            if let Some(label) = best {
                e.label = label.to_string();
            }
        }
        let fill = |fields: &mut Vec<FieldMeta>| {
            for f in fields.iter_mut() {
                match f.enum_source {
                    Some(EnumSource::Registers) => f.enum_values = Some(registers.clone()),
                    Some(EnumSource::RegisterDims) => f.enum_values = Some(dims.clone()),
                    None => {}
                }
            }
        };
        for e in self.documents.values_mut() {
            fill(&mut e.meta.fields);
            for t in &mut e.meta.tables {
                fill(&mut t.fields);
            }
        }
        for e in self.catalogs.values_mut() {
            fill(&mut e.meta.fields);
            for t in &mut e.meta.tables {
                fill(&mut t.fields);
            }
        }
        for e in self.reports.values_mut() {
            fill(&mut e.meta.params);
        }
    }

    /// Fills the descriptive attributes of every field by the conventions of
    /// [`FieldMeta::derive_descriptive`] and the standard document details
    /// ([`crate::meta::standard_document_fields`]). Reports outcomes given for values an enum does
    /// not have.
    fn resolve_descriptive(&mut self, errors: &mut Vec<String>) {
        use crate::meta::{FieldPlace, standard_document_fields};
        let mut derive = |form: &str, fields: &mut [FieldMeta], place: FieldPlace| {
            for f in fields.iter_mut() {
                f.derive_descriptive(place);
                for value in std::mem::take(&mut f.unknown_outcomes) {
                    errors.push(format!(
                        "{form}: field `{}` gives an outcome to `{value}`, which is not one of its values",
                        f.name
                    ));
                }
            }
        };
        for (code, e) in self.documents.iter_mut() {
            let form = format!("document `{code}`");
            derive(&form, &mut e.meta.fields, FieldPlace::DocumentHeader);
            for t in &mut e.meta.tables {
                derive(&form, &mut t.fields, FieldPlace::DocumentTable);
            }
            if e.meta.standard_fields.is_empty() {
                e.meta.standard_fields = standard_document_fields();
            }
        }
        for (code, e) in self.catalogs.iter_mut() {
            let form = format!("catalog `{code}`");
            derive(&form, &mut e.meta.fields, FieldPlace::Catalog);
            for t in &mut e.meta.tables {
                derive(&form, &mut t.fields, FieldPlace::CatalogTable);
            }
        }
        for (code, e) in self.reports.iter_mut() {
            derive(
                &format!("report `{code}`"),
                &mut e.meta.params,
                FieldPlace::Other,
            );
        }
        for o in &mut self.policy_options {
            derive(
                "policy options",
                std::slice::from_mut(&mut o.field),
                FieldPlace::Other,
            );
        }
    }

    /// Adds the implicit choice rules I1–I6 to every form and checks the choice declarations. Also
    /// lints derived fields (`meta::derived::derive_errors`): no default, not read-only, no
    /// `fillFrom`, a registered rule, sources on the same form.
    fn resolve_derived(&mut self, errors: &mut Vec<String>) {
        use crate::platform::meta::derived::{DeriveRules, derive_errors};
        let rules: Vec<&'static str> = self.slot_mut::<DeriveRules>().0.keys().copied().collect();
        let registered = |c: &str| rules.contains(&c);
        // The manual-edit marks are a structural key that the form does not show: the header and
        // the card get it if the form has a derived field anywhere, a table row if its table has
        // one.
        let marks = [
            crate::platform::meta::derived::MANUAL.to_string(),
            crate::platform::meta::derived::DERIVED.to_string(),
        ];
        let add = |keys: &mut Vec<String>| {
            for k in &marks {
                if !keys.contains(k) {
                    keys.push(k.clone());
                }
            }
        };
        for e in self.documents.values_mut() {
            if crate::platform::meta::derived::has_derived(&e.meta.fields, &e.meta.tables) {
                add(&mut e.meta.service_keys);
            }
            for t in &mut e.meta.tables {
                if t.fields.iter().any(|f| f.derive.is_some()) {
                    add(&mut t.service_keys);
                }
            }
        }
        for e in self.catalogs.values_mut() {
            if crate::platform::meta::derived::has_derived(&e.meta.fields, &e.meta.tables) {
                add(&mut e.meta.service_keys);
            }
            for t in &mut e.meta.tables {
                if t.fields.iter().any(|f| f.derive.is_some()) {
                    add(&mut t.service_keys);
                }
            }
        }
        for (code, e) in &self.documents {
            derive_errors(
                &format!("document `{code}`"),
                &e.meta.fields,
                None,
                &registered,
                errors,
            );
            for t in &e.meta.tables {
                derive_errors(
                    &format!("document `{code}`, table `{}`", t.name),
                    &t.fields,
                    Some(&e.meta.fields),
                    &registered,
                    errors,
                );
            }
        }
        for (code, e) in &self.catalogs {
            derive_errors(
                &format!("catalog `{code}`"),
                &e.meta.fields,
                None,
                &registered,
                errors,
            );
            for t in &e.meta.tables {
                derive_errors(
                    &format!("catalog `{code}`, table `{}`", t.name),
                    &t.fields,
                    Some(&e.meta.fields),
                    &registered,
                    errors,
                );
            }
        }
    }

    fn resolve_choice(&mut self, errors: &mut Vec<String>) {
        use crate::choice::{TargetFields, TypeInfo, add_implicit_rules, choice_errors};
        self.apply_field_choices(errors);
        let org_scoped: std::collections::HashSet<String> = self
            .catalogs
            .iter()
            .filter(|(_, e)| e.meta.org_scoped)
            .map(|(c, _)| c.clone())
            .collect();
        let hierarchical: std::collections::HashSet<String> = self
            .catalogs
            .iter()
            .filter(|(_, e)| e.meta.hierarchical)
            .map(|(c, _)| c.clone())
            .collect();
        let is_org = |t: &str| org_scoped.contains(t);
        let is_hier = |t: &str| hierarchical.contains(t);
        let types = TypeInfo {
            org_scoped: &is_org,
            hierarchical: &is_hier,
        };
        for e in self.documents.values_mut() {
            add_implicit_rules(&mut e.meta.fields, &types);
            for t in &mut e.meta.tables {
                add_implicit_rules(&mut t.fields, &types);
            }
        }
        for e in self.catalogs.values_mut() {
            add_implicit_rules(&mut e.meta.fields, &types);
            for t in &mut e.meta.tables {
                add_implicit_rules(&mut t.fields, &types);
            }
        }
        for e in self.reports.values_mut() {
            add_implicit_rules(&mut e.meta.params, &types);
        }
        for o in &mut self.policy_options {
            add_implicit_rules(std::slice::from_mut(&mut o.field), &types);
        }
        // The fields of a hand-entered information register record: a dimension with a reference
        // becomes a reference field, followed by the value keys.
        for (code, def) in &self.info_registers {
            let mut fields: Vec<FieldMeta> = def
                .dims
                .iter()
                .map(|d| match d.ref_type.as_deref() {
                    Some(t)
                        if !matches!(
                            t,
                            crate::platform::ledger::registers::ANY_CATALOG
                                | crate::platform::ledger::registers::ANY_DOCUMENT
                        ) =>
                    {
                        let mut f = FieldMeta::reference(&d.name, &d.label, t);
                        f.choice = d.choice.clone();
                        f
                    }
                    _ => FieldMeta::string(&d.name, &d.label),
                })
                .chain(def.values.iter().cloned())
                .collect();
            add_implicit_rules(&mut fields, &types);
            self.register_forms.insert(code.clone(), fields);
        }
        let catalog = |t: &str| self.catalogs.get(t).map(|e| e.meta.fields.as_slice());
        let document = |t: &str| self.documents.get(t).map(|e| e.meta.fields.as_slice());
        let predicate = |c: &str| self.choice_predicates.get(c).map(|p| p.target);
        let targets = TargetFields {
            catalog: &catalog,
            document: &document,
            predicate_target: &predicate,
        };
        for (code, e) in &self.documents {
            choice_errors(
                &format!("document `{code}`"),
                &e.meta.fields,
                None,
                &targets,
                errors,
            );
            crate::platform::analytics::doc::side_block_errors(
                &format!("document `{code}`"),
                &e.meta.fields,
                errors,
            );
            for t in &e.meta.tables {
                choice_errors(
                    &format!("document `{code}`, table `{}`", t.name),
                    &t.fields,
                    Some(&e.meta.fields),
                    &targets,
                    errors,
                );
                crate::platform::analytics::doc::side_block_errors(
                    &format!("document `{code}`, table `{}`", t.name),
                    &t.fields,
                    errors,
                );
            }
        }
        for (code, e) in &self.catalogs {
            choice_errors(
                &format!("catalog `{code}`"),
                &e.meta.fields,
                None,
                &targets,
                errors,
            );
            // `code` and `name` are the standard fields of an item: a data field of that name
            // would share the key of the form (`choice.links.calculate`) and of the messages
            for f in e
                .meta
                .fields
                .iter()
                .filter(|f| matches!(f.name.as_str(), "code" | "name"))
            {
                errors.push(format!(
                    "catalog `{code}`: data field `{}` has the name of a standard field of an item",
                    f.name
                ));
            }
            // The name is filled from a reference of the card: its `name`, `code` or a field.
            for r in &e.meta.name_fill_from {
                let source = e
                    .meta
                    .fields
                    .iter()
                    .find(|f| f.name == r.field && f.kind == crate::meta::FieldKind::Ref);
                match source {
                    None => errors.push(format!(
                        "catalog `{code}`: nameFillFrom reads `{}`, which is not a reference field of the type",
                        r.field
                    )),
                    Some(f) => {
                        let attr_known = matches!(r.attr.as_str(), "code" | "name")
                            || f.ref_type.as_deref().and_then(catalog).is_some_and(|fields| {
                                fields.iter().any(|x| x.name == r.attr)
                            });
                        if !attr_known {
                            errors.push(format!(
                                "catalog `{code}`: nameFillFrom attribute `{}` is not a field of `{}`",
                                r.attr,
                                // saturate: a message of a wrong attribute names an empty type for a field that is not a reference
                                f.ref_type.as_deref().unwrap_or_default()
                            ));
                        }
                    }
                }
            }
            for t in &e.meta.tables {
                choice_errors(
                    &format!("catalog `{code}`, table `{}`", t.name),
                    &t.fields,
                    Some(&e.meta.fields),
                    &targets,
                    errors,
                );
            }
        }
        for (code, e) in &self.reports {
            choice_errors(
                &format!("report `{code}`"),
                &e.meta.params,
                None,
                &targets,
                errors,
            );
        }
        for (code, fields) in &self.register_forms {
            choice_errors(
                &format!("information register `{code}`"),
                fields,
                None,
                &targets,
                errors,
            );
        }
        for o in &self.policy_options {
            choice_errors(
                &format!("policy option `{}.{}`", o.module, o.field.name),
                std::slice::from_ref(&o.field),
                None,
                &targets,
                errors,
            );
        }
    }

    /// Appends the conditions of [`AppBuilder::field_choice`] to their fields, before the
    /// implicit rules are added (a declared condition replaces the implicit one).
    fn apply_field_choices(&mut self, errors: &mut Vec<String>) {
        use crate::choice::ChoiceForm;
        for fc in std::mem::take(&mut self.field_choices) {
            let who = format!(
                "module `{}`: field choice `{}` `{}`",
                fc.module, fc.form, fc.field
            );
            let (table, name) = match fc.field.split_once('.') {
                Some((t, n)) => (Some(t), n),
                None => (None, fc.field.as_str()),
            };
            let fields: Option<&mut Vec<FieldMeta>> = match ChoiceForm::parse(&fc.form) {
                None => {
                    errors.push(format!("{who}: unknown form"));
                    continue;
                }
                // The register declares the choice of its record itself (`DimDef::choice`, the
                // metadata of a value).
                Some(ChoiceForm::Register(_)) => {
                    errors.push(format!(
                        "{who}: the choice of a record of a register is declared by the register"
                    ));
                    continue;
                }
                Some(ChoiceForm::Document(t)) => match self.documents.get_mut(&t) {
                    None => continue,
                    Some(e) => match table {
                        None => Some(&mut e.meta.fields),
                        Some(tn) => e
                            .meta
                            .tables
                            .iter_mut()
                            .find(|x| x.name == tn)
                            .map(|x| &mut x.fields),
                    },
                },
                Some(ChoiceForm::Catalog(t)) => match self.catalogs.get_mut(&t) {
                    None => continue,
                    Some(e) => match table {
                        None => Some(&mut e.meta.fields),
                        Some(tn) => e
                            .meta
                            .tables
                            .iter_mut()
                            .find(|x| x.name == tn)
                            .map(|x| &mut x.fields),
                    },
                },
                Some(ChoiceForm::Report(c)) => match self.reports.get_mut(&c) {
                    None => continue,
                    Some(e) => table.is_none().then_some(&mut e.meta.params),
                },
                Some(ChoiceForm::Policy(m)) => {
                    if !self.policy_options.iter().any(|o| o.form_key() == m) {
                        continue;
                    }
                    let found = self
                        .policy_options
                        .iter_mut()
                        .find(|o| table.is_none() && o.form_key() == m && o.field.name == name);
                    match found {
                        Some(o) => push_field_choice(&who, &mut o.field, fc.param, errors),
                        None => errors.push(format!("{who}: unknown field")),
                    }
                    continue;
                }
            };
            match fields.and_then(|fs| fs.iter_mut().find(|f| f.name == name)) {
                Some(f) => push_field_choice(&who, f, fc.param, errors),
                None => errors.push(format!("{who}: unknown field")),
            }
        }
    }

    pub fn build(mut self) -> Result<App> {
        // The points: declared, contributions to undeclared ones dropped (D05), the registries of
        // the platform resolved from theirs.
        self.settle_points();
        self.resolve_platform_points();
        self.resolve_cap_choices();
        declare::early(&mut self);
        let mut errors = std::mem::take(&mut self.errors);
        // An over-ledger module declares nothing for the ledger (the second line of defense).
        errors.extend(crate::platform::extension_module::findings(&self));
        // «Розподілити рядок»: the platform adds the parts field next to a row's split target; the
        // module declares only `#[field(split)]` on the target
        for (code, e) in self.documents.iter_mut() {
            crate::platform::analytics::split::add_fields(
                &format!("document `{code}`"),
                &e.meta.fields,
                &mut e.meta.tables,
                &mut errors,
            );
        }
        // The appendix «Розподіл рядків» prints every type whose rows are split (the same
        // declaration: a split target in a table).
        let split_types: Vec<String> = self
            .documents
            .iter()
            .filter(|(_, e)| {
                e.meta
                    .tables
                    .iter()
                    .any(|t| crate::platform::analytics::split::target_of(&t.fields).is_some())
            })
            .map(|(code, _)| code.clone())
            .collect();
        for form in self.print_forms.values_mut().filter(|f| {
            f.meta.derived_targets == Some(crate::platform::print::DerivedTargets::SplitDocuments)
        }) {
            for code in &split_types {
                form.meta
                    .targets
                    .push(crate::platform::print::PrintTarget::Document(code.clone()));
            }
        }
        // The flag that turns off a register's negative balance control is a boolean option of the
        // flat core section: the ledger reads it from the record by its key
        // (`Policy::negative_allowed`).
        for def in self.registers.values() {
            if let Some(flag) = &def.negative_policy_flag
                && !self.policy_options.iter().any(|o| {
                    o.flat && o.field.name == *flag && o.field.kind == crate::meta::FieldKind::Bool
                })
            {
                errors.push(format!(
                    "register `{}`: `unless_policy(\"{flag}\")` names no boolean option of the core section of the policy",
                    def.code
                ));
            }
        }
        // A scope narrows the keys on which a policy flag lifts the control, so a register without
        // the flag has nothing to narrow.
        for register in self.negative_scopes.keys() {
            if !self
                .registers
                .get(register)
                .is_some_and(|d| d.negative_policy_flag.is_some())
            {
                errors.push(format!(
                    "`negative_scope(\"{register}\")`: the register has no `unless_policy` flag to narrow"
                ));
            }
        }
        // Built-in norm versions: each belongs to a norm its module declares and is valid for the
        // norm's form, and every «не задано» norm has a version.
        self.hooks.norm_builtin = crate::platform::ledger::norm_data::settle(
            &self.hooks.norm_data,
            &self.hooks,
            &self.hooks.norm_defs,
            &mut errors,
        );
        let mut extensions_by_type: IndexMap<String, Vec<CatalogExtension>> = IndexMap::new();
        for pending in std::mem::take(&mut self.catalog_extensions) {
            let PendingExtension {
                catalog_type: ty,
                anchor,
                mut ext,
            } = pending;
            // A field a module adds to another module's card takes that module's applicability
            // (production fields on the cost item card apply only where production applies); the
            // field's own condition only narrows it
            if let Some(owner) = self.catalogs.get(&ty).map(|e| e.meta.module.clone())
                && owner != ext.module
                && let Some(when) = self.module_condition(&ext.module)
            {
                for f in ext.fields.iter_mut() {
                    f.inherit_applies(&when);
                }
                for t in ext.tables.iter_mut() {
                    for f in t.fields.iter_mut() {
                        f.inherit_applies(&when);
                    }
                }
            }
            let Some(entry) = self.catalogs.get_mut(&ty) else {
                errors.push(format!(
                    "module `{}`: catalog extension of unknown catalog type `{ty}`",
                    ext.module
                ));
                continue;
            };
            let taken = |meta: &CatalogTypeMeta, name: &str| {
                meta.fields.iter().any(|f| f.name == name)
                    || meta.tables.iter().any(|t| t.name == name)
            };
            // The position of the first field: after / before the anchor, else the end.
            let mut at = match &anchor {
                None => entry.meta.fields.len(),
                Some(FieldAnchor::After(name) | FieldAnchor::Before(name)) => {
                    match entry.meta.fields.iter().position(|f| &f.name == name) {
                        Some(i) if matches!(anchor, Some(FieldAnchor::After(_))) => i + 1,
                        Some(i) => i,
                        None => {
                            errors.push(format!(
                                "module `{}`: catalog extension of `{ty}` is placed next to unknown field `{name}`",
                                ext.module
                            ));
                            entry.meta.fields.len()
                        }
                    }
                }
            };
            for f in &ext.fields {
                if taken(&entry.meta, &f.name) {
                    errors.push(format!(
                        "module `{}`: catalog extension of `{ty}` adds field `{}` that the type already has",
                        ext.module, f.name
                    ));
                } else {
                    entry.meta.fields.insert(at, f.clone());
                    at += 1;
                }
            }
            entry
                .meta
                .data_checks
                .extend(ext.data_checks.iter().copied());
            for t in &ext.tables {
                if taken(&entry.meta, &t.name) {
                    errors.push(format!(
                        "module `{}`: catalog extension of `{ty}` adds table `{}` that the type already has",
                        ext.module, t.name
                    ));
                } else {
                    entry.meta.tables.push(t.clone());
                }
            }
            extensions_by_type.entry(ty).or_default().push(ext);
        }
        self.apply_document_extensions(&mut errors);
        // A cost column is an amount column of a table of its type, its total a labelled total, one
        // cost table per type.
        for e in self.documents.values() {
            errors.extend(crate::platform::document::cost_columns::declaration_problems(&e.meta));
        }
        // Applies the derived fields that modules declared on other layers' cards, now that the
        // extension fields are in place.
        for d in std::mem::take(&mut self.hooks.derive_fields) {
            crate::platform::meta::derived::apply_derive_field(
                self.catalogs.get_mut(d.catalog).map(|e| &mut e.meta.fields),
                &d,
                &mut errors,
            );
        }
        // Composes the quick card of every catalog type, including extension fields (the server
        // declares it, so the client does not guess).
        for entry in self.catalogs.values_mut() {
            if let Err(e) = entry.meta.complete_quick() {
                errors.push(e);
            }
        }
        for step in self.hooks.build_steps.clone() {
            step(&mut self, &mut errors);
        }
        // Checks that every register's negative balance control names only what the register
        // declares.
        for def in self.registers.values() {
            errors.extend(def.control_problems());
        }
        // A dated table must be one of the tables its module declares.
        for (t, module) in &self.dated_tables {
            if !self
                .tables
                .iter()
                .any(|d| d.table == t.table() && d.module == *module)
            {
                errors.push(format!(
                    "module `{module}`: dated table `{}` is not one of the tables it declares",
                    t.name()
                ));
            }
        }
        // The checks the modules contribute (the point `BuildChecks`), after those of the core.
        self.run_build_checks(&mut errors);
        crate::typed::checks::check(&self, &mut errors);
        self.resolve_optional_sources();
        self.resolve_capability_refs();
        self.resolve_document_links();
        // D21 and `meta.documentTypes[].links` (after the references are resolved)
        crate::platform::links::meta::resolve(&mut self);
        self.resolve_enum_sources();
        self.resolve_descriptive(&mut errors);
        crate::meta::party::resolve(&mut self, &mut errors);
        self.resolve_choice(&mut errors);
        self.resolve_derived(&mut errors);
        // Relations, commands, conditions of the field states.
        // Before the relations get their labels: the closing recorder moves the registers of
        // the steps.
        self.resolve_closing_recorder(&mut errors);
        self.resolve_typed_sides(&mut errors);
        self.resolve_keys(&mut errors);
        self.resolve_register_followers();
        crate::relations::resolve(&mut self, &mut errors);
        self.resolve_movements(&mut errors);
        crate::field_states::resolve(&mut self, &mut errors);
        for (code, entry) in &self.documents {
            for src in &entry.meta.based_on {
                if !self.documents.contains_key(src) {
                    errors.push(format!(
                        "document `{code}`: basedOn type `{src}` is not registered"
                    ));
                }
            }
            for cmd in &entry.meta.commands {
                if !self.rpc.contains(&cmd.method) {
                    errors.push(format!(
                        "document `{code}`: command method `{}` is not registered",
                        cmd.method
                    ));
                }
                for field in &cmd.needs {
                    if entry.meta.header_field(field).is_none() {
                        errors.push(format!(
                            "document `{code}`: command `{}` needs unknown header field `{field}`",
                            cmd.method
                        ));
                    }
                }
                for field in &cmd.on_change {
                    if field != "date" && entry.meta.header_field(field).is_none() {
                        errors.push(format!(
                            "document `{code}`: command `{}` runs on a change of unknown header field `{field}`",
                            cmd.method
                        ));
                    }
                }
                // What the form runs by itself only builds the draft: it never writes.
                if cmd.runs_by_itself()
                    && self
                        .rpc
                        .get(&cmd.method)
                        .is_some_and(|m| !m.info().ext.read_only)
                {
                    errors.push(format!(
                        "document `{code}`: command `{}` the form runs by itself (onNew, onChange) writes",
                        cmd.method
                    ));
                }
            }
        }
        // No module migration writes into the journal or the history or drops their triggers.
        for m in &self.migrations {
            if let Some(problem) = crate::platform::schema::guard_violation(m) {
                errors.push(problem);
            }
        }
        for (code, entry) in &self.documents {
            visibility_errors(
                &format!("document `{code}`"),
                &entry.meta.fields,
                &[],
                &mut errors,
            );
            for t in &entry.meta.tables {
                visibility_errors(
                    &format!("document `{code}`, table `{}`", t.name),
                    &t.fields,
                    &entry.meta.fields,
                    &mut errors,
                );
            }
        }
        for (code, entry) in &self.catalogs {
            visibility_errors(
                &format!("catalog `{code}`"),
                &entry.meta.fields,
                &[],
                &mut errors,
            );
            for t in &entry.meta.tables {
                visibility_errors(
                    &format!("catalog `{code}`, table `{}`", t.name),
                    &t.fields,
                    &entry.meta.fields,
                    &mut errors,
                );
            }
        }
        for code in self.choice_predicate_values.keys() {
            if !self.choice_predicates.contains_key(code) {
                errors.push(format!(
                    "labels for choice predicate `@{code}` that is not registered"
                ));
            }
        }
        for (ty, _) in &self.catalog_warnings {
            if !self.catalogs.contains_key(ty) {
                errors.push(format!("catalog warnings for unknown catalog type `{ty}`"));
            }
        }
        for (ty, _) in &self.document_warnings {
            if ty != "*" && !self.documents.contains_key(ty) {
                errors.push(format!(
                    "document warnings for unknown document type `{ty}`"
                ));
            }
        }
        for (ty, _) in &self.catalog_before_save {
            if !self.catalogs.contains_key(ty) {
                errors.push(format!(
                    "catalog before_save for unknown catalog type `{ty}`"
                ));
            }
        }
        for (ty, _) in &self.catalog_validate {
            if !self.catalogs.contains_key(ty) {
                errors.push(format!("catalog validate for unknown catalog type `{ty}`"));
            }
        }
        for (ty, _) in &self.catalog_field_states {
            if !self.catalogs.contains_key(ty) {
                errors.push(format!(
                    "catalog field states for unknown catalog type `{ty}`"
                ));
            }
        }
        for (ty, _) in &self.catalog_computed {
            if !self.catalogs.contains_key(ty) {
                errors.push(format!(
                    "catalog computed fields for unknown catalog type `{ty}`"
                ));
            }
        }
        for (ty, p) in std::mem::take(&mut self.catalog_placements) {
            match self.catalogs.get_mut(&ty) {
                Some(e) => e.meta.placements.push(p),
                None => errors.push(format!("catalog placement for unknown catalog type `{ty}`")),
            }
        }
        for (ty, c) in std::mem::take(&mut self.catalog_commands) {
            match self.catalogs.get_mut(&ty) {
                Some(e) => e.meta.actions.push(c),
                None => errors.push(format!("catalog command for unknown catalog type `{ty}`")),
            }
        }
        self.resolve_print_forms(&mut errors);
        self.resolve_sections(&mut errors);
        // After the print forms (`printable`) and the processors are resolved.
        crate::actions::resolve(&mut self, &mut errors);
        // Expands the `{cmd:…}` markers in hints, once every command has its label
        crate::meta::command_marks::expand_hints(&mut self, &mut errors);
        // The order of the calculators: stable topological by their `after` (D12),
        // so it does not depend on the order of the modules.
        let (order, order_errors) = {
            let calculators: Vec<(&dyn Calculator, &str)> = self
                .calculators
                .iter()
                .zip(&self.calculator_modules)
                .map(|(c, m)| (c.as_ref(), m.as_str()))
                .collect();
            crate::calc::run_order(&calculators)
        };
        errors.extend(order_errors);
        let (sorted, sorted_modules): (Vec<_>, Vec<_>) = order
            .iter()
            .filter_map(|&i| {
                Some((
                    Arc::clone(self.calculators.get(i)?),
                    self.calculator_modules.get(i)?.clone(),
                ))
            })
            .unzip();
        self.calculators = sorted;
        self.calculator_modules = sorted_modules;
        let calculators: Vec<(&dyn Calculator, &str)> = self
            .calculators
            .iter()
            .zip(&self.calculator_modules)
            .map(|(c, m)| (c.as_ref(), m.as_str()))
            .collect();
        let register_modules = &self.register_modules;
        errors.extend(crate::calc::scope_errors(&calculators, &|r| {
            register_modules.get(r).cloned()
        }));
        let step_codes: Vec<&str> = self.closing_steps.iter().map(|s| s.code()).collect();
        errors.extend(crate::calc::source_errors(&calculators, &step_codes));
        // Checks that each catalog a calculator reads is in the right list of `Reads`
        // (`calc_reads::placement_errors`).
        let valued = self
            .slot_ref::<crate::calc::CostingRegisters>()
            .map(|v| v.0.clone())
            .unwrap_or_default(); // saturate: no provider of the valuation — no valued register
        for (c, module) in &calculators {
            let mut watched: Vec<&str> = c.watches().to_vec();
            if c.values_costing_requests() {
                watched.extend(valued.iter().copied());
            }
            let key_catalogs: Vec<&str> = watched
                .iter()
                .filter_map(|r| self.registers.get(*r))
                .flat_map(|d| d.dims.iter().filter_map(|d| d.ref_type.as_deref()))
                .collect();
            let classified = |k: &str| self.card_field_classes.iter().any(|x| x.catalog == k);
            // A card the closing reads (a field `closing_input`: the organization, the contract).
            let closing_card = |k: &str| {
                self.card_field_classes.iter().any(|x| {
                    x.catalog == k
                        && x.class == crate::platform::ledger::columns::DataClass::ClosingInput
                })
            };
            // An input table of a module: the tiers `pri` and `led`, written by `write_own`; a
            // table of a module not in this build (`pri_<module>_…`) is written by none here.
            let input_table = |name: &str| match self.tables.iter().find(|t| t.table.name() == name)
            {
                Some(t) => {
                    t.table.owner() != store::table::CORE
                        && matches!(
                            t.table.tier(),
                            crate::platform::storage::Tier::Primary
                                | crate::platform::storage::Tier::Ledger
                        )
                }
                None => {
                    let mut parts = name.splitn(3, '_');
                    matches!(parts.next(), Some("pri" | "led"))
                        && parts.next().is_some_and(|m| m != store::table::CORE)
                        && parts.next().is_some_and(|e| !e.is_empty())
                }
            };
            // A table keyed by a document (`write_own_of`); nothing here writes a table of a module
            // that is not in this build.
            let document_table = |name: &str| {
                self.tables
                    .iter()
                    .find(|t| t.table.name() == name)
                    .is_none_or(|t| crate::platform::ledger::writer::keyed_by_documents(t.table))
            };
            errors.extend(crate::platform::ledger::calc_reads::placement_errors(
                c.code(),
                module,
                c.reads(),
                c.writes().reposts,
                &key_catalogs,
                &classified,
                &closing_card,
                &input_table,
                &document_table,
            ));
        }
        // A field a posting finds a card by is read by the postings (D05, PERF-REPOST).
        errors.extend(crate::platform::ledger::calc_reads::found_by_errors(
            self.catalogs.iter().flat_map(|(code, e)| {
                e.meta
                    .found_by
                    .iter()
                    .map(move |f| (code.as_str(), f.as_str()))
            }),
            &|catalog, field| {
                self.card_field_classes
                    .iter()
                    .find(|x| x.catalog == catalog && x.key == field)
                    .map(|x| x.class)
            },
        ));
        for (c, module) in &calculators {
            for register in c.writes().registers {
                if !self.registers.contains_key(*register) {
                    errors.push(format!(
                        "D05 [{module}] калькулятор «{}»: регістр запису «{register}» (Writes) не \
                         існує",
                        c.code()
                    ));
                }
            }
        }
        // Closing steps: the steps without a number placed by `after`, `after` / `before`
        // checked, then unique orders and the order rules of `posts_to`.
        crate::platform::closing::place_steps(
            &mut self.closing_steps,
            &self.closing_step_modules,
            &self.hooks.closing_milestones,
            &mut errors,
        );
        let steps: Vec<(&dyn ClosingStep, &str)> = self
            .closing_steps
            .iter()
            .zip(&self.closing_step_modules)
            .map(|(s, m)| (s.as_ref(), m.as_str()))
            .collect();
        errors.extend(crate::platform::closing::registry_errors(
            &steps,
            &self.hooks.closing_order_rules,
        ));
        let processors = &self.processors;
        errors.extend(crate::platform::closing::processor_errors(&steps, &|c| {
            processors.contains_key(c)
        }));
        // Every calculator gets the rule `<code>.incremental_equals_full` from its module
        // (Calculator::verify): the module owns the prefix of its code. A core calculator has no
        // namespace, so its rule is `engine.<code>.…`.
        let mut calc_prefixes: Vec<(String, String)> = Vec::new();
        for (c, module) in self.calculators.iter().zip(&self.calculator_modules) {
            let space = (module == crate::platform::declare::ENGINE).then_some(module.as_str());
            let rule =
                crate::platform::integrity::IncrementalEqualsFull::new(c.code(), c.label(), space);
            if self.invariants.iter().any(|(r, _)| r.code() == rule.code()) {
                continue;
            }
            self.invariants.push((Arc::new(rule), module.clone()));
            calc_prefixes.push((module.clone(), c.code().to_string()));
        }
        for (module, prefix) in &calc_prefixes {
            if let Some(m) = self.manifests.iter_mut().find(|m| m.code == *module)
                && !m.rule_prefixes.iter().any(|p| p == prefix)
            {
                m.rule_prefixes.push(prefix.clone());
            }
        }
        // The ledger rules: metadata, owners, the index. Legal operations named by a capability
        // apply to the documents that declare it now.
        let mut legal_paths = self.legal_paths.clone();
        for (rule, cap, module) in &self.legal_path_caps {
            legal_paths.push((
                rule.clone(),
                self.documents_with(cap.clone()),
                module.clone(),
            ));
        }
        let manifests = &self.manifests;
        let rule_registry = crate::platform::integrity::Registry::build(
            &self.invariants,
            &legal_paths,
            &|module, prefix| {
                manifests
                    .iter()
                    .any(|m| m.code == module && m.rule_prefixes.iter().any(|p| p == prefix))
                    // A calculator's rule, `<calculator>.incremental_equals_full`, has as its
                    // prefix the namespace of the calculator's code (`inventory` of
                    // `inventory.costing`); a test may register a module's calculator under its own
                    // name.
                    || calc_prefixes.iter().any(|(m, p)| {
                        m == module && p.split('.').next().is_some_and(|s| s == prefix)
                    })
            },
            &mut errors,
        );
        // The ledger mirrors: accounts, keys, documents, rules.
        {
            let patches = self
                .extensions
                .get(&TypeId::of::<crate::platform::ledger::accounts::ChartPatches>())
                .and_then(|b| b.downcast_ref::<crate::platform::ledger::accounts::ChartPatches>());
            if let (Some(p), Some(f)) = (patches, self.standard_chart) {
                errors.extend(p.errors(&f()));
            }
            let chart = self.standard_chart.map(|f| {
                let mut accounts = f();
                if let Some(p) = patches {
                    p.apply(&mut accounts);
                }
                crate::platform::ledger::accounts::Chart::from_accounts(accounts)
            });
            let registers = &self.registers;
            let documents = &self.documents;
            errors.extend(crate::platform::integrity::mirror::declaration_errors(
                &self.mirrors,
                &|code| registers.get(code).cloned(),
                &|code| documents.contains_key(code),
                &|code| rule_registry.position(code).is_some(),
                chart.as_ref(),
            ));
        }
        // The catalog of permissions: from the resolved registries, before the checks of the
        // declarations report its findings.
        crate::platform::access::catalog::build(&mut self);
        crate::platform::api::access::build(&mut self);
        declare::run(&mut self, &mut errors);
        // Every `drv_*` table is covered by one declaration of its module.
        errors.extend(crate::platform::storage::tiers::declaration_errors(
            &self.tables,
            &self.derived,
        ));
        let table_owners = Arc::new(declare::d03_tables::table_owners(&self));
        if !errors.is_empty() {
            return Err(Error::internal(format!(
                "некоректна конфігурація застосунку: {}",
                errors.join("; ")
            )));
        }
        // Step orders are unique (checked above), so registration order decides nothing.
        let mut closing: Vec<(Arc<dyn ClosingStep>, String)> = self
            .closing_steps
            .into_iter()
            .zip(self.closing_step_modules)
            .collect();
        closing.sort_by_key(|(s, _)| s.order());
        let (closing_steps, closing_step_modules): (Vec<_>, Vec<_>) = closing.into_iter().unzip();
        let mut setup_steps = self.setup_steps;
        setup_steps.sort_by_key(|s| s.order());
        let mut policy_sections = self.policy_sections;
        policy_sections.sort_by_key(|s| s.no);
        let mut policy_forms: IndexMap<String, Vec<FieldMeta>> = IndexMap::new();
        for o in &self.policy_options {
            policy_forms
                .entry(o.form_key())
                .or_default()
                .push(o.field.clone());
        }
        let version = self
            .version
            .unwrap_or_else(|| env!("CARGO_PKG_VERSION").to_string());
        let mut app = App {
            server_build: self.server_build.unwrap_or_else(|| version.clone()),
            standard_chart: self.standard_chart,
            version,
            modules: self.modules,
            platform_modules: self.platform_modules,
            migrations: self.migrations,
            tables: self.tables,
            derived: self.derived,
            document_marks: self.document_marks,
            card_field_classes: self.card_field_classes,
            seeders: self.seeders,
            catalogs: self.catalogs,
            documents: self.documents,
            doc_header_keys: self.doc_header_keys,
            card_field_keys: self.card_field_keys,
            registers: self.registers,
            info_registers: self.info_registers,
            calculators: self.calculators,
            calculator_modules: self.calculator_modules,
            closing_steps,
            invariants: self.invariants,
            rule_registry,
            mirrors: self.mirrors.into_iter().map(Arc::new).collect(),
            negative_floors: self.negative_floors,
            negative_scopes: self.negative_scopes,
            reports: self.reports,
            print_forms: self.print_forms,
            rpc: self.rpc,
            subconto_kinds: self.subconto_kinds,
            closing_step_modules,
            sections: self.sections,
            processors: self.processors,
            setup_steps,
            policy_options: self.policy_options,
            policy_sections,
            policy_statements: self.policy_statements,
            policy_keys: self.policy_keys,
            policy_readers: self.policy_readers,
            catalog_warnings: self.catalog_warnings,
            document_warnings: self.document_warnings,
            catalog_before_save: self.catalog_before_save,
            catalog_validate: self.catalog_validate,
            catalog_field_states: self.catalog_field_states,
            catalog_computed: self.catalog_computed,
            catalog_extensions: extensions_by_type,
            policy_forms,
            register_forms: self.register_forms,
            choice_predicates: self.choice_predicates,
            choice_predicate_modules: self.choice_predicate_modules,
            choice_predicate_values: self.choice_predicate_values,
            extensions: self.extensions,
            hooks: self.hooks,
            manifests: self.manifests,
            register_modules: self.register_modules,
            info_register_modules: self.info_register_modules,
            today: self.today,
            now: self.now,
            db_path: self.db_path,
            reference: Default::default(),
            chart_cache: Default::default(),
            table_owners,
            expected_schemas: Default::default(),
            revision: String::new(),
            revision_key: 0,
        };
        // Keys of the revised seeders, computed over the whole application.
        let keys: Vec<String> = app
            .seeders
            .iter()
            .map(|s| match &s.revision {
                Some(revision) => format!("{}@{}", s.name, revision(&app)),
                None => s.name.clone(),
            })
            .collect();
        for (seeder, key) in app.seeders.iter_mut().zip(keys) {
            seeder.key = key;
        }
        let digest = super::revision::digest(&app);
        app.revision = super::revision::hex(&digest);
        app.revision_key = super::revision::key(&digest);
        let packs = self
            .reference_packs
            .unwrap_or_else(crate::platform::reference::PackStore::fallback);
        app.set_reference_packs(packs);
        Ok(app)
    }

    /// Applies the default layout to types without placements, checks that placements name
    /// registered sections and drops processors whose RPC method is not registered.
    fn resolve_sections(&mut self, errors: &mut Vec<String>) {
        let defaults = std::mem::take(&mut self.default_placements);
        let docs_with_own: std::collections::HashSet<String> = self
            .documents
            .iter()
            .filter(|(_, e)| !e.meta.placements.is_empty())
            .map(|(c, _)| c.clone())
            .collect();
        let cats_with_own: std::collections::HashSet<String> = self
            .catalogs
            .iter()
            .filter(|(_, e)| !e.meta.placements.is_empty())
            .map(|(c, _)| c.clone())
            .collect();
        let reps_with_own: std::collections::HashSet<String> = self
            .reports
            .iter()
            .filter(|(_, e)| !e.meta.placements.is_empty())
            .map(|(c, _)| c.clone())
            .collect();
        for (kind, code, p) in defaults {
            let (own, placements) = match kind {
                ItemKind::Document => (
                    &docs_with_own,
                    self.documents
                        .get_mut(&code)
                        .map(|e| &mut e.meta.placements),
                ),
                ItemKind::Catalog => (
                    &cats_with_own,
                    self.catalogs.get_mut(&code).map(|e| &mut e.meta.placements),
                ),
                ItemKind::Report => (
                    &reps_with_own,
                    self.reports.get_mut(&code).map(|e| &mut e.meta.placements),
                ),
            };
            // An item that declares its own placements keeps them: the defaults are not added.
            if !own.contains(&code)
                && let Some(placements) = placements
            {
                placements.push(p);
            }
        }
        let rpc = &self.rpc;
        self.processors
            .retain(|_, p| p.method.as_ref().is_none_or(|m| rpc.contains(m)));
        if self.sections.is_empty() {
            return;
        }
        let known = |s: &str| self.sections.contains_key(s);
        let mut check = |what: &str, code: &str, section: &str| {
            if !known(section) {
                errors.push(format!(
                    "{what} `{code}`: section `{section}` is not registered"
                ));
            }
        };
        for (code, e) in &self.documents {
            for p in &e.meta.placements {
                check("document", code, &p.section);
            }
        }
        for (code, e) in &self.catalogs {
            for p in &e.meta.placements {
                check("catalog", code, &p.section);
            }
        }
        for (code, e) in &self.reports {
            for p in &e.meta.placements {
                check("report", code, &p.section);
            }
        }
        for (code, p) in &self.processors {
            check("processor", code, &p.section);
        }
    }
}

/// `predicate code → [(value, label)]` (the point `ChoicePredicateLabels`).
pub(super) type PredicateValueLabels = IndexMap<String, &'static [(&'static str, &'static str)]>;

/// A condition that a module adds to another module's field ([`AppBuilder::field_choice`]).
pub(crate) struct FieldChoice {
    pub(crate) module: String,
    pub(crate) form: String,
    pub(crate) field: String,
    param: ChoiceParam,
    /// Added to every type with a capability ([`AppBuilder::field_choice_with`]); the module names
    /// no other module's type.
    pub(crate) by_capability: bool,
}

/// The pending conditions of [`AppBuilder::field_choice_with`]: (capability, module, field,
/// condition).
#[derive(Default)]
struct CapChoices(
    Vec<(
        crate::meta::capabilities::Capability,
        String,
        String,
        ChoiceParam,
    )>,
);

fn push_field_choice(who: &str, f: &mut FieldMeta, param: ChoiceParam, errors: &mut Vec<String>) {
    if f.choice.iter().any(|c| c.param == param.param) {
        errors.push(format!(
            "{who}: the field already has a condition `{}`",
            param.param
        ));
        return;
    }
    f.choice.push(param);
}

/// Checks that `visibleWhen` is a well-formed [`crate::meta::Condition`] that reads other fields of
/// the same form: those in `fields`, or, for a table part field, the header fields `outer` (the row
/// is read first, then the header, as in `choice::Scope::get`; the client hides such a column for
/// the whole table).
fn visibility_errors(
    what: &str,
    fields: &[FieldMeta],
    outer: &[FieldMeta],
    errors: &mut Vec<String>,
) {
    for f in fields {
        let Some(c) = &f.visible_when else { continue };
        if let Some(problem) = c.shape_problem() {
            errors.push(format!(
                "{what}: field `{}`, `visibleWhen`: {problem}",
                f.name
            ));
        }
        for (name, _) in c.comparisons() {
            if name == f.name || !fields.iter().chain(outer).any(|o| o.name == name) {
                errors.push(format!(
                    "{what}: field `{}` is visible when unknown field `{name}`",
                    f.name
                ));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::core_card_key_over;

    #[test]
    fn a_key_of_search_over_the_field_of_a_unique_key_of_the_core_is_found() {
        // A counterparty's ЄДРПОУ is indexed by the core's unique key; a search key on the same
        // field of the same catalog would be a second index on one expression.
        let k = core_card_key_over("edrpou", &["counterparty"]).expect("the key of the core");
        assert_eq!(k.what, "k_counterparty_edrpou");
        assert!(core_card_key_over("rnokpp", &["employee", "person"]).is_some());
        // A field with the same name in another catalog is a different expression of a different
        // type.
        assert!(core_card_key_over("edrpou", &["organization"]).is_none());
        assert!(core_card_key_over("rnokpp", &["employee"]).is_none());
    }
}
