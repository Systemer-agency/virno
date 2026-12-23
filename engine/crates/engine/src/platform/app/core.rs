//! [`CoreBuilder`]: what only the core, the platform-level crates (`print`, `regforms`, `report-builder`) and the composition root (`server`, the tests) register: the extension points, the `build` steps, print forms on core objects and on `Any*`, capability markers with a view, and the [`AppBuilder`] functions that no module calls (the chart, the subconto kinds, the closing order, raw RPC …), with the same signatures.
//!
//! The compiler guarantees the boundary: a module gets only its [`ModuleBuilder`], which gives
//! access to neither the [`AppBuilder`] nor a `CoreBuilder`. Only [`AppBuilder::core`] (the
//! composition root: `server`, the tests) and [`AppBuilder::add_platform_module`] (platform-level
//! crates, a [`PlatformModule`]) make a `CoreBuilder`. The matching `AppBuilder` functions are
//! `pub(crate)`, so this is the only way to reach them. `cargo xtask check-deps module-api` adds a
//! second barrier in `mod-*`: the name `CoreBuilder` there is a finding that no allowlist accepts.

use super::*;
use crate::platform::ledger::accounts::Account;
use crate::platform::manifest::ModuleId;
use crate::typed::CapKind;

/// Core registrations: see the module documentation. Created by [`AppBuilder::add_platform_module`]
/// (for the core and the platform-level crates, in their [`PlatformModule::register_core`]) and by
/// [`AppBuilder::core`] (the composition root). The field is private, so a `CoreBuilder` cannot be
/// written as a literal.
pub struct CoreBuilder<'a> {
    m: ModuleBuilder<'a>,
}

/// The core also registers its own objects through a module's verbs (as the module it registers as:
/// `engine`, `print` …). Each verb has one body; the core adds only what a module may not register.
impl<'a> std::ops::Deref for CoreBuilder<'a> {
    type Target = ModuleBuilder<'a>;

    fn deref(&self) -> &Self::Target {
        &self.m
    }
}

impl std::ops::DerefMut for CoreBuilder<'_> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.m
    }
}

impl<'a> CoreBuilder<'a> {
    /// A core builder over `app`, registering as module `id` ([`ModuleId::NONE`] for the
    /// composition root).
    pub(crate) fn new(app: &'a mut AppBuilder, id: ModuleId) -> Self {
        CoreBuilder {
            m: ModuleBuilder::new(app, id),
        }
    }
}

/// A platform-level crate (the core, `print`, `regforms`, `report-builder`): a module that also
/// registers as the core. [`AppBuilder::add_platform_module`] runs its [`Module::register`] with a
/// [`ModuleBuilder`], then its [`PlatformModule::register_core`] with a [`CoreBuilder`], both as
/// the same module. Only the composition root decides which crates are the platform (an edition's
/// module list, `edition_community::MODULES`).
pub trait PlatformModule: Module {
    /// What the crate registers as the core, outside the verbs of a module: the points it
    /// declares, the print forms on any target, the steps of `build`, the raw methods …
    fn register_core(&self, c: &mut CoreBuilder<'_>);
}

impl AppBuilder {
    /// The registrations of the core, for the composition root (`server`, the tests): outside a
    /// module they write as no module.
    #[doc(hidden)]
    pub fn core(&mut self) -> CoreBuilder<'_> {
        let id = self.current_id();
        CoreBuilder::new(self, id)
    }
}

/// What only the core registers. A method that shares its body with the builder itself (a `build`
/// step, the unchecked print form, a view marker, a raw use case) calls it; every other body is
/// here.
impl<'a> CoreBuilder<'a> {
    /// A «Перевірка обліку» check from a platform crate that adapts a source which itself states
    /// how severe its findings are and what they block (the problems of a DPS form). Its remarks
    /// keep the source's severity and block ([`crate::platform::review::Adapter`]). A module has no
    /// `CoreBuilder`, so its checks (`ModuleBuilder::review`) report only `WARNING` and `INFO`.
    pub fn review_adapter(
        &mut self,
        a: impl crate::platform::review::ReviewAdapter + 'static,
    ) -> &mut Self {
        self.m
            .review(crate::platform::review::AdapterReview(std::sync::Arc::new(
                a,
            )));
        self
    }

    /// A `build` step that runs once every module has registered ([`BuildStep`]). The accounting
    /// core checks there what spans modules (a valued register and the provider of its valuation)
    /// and completes the metadata of open enumerations. A module contributes its checks to a core
    /// extension point instead.
    pub fn build_step(&mut self, step: BuildStep) -> &mut Self {
        self.app().build_step(step);
        self
    }

    /// A print form on any target (core objects, every document or report through `Any*`, the
    /// generic forms of `print`), without the `ModuleBuilder::print_form` check that the targets
    /// belong to the module.
    pub fn print_form(&mut self, f: impl PrintForm + 'static) -> &mut Self {
        self.app().print_form(f);
        self
    }

    /// Registers capability marker `C` with its view: `build` checks that every document type with
    /// the capability has the view's fields.
    pub fn cap_view<C: CapKind>(&mut self) -> &mut Self {
        self.app().cap_view::<C>();
        self
    }

    /// The API catalog (`rpc.discover`): shared schemas and the sources of parameter values
    /// (`ApiCatalog::of`).
    pub fn api_catalog(&mut self) -> &mut crate::platform::api::openrpc::ApiCatalog {
        crate::platform::api::openrpc::ApiCatalog::of(self.app())
    }

    /// Sets the lowest allowed balance for a key of a register with negative balance control (`0`
    /// without a floor): `mod-cash` lets a bank account with an overdraft go down to minus its
    /// limit. The function gets the key's organization and control dimensions and returns the
    /// floor, scaled like the control resource (≤ 0).
    pub fn negative_floor(&mut self, register: &str, floor: NegativeFloor) -> &mut Self {
        let app = self.app();
        if declare::unique(app, "negative_floor", register) {
            app.negative_floors.insert(register.to_string(), floor);
        }
        self
    }

    /// Narrows the keys of an `unless_policy` register on which the policy flag lifts the control:
    /// the accounting core lets stock go below zero only at a retail warehouse. The function gets
    /// the key's organization and control dimensions; without a scope the flag lifts the control on
    /// every key.
    pub fn negative_scope(&mut self, register: &str, scope: NegativeScope) -> &mut Self {
        let app = self.app();
        if declare::unique(app, "negative_scope", register) {
            app.negative_scopes.insert(register.to_string(), scope);
        }
        self
    }

    /// The standard chart the accounting core seeds: `build` checks the keys of the mirrors
    /// against it.
    pub fn standard_chart(&mut self, chart: fn() -> Vec<Account>) -> &mut Self {
        let app = self.app();
        if declare::one(app, "standard_chart") {
            app.standard_chart = Some(chart);
        }
        self
    }

    /// Names the system document type on whose behalf the closing steps write their movements (the
    /// accounting core: `month_closing`). `build` adds the registers that every registered step
    /// declares ([`ClosingStep::registers`], in registration order) to its `moves`, after those
    /// from its own metadata.
    pub fn closing_recorder(&mut self, doc_type: &str) -> &mut Self {
        let app = self.app();
        if let Some(other) = &app.hooks.closing_recorder {
            app.errors.push(format!(
                "closing recorder `{doc_type}` registered, but `{other}` already is"
            ));
            return self;
        }
        app.hooks.closing_recorder = Some(doc_type.to_string());
        self
    }

    /// Declares a closing milestone ([`ClosingStep::completes`]). A step may run `after` it, that
    /// is, after every step that completes it, or anywhere if no registered step does (the
    /// application has no such step). The accounting core declares its milestones
    /// (`engine::stock::COSTING_CLOSED`).
    pub fn closing_milestone(&mut self, name: &'static str) -> &mut Self {
        let milestones = &mut self.app().hooks.closing_milestones;
        if !milestones.contains(&name) {
            milestones.push(name);
        }
        self
    }

    /// A rule over the order of the closing steps and the accounts they post to
    /// ([`ClosingStep::posts_to`]): `build` refuses an application that breaks it (CONS-1).
    pub fn closing_order_rule(&mut self, rule: ClosingOrderRule) -> &mut Self {
        self.app().hooks.closing_order_rules.push(rule);
        self
    }

    /// The rule that gives the currency of a document's amounts and totals: the document journal
    /// (`doc.list`) shows a foreign-currency total with its code, and the generic print form writes
    /// it in that currency. The accounting layer supplies `engine::fx::document_currency`.
    pub fn document_currency(&mut self, rule: DocumentCurrencyFn) -> &mut Self {
        let app = self.app();
        if declare::one(app, "document_currency") {
            app.hooks.document_currency = Some(rule);
        }
        self
    }

    /// Says whether the analytics of a chart account are derived from its subconto, read as of the
    /// report date and never stored (the accounting layer's `DerivedOnly` ceiling,
    /// `engine::analytics::ceiling`). Reading analytics
    /// ([`crate::platform::ledger::query::Expr::Analytic`]) uses the derived records only on such
    /// an account.
    pub fn derived_analytics(&mut self, rule: DerivedAnalyticsFn) -> &mut Self {
        let app = self.app();
        if declare::one(app, "derived_analytics") {
            app.hooks.derived_analytics = Some(rule);
        }
        self
    }

    /// Registers the rule `code` that fills blank header fields marked
    /// [`crate::meta::FieldMeta::fill_on_save`]. The accounting core registers the «Основний
    /// договір» rule of a contract field (`engine::settlements::main_contract`), with the reason it
    /// gives when it leaves the field blank (the posting error). A code registered twice is a
    /// `build` error.
    pub fn save_fill(&mut self, code: &'static str, rule: crate::document::SaveFill) -> &mut Self {
        let app = self.app();
        if declare::one(app, &format!("save_fill:{code}")) {
            app.slot_mut::<crate::document::SaveFills>()
                .0
                .insert(code, rule);
        }
        self
    }

    /// Registers the rule `code` for the derived fields that name it
    /// ([`crate::meta::FieldMeta::derived`]). It gives its answer for the form around the field,
    /// and the registration says how to read `None` ([`crate::platform::meta::derived::or_gone`],
    /// `or_undecided`, `offers`). The layer that owns a rule registers it (the VAT core registers a
    /// row's VAT rate, settlements register a contract's kind and currency). A code registered
    /// twice is a `build` error, and so is a field naming a code nobody registered.
    pub fn derive_rule(
        &mut self,
        code: &'static str,
        rule: crate::platform::meta::derived::DeriveFn,
    ) -> &mut Self {
        let app = self.app();
        if declare::one(app, &format!("derive_rule:{code}")) {
            app.slot_mut::<crate::platform::meta::derived::DeriveRules>()
                .0
                .insert(code, rule);
        }
        self
    }

    /// The forced value of the derived fields with rule `code`
    /// ([`crate::platform::meta::derived::DeriveForces`]). It is asked before the rule, and its
    /// value overwrites a typed one. A code forced twice is a `build` error.
    pub fn derive_force(
        &mut self,
        code: &'static str,
        rule: crate::platform::meta::derived::ForceFn,
    ) -> &mut Self {
        let app = self.app();
        if declare::one(app, &format!("derive_force:{code}")) {
            app.slot_mut::<crate::platform::meta::derived::DeriveForces>()
                .0
                .insert(code, rule);
        }
        self
    }

    /// Registers a check-digit check for values of fields with a given semantic (the warnings of
    /// `FieldMeta::check`). The accounting core registers ЄДРПОУ, РНОКПП, ІПН and IBAN. Two checks
    /// for one semantic are a `build` error.
    pub fn field_check(
        &mut self,
        semantic: crate::meta::FieldSemantic,
        check: FieldCheckFn,
    ) -> &mut Self {
        let app = self.app();
        if app.hooks.field_checks.insert(semantic, check).is_some() {
            let text = crate::platform::declare::d02_unique::twice(
                &app.current_module,
                "перевірку поля",
                &format!("{semantic:?}"),
                None,
            );
            app.errors.push(text);
        }
        self
    }

    /// The composite type `C` ([`crate::typed::composite`]).
    pub fn composite<C: crate::typed::Composite>(&mut self) -> &mut Self {
        crate::platform::typed::composite::register_composite::<C>(self.app());
        self
    }

    /// A subconto kind (an account's analytics type) and how it keeps values ([`SubcontoMode`]:
    /// balances and turnovers, or turnovers only). There is no default.
    pub fn subconto_kind(
        &mut self,
        code: &str,
        label: &str,
        ref_type: Option<&str>,
        mode: SubcontoMode,
    ) -> &mut Self {
        let app = self.app();
        if !declare::unique(app, "subconto", code) {
            return self;
        }
        app.subconto_kinds.insert(
            code.to_string(),
            SubcontoKind {
                code: code.to_string(),
                label: label.to_string(),
                ref_type: ref_type.map(str::to_string),
                mode,
            },
        );
        self
    }

    /// An RPC method with raw JSON params (low-level: the methods of the application are use
    /// cases, [`ModuleBuilder::usecase`]). Its `access` is required: no default, even during the
    /// transition.
    pub fn rpc<F>(
        &mut self,
        name: &str,
        description: &str,
        access: crate::usecase::Access,
        handler: F,
    ) -> &mut Self
    where
        F: Fn(&mut WriteCtx<'_>, Value) -> Result<Value> + Send + Sync + 'static,
    {
        self.app().rpc_usecase(crate::usecase::RpcMethod::new(
            crate::usecase::raw_info(name, description, access),
            Arc::new(handler),
        ));
        self
    }

    /// A raw method with typed params and result (for the tests): params that do not
    /// deserialize give `-32602 Invalid params`.
    pub fn rpc_typed<P, R, F>(
        &mut self,
        name: &str,
        description: &str,
        access: crate::usecase::Access,
        handler: F,
    ) -> &mut Self
    where
        P: serde::de::DeserializeOwned,
        R: serde::Serialize,
        F: Fn(&mut WriteCtx<'_>, P) -> Result<R> + Send + Sync + 'static,
    {
        self.rpc(name, description, access, move |ctx, params| {
            let params = if params.is_null() {
                Value::Object(Default::default())
            } else {
                params
            };
            let p: P = serde_json::from_value(params).map_err(|e| {
                crate::error::Error::InvalidParams(crate::error::invalid_params_text(&e))
            })?;
            let r = handler(ctx, p)?;
            Ok(serde_json::to_value(r)?)
        })
    }

    /// A use-case method whose name is built at run time (one method per registered tax form): the
    /// crate makes it with [`crate::usecase::method_at_run_time`].
    pub fn rpc_usecase(&mut self, method: crate::usecase::RpcMethod) -> &mut Self {
        self.app().rpc_usecase(method);
        self
    }

    /// Adds derived fields to an organization's profile, which section visibility and the report
    /// builder read (`meta.sections`, [`crate::ReadCtx::org_profile`]). Hooks run in registration
    /// order. Only the core can hook here: this is not an extension point, and no module adds to
    /// the profile.
    pub fn org_profile_hook<F>(&mut self, hook: F) -> &mut Self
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
        self.app().hooks.org_profile_hooks.push(Arc::new(hook));
        self
    }

    /// Sets the hook that gives an organization's profile on a date, which the single applicability
    /// rule reads ([`crate::platform::app::builder::ProfileOnHook`]). Core only: the accounting
    /// core sets it once.
    pub fn profile_on_hook<F>(&mut self, hook: F) -> &mut Self
    where
        F: Fn(
                &crate::ctx::ReadCtx<'_>,
                &kernel::Id,
                chrono::NaiveDate,
            )
                -> Result<Option<Box<dyn crate::platform::meta::sections::ProfileFacts>>>
            + Send
            + Sync
            + 'static,
    {
        self.app().hooks.profile_on_hook = Some(Arc::new(hook));
        self
    }

    /// Registers the ledger mirror of a register whose rules are registered in their own order
    /// ([`crate::platform::integrity::Mirror::rule_of`]); `build` checks that each of them is
    /// registered.
    pub fn mirror_declared(&mut self, mirror: crate::platform::integrity::Mirror) -> &mut Self {
        super::module::push_mirror(self.app(), mirror);
        self
    }

    /// Registers a boxed ledger rule.
    pub fn invariant_boxed(&mut self, rule: Box<dyn Invariant>) -> &mut Self {
        super::module::push_rule(self.app(), rule);
        self
    }

    /// Places the type `code` of `kind` in a section. `build` applies it if the type is registered
    /// and declares no placements itself. The core places its own types this way (its default
    /// layout); a module places its types with `Menu::place`.
    pub fn place(
        &mut self,
        kind: ItemKind,
        code: &str,
        placement: crate::meta::Placement,
    ) -> &mut Self {
        super::module::place(self.app(), kind, code, placement);
        self
    }

    /// A problem of a registration that a crate above the engine finds (a tax form of `regforms`
    /// registered twice): [`AppBuilder::build`] fails with it, like a code registered twice
    /// (`Point::verify`).
    pub fn registration_error(&mut self, message: impl Into<String>) -> &mut Self {
        self.app().errors.push(message.into());
        self
    }
}
