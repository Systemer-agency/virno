//! Extension points: one mechanism for ports and open registries. A point is a type; its owner (the
//! core or a platform-level crate) declares it with [`CoreBuilder::point`], modules contribute to
//! it ([`ModuleBuilder::contribute`]) and readers take the contributions according to the point's
//! arity.
//!
//! **The arity is a type**, not a constant: [`One`] (≤ 1 contribution; exactly 1 if a consumer
//! `requires` it), [`Optional`] (0..1, `None` if the concept is absent), [`Many`] (0..N, in module
//! registration order, each with its module). So the compiler checks reads ([`App::service`] only
//! for a `One`, [`App::port`] only for an `Optional`, [`App::contributions`] only for a `Many`) and
//! the manifest (`requires` only for a `One`).
//!
//! A port is a point whose item is a trait:
//! `impl Point for dyn DebtSettlement { type Item = dyn DebtSettlement; … }`. Hence `P: ?Sized` in
//! every point parameter (the storage key is `TypeId::of::<P>()`, which accepts
//! `?Sized + 'static`). A data point is a marker:
// surface: the point ChartPatches: the standard chart patches that modules registered, each with
// its module (resolved from the modules' contributions to the point `ChartPatches`)
//! `pub struct ChartPatches; impl Point for ChartPatches { type Item = ChartPatch; … }`.
//!
//! **What `build` does with the points** ([`AppBuilder::build`]):
//! * a second contribution to a `One` or an `Optional` is finding D08 (an error; the first stays),
//!   reported at the contribution;
//! * a contribution to a point that no crate of the build declared means the point's owner is not
//!   in the build (a test of a module without `print`): it is finding D05 in `Report` mode, and the
//!   contribution is dropped;
//! * every declared point checks its contributions: [`Point::verify`] over a [`BuildView`]
//!   (read-only).
//!
//! **Platform points** (those owned by the platform layer itself, present in every application with
//! or without the accounting core, [`PLATFORM_POINTS`]) are declared by the builder. The accounting
//! core's points are declared by its module (`EngineModule`), and those of `print` and `regforms`
//! by their modules.

use std::any::{TypeId, type_name};
use std::collections::HashMap;
use std::marker::PhantomData;
use std::sync::Arc;

use indexmap::IndexMap;

use super::{App, AppBuilder, CoreBuilder, ModuleBuilder};
use crate::error::{Error, Result};
use crate::platform::acting::ModuleScope;
use crate::platform::declare::{Check, Finding, Findings, Mode};
use crate::platform::manifest::ModuleId;

/// At most one contribution; exactly one if a module requires the point.
pub struct One;
/// None or one contribution; none means the concept is absent.
pub struct Optional;
/// Any number of contributions, in registration order of the modules.
pub struct Many;

mod sealed {
    pub trait Sealed {}
    impl Sealed for super::One {}
    impl Sealed for super::Optional {}
    impl Sealed for super::Many {}
}

/// The arity of a point: [`One`], [`Optional`] or [`Many`] (sealed).
pub trait Arity: sealed::Sealed + 'static {
    /// The arity as a value (the generated table of the points, the findings).
    const KIND: ArityKind;
}

impl Arity for One {
    const KIND: ArityKind = ArityKind::One;
}

impl Arity for Optional {
    const KIND: ArityKind = ArityKind::Optional;
}

impl Arity for Many {
    const KIND: ArityKind = ArityKind::Many;
}

/// The arity of a point as a value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArityKind {
    One,
    Optional,
    Many,
}

impl ArityKind {
    /// `One`, `Optional`, `Many` (the generated table of the points).
    pub fn name(self) -> &'static str {
        match self {
            ArityKind::One => "One",
            ArityKind::Optional => "Optional",
            ArityKind::Many => "Many",
        }
    }

    /// At most one contribution.
    pub fn single(self) -> bool {
        match self {
            ArityKind::One | ArityKind::Optional => true,
            ArityKind::Many => false,
        }
    }
}

/// A point of contribution: a port (`dyn Trait`) or a registry of data (a marker type).
#[diagnostic::on_unimplemented(
    message = "`{Self}` is not a point of contribution",
    label = "not a `Point`",
    note = "a point is declared by its owner (the core, `print`, `regforms`): \
            `impl Point for dyn MyPort {{ type Item = dyn MyPort; type Arity = Optional; const NAME: &'static str = \"my_port\"; }}`"
)]
pub trait Point: 'static {
    /// What a contribution is: the trait of a port, the data of a registry.
    type Item: ?Sized + Send + Sync + 'static;
    /// [`One`], [`Optional`] or [`Many`].
    type Arity: Arity;
    /// The stable code of the point: `"debt_settlement"`, `"chart_patches"`.
    const NAME: &'static str;

    /// Checks the contributions once every module has registered (implemented by the point's
    /// owner): it sees the registrations only through `view` and writes nothing but findings. By
    /// default there is nothing to check.
    fn verify(_items: &[Contribution<Self::Item>], _view: &BuildView<'_>, _out: &mut Findings) {}

    /// Wraps a module's contribution for storage so that the code inside it runs as that module
    /// (the module table guard, [`crate::platform::acting`]). A port has its object wrapped
    /// ([`ModuleScope::wrap`], `#[engine_macros::scoped]` on the trait); for a data point whose
    /// item holds module functions, the owner wraps them with `scope.run`. By default the item is
    /// kept as given (data without code). Not called for contributions of the core and platform
    /// crates.
    fn scoped(item: Arc<Self::Item>, _scope: ModuleScope) -> Arc<Self::Item> {
        item
    }
}

/// A contribution to a point and the module that made it.
pub struct Contribution<T: ?Sized> {
    module: ModuleId,
    item: Arc<T>,
}

impl<T: ?Sized> Clone for Contribution<T> {
    fn clone(&self) -> Self {
        Contribution {
            module: self.module,
            item: Arc::clone(&self.item),
        }
    }
}

impl<T: ?Sized> Contribution<T> {
    /// The module that contributed (the builder sets it: a module cannot contribute as another).
    pub fn module(&self) -> ModuleId {
        self.module
    }

    /// What it contributed.
    pub fn item(&self) -> &T {
        &self.item
    }

    /// What it contributed, shared.
    pub fn item_arc(&self) -> &Arc<T> {
        &self.item
    }

    /// Runs `f` on the item as the module that contributed it (the module table guard,
    /// [`crate::platform::acting`]): functions inside a data point item (`fn` pointers such as a
    /// choice predicate or a document's input VAT rows) are the module's code wherever the point is
    /// read. Contributions of the core and platform crates run as the caller.
    pub(crate) fn run<'s, R>(&'s self, f: impl FnOnce(&'s T) -> R) -> R {
        match contributor_scope(self.module) {
            Some(m) => crate::platform::acting::as_module(m, || f(&self.item)),
            None => f(&self.item),
        }
    }
}

/// The module whose code a contribution of `module` runs as ([`Contribution::run`]); `None` for the
/// core, a platform crate or no module.
pub(crate) fn contributor_scope(module: ModuleId) -> Option<ModuleId> {
    (module != ModuleId::NONE && !crate::platform::declare::CORE_MODULES.contains(&module.as_str()))
        .then_some(module)
}

/// A declared point: its code, its arity and the module that declared it (its owner).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PointInfo {
    pub name: &'static str,
    pub arity: ArityKind,
    /// The module that declared it: `engine` for the points of the platform and of the
    /// accounting core, `print`, `regforms`.
    pub owner: ModuleId,
    /// The Rust type of the point (`dyn engine::…::DebtSettlement`, `engine::…::ChartPatches`).
    pub type_name: &'static str,
}

impl PointInfo {
    /// Whether the point is a port: its item is a trait (`impl Point for dyn Trait`).
    pub fn is_port(&self) -> bool {
        self.type_name.starts_with("dyn ")
    }
}

/// A declared point and the check of its contributions.
pub(crate) struct Declared {
    pub key: TypeId,
    pub info: PointInfo,
    pub verify: fn(&BuildView<'_>, &mut Findings),
}

/// The declared points, in the order of their declaration (a slot of the builder and the app).
#[derive(Default)]
pub(crate) struct Points(pub Vec<Declared>);

/// The contributions to the point `P`, in registration order (a slot keyed by this type).
pub(crate) struct Store<P: ?Sized + Point> {
    pub items: Vec<Contribution<P::Item>>,
    _point: PhantomData<fn() -> *const P>,
}

impl<P: ?Sized + Point> Default for Store<P> {
    fn default() -> Self {
        Store {
            items: Vec::new(),
            _point: PhantomData,
        }
    }
}

/// A point that some module contributed to, regardless of its type: what `build` needs to check
/// that it is declared and to drop its contributions if it is not.
pub(crate) struct Contributed {
    pub name: &'static str,
    /// The slot key of its [`Store`].
    pub store: TypeId,
}

/// Every contribution, in registration order: `(point, module)`, and the points contributed to
/// (a slot of the builder and the app).
#[derive(Default)]
pub(crate) struct Contributions {
    pub points: IndexMap<TypeId, Contributed>,
    pub log: Vec<(TypeId, ModuleId)>,
}

/// What a module may read from the registrations while a point checks its contributions
/// ([`Point::verify`]): the metadata, the manifests and the contributions to the points, all
/// read-only.
pub struct BuildView<'a> {
    app: &'a AppBuilder,
}

impl<'a> BuildView<'a> {
    pub(crate) fn new(app: &'a AppBuilder) -> Self {
        BuildView { app }
    }

    /// The metadata of the catalog type `code` (with the fields the catalog extensions of the
    /// modules add).
    pub fn catalog_meta(&self, code: &str) -> Option<&'a crate::meta::CatalogTypeMeta> {
        self.app.catalogs.get(code).map(|e| &e.meta)
    }

    /// The descriptions of the norms the modules declare (`m.norms(..)`).
    pub fn norm_defs(&self) -> &'a [crate::platform::ledger::norms::NormDef] {
        &self.app.hooks.norm_defs
    }

    /// The built-in versions of the norms, checked by `build` (`norm_data::settle`).
    pub fn builtin_norm_versions(
        &self,
    ) -> &'a [crate::platform::ledger::norm_data::BuiltinVersion] {
        &self.app.hooks.norm_builtin
    }

    /// The metadata of the document type `code`.
    pub fn document_meta(&self, code: &str) -> Option<&'a crate::meta::DocumentTypeMeta> {
        self.app.documents.get(code).map(|e| &e.meta)
    }

    /// The metadata of every document type, in the order of registration.
    pub fn document_metas(&self) -> impl Iterator<Item = &'a crate::meta::DocumentTypeMeta> + 'a {
        self.app.documents.values().map(|e| &e.meta)
    }

    /// Whether the register (accumulation) `code` is registered.
    pub fn has_register(&self, code: &str) -> bool {
        self.app.registers.contains_key(code)
    }

    /// Whether the report `code` is registered.
    pub fn has_report(&self, code: &str) -> bool {
        self.app.reports.contains_key(code)
    }

    /// The definition of accumulation register `code`.
    pub fn register_def(
        &self,
        code: &str,
    ) -> Option<&'a crate::platform::ledger::registers::RegisterDef> {
        self.app.registers.get(code)
    }

    /// The ledger mirrors of the registers, in declaration order.
    pub fn mirrors(&self) -> &'a [crate::platform::integrity::Mirror] {
        &self.app.mirrors
    }

    /// Applies the modules' chart patches ([`ChartPatches`]) to `accounts`, in their order (a patch
    /// that does not apply is a `build` error anyway).
    pub fn patch_chart(&self, accounts: &mut [crate::platform::ledger::accounts::Account]) {
        if let Some(p) = self
            .app
            .slot_ref::<crate::platform::ledger::accounts::ChartPatches>()
        {
            p.apply(accounts);
        }
    }

    /// Menu processors, in registration order (each one's module is `ProcessorMeta::module`): the
    /// `regform` kind puts a form into the bricks of the sections that hold the forms screen of its
    /// module.
    pub fn processors(
        &self,
    ) -> impl Iterator<Item = &'a crate::platform::meta::sections::ProcessorMeta> + 'a {
        self.app.processors.values()
    }

    /// The manifests of the modules, in registration order.
    pub fn manifests(&self) -> &'a [crate::platform::manifest::Manifest] {
        &self.app.manifests
    }

    /// The pages of help the modules registered ([`crate::platform::help_pages::HelpPage`]), in
    /// registration order: the composition root names them among the titles of the help.
    // surface: the pages of help of the modules while the application is built, for the titles of
    // the help the composition root registers
    pub fn module_help_pages(&self) -> &'a [crate::platform::help_pages::HelpPage] {
        self.app
            .slot_ref::<crate::platform::help_pages::HelpPages>()
            // saturate: no module registered a page, so there are none
            .map_or(&[], |p| p.0.as_slice())
    }

    /// The contributions to the point `Q`, in registration order (of any arity: the owner of a
    /// point checks them all).
    pub fn contributions<Q: ?Sized + Point>(&self) -> &'a [Contribution<Q::Item>] {
        self.app.contributed::<Q>()
    }
}

/// The platform layer's points. The builder declares them itself, so every application has them,
/// and the core owns each one. They are listed in this order in [`App::points`], before the points
/// that modules declare.
const PLATFORM_POINTS: &[fn() -> Declared] = &[
    platform::<BuildChecks>,
    platform::<ChoicePredicates>,
    platform::<ChoicePredicateLabels>,
    platform::<ChartPatches>,
    platform::<NormFamilies>,
    platform::<crate::platform::explain::rules::CalcRules>,
    platform::<dyn crate::platform::explain::Explanations>,
    platform::<crate::platform::api::openrpc::DiscoveryExtensions>,
    platform::<PrintMethods>,
    platform::<DemoMethods>,
    platform::<crate::platform::demo::DemoMembers>,
    platform::<dyn crate::platform::demo::DemoSessions>,
    platform::<dyn crate::platform::meta::base_date::WorkCalendar>,
    // the permission points
    platform::<crate::platform::access::Specials>,
    platform::<crate::platform::access::Bricks>,
    platform::<crate::platform::access::RoleSeeds>,
    platform::<crate::platform::access::Grants>,
    // The seeded role set (the open version).
    platform::<crate::platform::access::RoleSets>,
];

/// The declaration of platform point `P`, owned by the core.
fn platform<P: ?Sized + Point>() -> Declared {
    declared::<P>(ModuleId::ENGINE)
}

/// The declaration of `P` owned by `owner`.
fn declared<P: ?Sized + Point>(owner: ModuleId) -> Declared {
    Declared {
        key: TypeId::of::<P>(),
        info: PointInfo {
            name: P::NAME,
            arity: <P::Arity as Arity>::KIND,
            owner,
            type_name: type_name::<P>(),
        },
        verify: verify_point::<P>,
    }
}

/// Runs [`Point::verify`] of `P` over its contributions.
fn verify_point<P: ?Sized + Point>(view: &BuildView<'_>, out: &mut Findings) {
    P::verify(view.contributions::<P>(), view, out);
}

impl CoreBuilder<'_> {
    /// Declares point `P`, owned by the declaring module (only the core and platform-level crates
    /// declare points). A point declared twice, by type or by [`Point::NAME`], is a D02 finding;
    /// the first declaration stays.
    pub fn point<P: ?Sized + Point>(&mut self) -> &mut Self {
        // Each type has one name, so a second declaration of a name, for the same point or another,
        // is the repeat.
        let app = self.app();
        if !crate::platform::declare::unique(app, "point", P::NAME) {
            return self;
        }
        let owner = app.current_id();
        app.slot_mut::<Points>().0.push(declared::<P>(owner));
        self
    }
}

impl CoreBuilder<'_> {
    /// The scope of the crate being registered, for its own tables (the module table guard,
    /// [`crate::platform::acting`]). A platform crate whose functions other crates call
    /// (`regforms::journal`) uses it to run them as itself. Only the core and platform crates have
    /// a `CoreBuilder`; a module gets no scope but its own.
    pub fn table_scope(&self) -> ModuleScope {
        ModuleScope::of(self.app_ref().current_id())
    }
}

impl CoreBuilder<'_> {
    /// What the registrations so far are, read only: the crates of the platform read the
    /// contributions to their points outside `verify` (`regforms` registers the forms in the
    /// catalog of the API).
    pub fn view(&self) -> BuildView<'_> {
        BuildView::new(self.app_ref())
    }
}

/// What a value contributed to point `Self` becomes: the point's item, shared. A data point
/// (`type Item = ChartPatch`) takes its item as is. A port (`type Item = dyn Trait`) and a function
/// point (`dyn Fn(…)`) take any value of the trait; the point's owner declares that next to the
/// point (the accounting core's `port!`):
/// `impl<T: DebtSettlement + 'static> Accepts<T> for dyn DebtSettlement`, a coercion the compiler
/// cannot make in a generic function.
#[diagnostic::on_unimplemented(
    message = "`{T}` cannot be contributed to the point `{Self}`",
    label = "not an item of this point",
    note = "a port takes a value of its trait, a registry of data — its item; an `Arc` already made goes to `contribute_arc`"
)]
pub trait Accepts<T>: Point {
    /// Builds the point's item from `value`.
    fn item(value: T) -> Arc<Self::Item>;
}

impl<P: ?Sized + Point<Item = T>, T: Send + Sync + 'static> Accepts<T> for P {
    fn item(value: T) -> Arc<T> {
        Arc::new(value)
    }
}

/// A value contributed to the point `P` ([`ModuleBuilder::contribute`]): any `T` the point
/// [`Accepts`].
pub trait IntoItem<P: ?Sized + Point> {
    /// Converts `self` into an item of `P`.
    fn into_item(self) -> Arc<P::Item>;
}

impl<P: ?Sized + Accepts<T>, T> IntoItem<P> for T {
    fn into_item(self) -> Arc<P::Item> {
        P::item(self)
    }
}

impl ModuleBuilder<'_> {
    /// Contributes `item` to point `P` as this module, e.g. to a port with
    /// `m.contribute::<dyn DebtSettlement>(FinanceService)` or to a registry with
    /// `m.contribute::<ChartPatches>(patch)`; the builder shares it. A second contribution to a
    /// `One` or an `Optional` is `build` error D08; a contribution to a point whose owner is not in
    /// the build is dropped with finding D05 (`Report`).
    // surface: Contributes `item` to the point `P` as this module
    pub fn contribute<P: ?Sized + Point>(&mut self, item: impl IntoItem<P>) -> &mut Self {
        self.contribute_arc::<P>(item.into_item())
    }

    /// [`ModuleBuilder::contribute`] of an item shared already: one value contributed to two
    /// points (`let s = Arc::new(Service); m.contribute_arc::<dyn A>(s.clone())
    /// .contribute_arc::<dyn B>(s)`).
    // surface: [`ModuleBuilder::contribute`] of an item shared already
    pub fn contribute_arc<P: ?Sized + Point>(&mut self, item: Arc<P::Item>) -> &mut Self {
        let module = self.app.current_id();
        // The first contribution to a single-contribution point claims it; a second is D08 (the
        // first stays).
        if <P::Arity as Arity>::KIND.single() && !crate::platform::declare::one(self.app, P::NAME) {
            return self;
        }
        // The code of the contribution runs as the module that made it ([`Point::scoped`]).
        let item = match self.app.registering_module() {
            Some(m) => P::scoped(item, ModuleScope::of(m)),
            None => item,
        };
        let key = TypeId::of::<P>();
        let book = self.app.slot_mut::<Contributions>();
        book.points.entry(key).or_insert(Contributed {
            name: P::NAME,
            store: TypeId::of::<Store<P>>(),
        });
        book.log.push((key, module));
        self.app
            .slot_mut::<Store<P>>()
            .items
            .push(Contribution { module, item });
        self
    }
}

impl AppBuilder {
    /// The identity of the module being registered (none outside a module: the composition
    /// root, a test).
    pub(crate) fn current_id(&self) -> ModuleId {
        self.current_id_of(&self.current_module)
    }

    /// The ID of the registered module `code` ([`ModuleId::NONE`] if there is none).
    pub(crate) fn current_id_of(&self, code: &str) -> ModuleId {
        match self.manifests.iter().find(|m| m.code == code) {
            Some(m) => m.id(),
            None => ModuleId::NONE,
        }
    }

    /// The contributions to `P` made so far, in registration order (the core reads its points
    /// while it builds).
    pub(crate) fn contributed<P: ?Sized + Point>(&self) -> &[Contribution<P::Item>] {
        match self.slot_ref::<Store<P>>() {
            Some(s) => &s.items,
            None => &[],
        }
    }

    /// Whether a module contributed to the point keyed `key` (a required point of a manifest).
    pub(crate) fn has_contribution(&self, key: TypeId) -> bool {
        self.slot_ref::<Contributions>()
            .is_some_and(|b| b.points.contains_key(&key))
    }

    /// Whether a module registered so far contributes to the point `P` (a provider of a port).
    pub(crate) fn provides<P: ?Sized + Point>(&self) -> bool {
        !self.contributed::<P>().is_empty()
    }

    /// Prepares the points at the start of `build`: declares the platform points and drops, with
    /// finding D05 (`Report`: the point's owner is not in the build), contributions to points that
    /// no crate of the build declared.
    pub(crate) fn settle_points(&mut self) {
        {
            let own: Vec<Declared> = std::mem::take(&mut self.slot_mut::<Points>().0);
            let mut all: Vec<Declared> = Vec::new();
            for d in PLATFORM_POINTS.iter().map(|p| p()) {
                if own.iter().any(|o| o.key == d.key) {
                    continue;
                }
                // A crate's point named like a platform point: point codes are unique
                // (`CoreBuilder::point` claims them, but platform points are not claimed there), so
                // it is D02, like a repeat among the declared points.
                if let Some(o) = own.iter().find(|o| o.info.name == d.info.name) {
                    crate::platform::declare::push_as(
                        self,
                        Check::D02,
                        Mode::Error,
                        o.info.owner.as_str(),
                        format!("point:{}", d.info.name),
                        format!(
                            "точку внеску «{}» оголошено двічі: модулями «{}» і «{}»",
                            d.info.name, d.info.owner, o.info.owner
                        ),
                    );
                }
                all.push(d);
            }
            all.extend(own);
            self.slot_mut::<Points>().0 = all;
        }
        let declared: Vec<TypeId> = self.slot_mut::<Points>().0.iter().map(|d| d.key).collect();
        // The signals that need a point (`SignalMeta::with_point`) whose owner is not in the build.
        let signals = std::mem::take(
            &mut self
                .slot_mut::<crate::platform::review::ReviewRegistry>()
                .signals,
        );
        let mut counted = Vec::with_capacity(signals.len());
        for s in signals {
            match s.meta.point {
                Some((key, name)) if !declared.contains(&key) => {
                    let module = s.meta.owner.clone();
                    crate::platform::declare::push_as(
                        self,
                        Check::D05,
                        crate::platform::declare::d05_refs::FOREIGN,
                        &module,
                        format!("signal:{}", s.meta.code),
                        format!(
                            "сигнал «{}» читає точку «{name}»: її власника немає в збірці",
                            s.meta.code
                        ),
                    );
                }
                _ => counted.push(s),
            }
        }
        self.slot_mut::<crate::platform::review::ReviewRegistry>()
            .signals = counted;
        let book = std::mem::take(self.slot_mut::<Contributions>());
        let mut kept = Contributions::default();
        for (key, module) in book.log {
            let Some(point) = book.points.get(&key) else {
                continue;
            };
            if declared.contains(&key) {
                kept.log.push((key, module));
                continue;
            }
            crate::platform::declare::push_as(
                self,
                Check::D05,
                crate::platform::declare::d05_refs::FOREIGN,
                module.as_str(),
                format!("point:{}", point.name),
                format!(
                    "внесок у точку «{}»: точку не оголошено — її власника немає в збірці",
                    point.name
                ),
            );
        }
        for (key, point) in book.points {
            if declared.contains(&key) {
                kept.points.insert(key, point);
            } else {
                self.extensions.remove(&point.store);
            }
        }
        // Port providers (`App::port_providers`): contributions to declared points whose item is a
        // trait.
        let ports: Vec<(TypeId, &'static str)> = self
            .slot_mut::<Points>()
            .0
            .iter()
            .filter(|d| d.info.is_port())
            .map(|d| (d.key, d.info.type_name))
            .collect();
        let providers = kept
            .log
            .iter()
            .filter_map(|(key, module)| {
                ports.iter().find(|(k, _)| k == key).map(|(_, port)| {
                    crate::platform::ports::PortProvider {
                        port,
                        module: module.as_str().to_string(),
                    }
                })
            })
            .collect();
        self.slot_mut::<crate::platform::ports::PortProviders>().0 = providers;
        *self.slot_mut::<Contributions>() = kept;
    }

    /// Every declared point checks its contributions ([`Point::verify`]).
    pub(crate) fn verify_points(&self, out: &mut Findings) {
        let Some(points) = self.slot_ref::<Points>() else {
            return;
        };
        let view = BuildView::new(self);
        for d in &points.0 {
            (d.verify)(&view, out);
        }
    }
}

impl App {
    /// The declared points, in the order of their declaration ([`CoreBuilder::point`]; the points
    /// of the platform first).
    pub fn points(&self) -> Vec<&PointInfo> {
        match self.slot::<Points>() {
            Some(p) => p.0.iter().map(|d| &d.info).collect(),
            None => Vec::new(),
        }
    }

    /// The modules that contributed to the declared point `name`, in registration order.
    pub fn contributors(&self, name: &str) -> Vec<ModuleId> {
        let Some(book) = self.slot::<Contributions>() else {
            return Vec::new();
        };
        book.log
            .iter()
            .filter(|(key, _)| book.points.get(key).is_some_and(|p| p.name == name))
            .map(|(_, module)| *module)
            .collect()
    }

    /// The contributions to `P`, for any arity (the readers below check the arity).
    fn stored<P: ?Sized + Point>(&self) -> &[Contribution<P::Item>] {
        match self.slot::<Store<P>>() {
            Some(s) => &s.items,
            None => &[],
        }
    }

    /// Service `P` (a [`One`] point): its single contribution. A missing contribution is an
    /// internal error: a module that reads a service declares it in its manifest (`requires`), so
    /// `build` already fails without the contribution. Only an undeclared consumer can get here
    /// (`cargo xtask check-deps ports` finds such reads).
    pub fn service<P: ?Sized + Point<Arity = One>>(&self) -> Result<&P::Item> {
        match self.stored::<P>().first() {
            Some(c) => Ok(c.item()),
            None => Err(no_service(P::NAME)),
        }
    }

    /// Service `P` if the build has it. Core only: for shared core code that works without the
    /// provider (a document's cost estimate without the inventory module). A module reads a service
    /// with [`App::service`] and `requires` it.
    pub(crate) fn service_if_any<P: ?Sized + Point<Arity = One>>(&self) -> Option<&P::Item> {
        self.stored::<P>().first().map(Contribution::item)
    }

    /// Optional point `P` ([`Optional`]): its contribution, or `None` if the concept is absent from
    /// this build (no module provides it).
    pub fn port<P: ?Sized + Point<Arity = Optional>>(&self) -> Option<&P::Item> {
        self.stored::<P>().first().map(Contribution::item)
    }

    /// [`App::port`] as a shared pointer.
    pub fn port_arc<P: ?Sized + Point<Arity = Optional>>(&self) -> Option<&Arc<P::Item>> {
        self.stored::<P>().first().map(Contribution::item_arc)
    }

    /// The contributions to `P` ([`Many`]), in module registration order, each with its module;
    /// empty if no module contributes.
    pub fn contributions<P: ?Sized + Point<Arity = Many>>(&self) -> &[Contribution<P::Item>] {
        self.stored::<P>()
    }
}

/// The error for reading a service that has no contribution ([`App::service`]).
pub(crate) fn no_service(name: &str) -> Error {
    Error::internal(format!(
        "точка «{name}» без внеску: модуль не оголосив requires"
    ))
}

/// A finding of a point about a contribution (for [`Point::verify`]): `D02 [vat] …`.
impl Findings {
    /// Adds finding `check` about `subject` of module `module`, in the check's mode (its default
    /// part; D10 is an error).
    pub fn add(
        &mut self,
        check: Check,
        module: ModuleId,
        subject: impl Into<String>,
        body: impl std::fmt::Display,
    ) {
        self.add_in(check, check.default_mode(), module, subject, body);
    }

    /// [`Findings::add`] in the mode `mode`.
    pub fn add_in(
        &mut self,
        check: Check,
        mode: Mode,
        module: ModuleId,
        subject: impl Into<String>,
        body: impl std::fmt::Display,
    ) {
        self.push(Finding {
            check,
            module: module.as_str().to_string(),
            subject: subject.into(),
            text: format!("{} [{module}] {body}", check.code()),
            mode,
        });
    }
}

// The platform layer's points ([`PLATFORM_POINTS`]). At the start of `build`, the core resolves
// from their contributions, in registration order, the registries it reads while building (choice
// predicates, chart patches, parameter families, the print and demo data methods), and checks them.

/// A module's check of the registrations at application build time (`build_step` stays with the
/// core): it reads them through the view and adds its problems, each one a `build` error.
pub type BuildCheck = dyn Fn(&BuildView<'_>, &mut Vec<String>) + Send + Sync;

/// Module registration checks ([`BuildCheck`]), run in contribution order once every module has
/// registered (mod-migration checks its dictionaries against the cards).
pub struct BuildChecks;

// surface: the point BuildChecks: module registration checks ([`BuildCheck`]), run in contribution
// order once every module has registered (mod-migration)
impl Point for BuildChecks {
    type Item = BuildCheck;
    type Arity = Many;
    const NAME: &'static str = "build_checks";
}

impl<F: Fn(&BuildView<'_>, &mut Vec<String>) + Send + Sync + 'static> Accepts<F> for BuildChecks {
    fn item(value: F) -> Arc<BuildCheck> {
        Arc::new(value)
    }
}

/// Choice predicates (e.g. payroll's `@employedOn`); codes are unique.
pub struct ChoicePredicates;

// surface: the point ChoicePredicates: choice predicates (payroll's `@employedOn`)
impl Point for ChoicePredicates {
    type Item = crate::choice::ChoicePredicate;
    type Arity = Many;
    const NAME: &'static str = "choice_predicates";
}

/// The labels of the coded arguments of a predicate of the choice: `(predicate, [(value,
/// label)])`; one set per predicate.
pub struct ChoicePredicateLabels;

/// The item of [`ChoicePredicateLabels`]: a predicate code and the labels of its values.
pub struct PredicateLabels {
    pub code: String,
    pub labels: &'static [(&'static str, &'static str)],
}

// surface: the point ChoicePredicateLabels: labels for the coded arguments of a choice predicate
impl Point for ChoicePredicateLabels {
    type Item = PredicateLabels;
    type Arity = Many;
    const NAME: &'static str = "choice_predicate_labels";
}

/// The patches of the standard chart the core seeds ([`crate::accounts::ChartPatch`]), applied
/// in the order of the contributions (the patched chart is `crate::accounts::ChartPatches`).
pub struct ChartPatches;

// surface: the point ChartPatches: patches of the standard chart that the core seeds
impl Point for ChartPatches {
    type Item = crate::platform::ledger::accounts::ChartPatch;
    type Arity = Many;
    const NAME: &'static str = "chart_patches";

    /// Two modules patching one account: D02 (the order of its subconto is data).
    fn verify(items: &[Contribution<Self::Item>], _view: &BuildView<'_>, out: &mut Findings) {
        crate::platform::declare::d02_unique::chart_patches(items, out);
    }
}

/// Families of norm codes built from a pattern (`statements.eur_avg_rate_<year>`).
pub struct NormFamilies;

/// The item of [`NormFamilies`]: the family's code prefix, the shared description of its codes
/// (listed by `norms.list` with the prefix) and which codes under the prefix are members. A family
/// describes only codes under its prefix ([`NormFamily::describe`]), and two families with nested
/// prefixes are D02, so a code has at most one family regardless of module order.
#[derive(Clone, Copy)]
pub struct NormFamily {
    /// The prefix of every code of the family (`statements.eur_avg_rate_`).
    pub prefix: &'static str,
    /// The description of every code of the family (its `code` is the pattern,
    /// `statements.eur_avg_rate_<рік>`).
    pub def: crate::platform::ledger::norms::NormDef,
    /// Whether a code under the prefix is a code of the family.
    pub member: fn(&str) -> bool,
}

impl NormFamily {
    /// The family of the codes under `prefix` that `member` accepts, described by `def`.
    pub const fn new(
        prefix: &'static str,
        def: crate::platform::ledger::norms::NormDef,
        member: fn(&str) -> bool,
    ) -> Self {
        NormFamily {
            prefix,
            def,
            member,
        }
    }

    /// The description of `code` if it belongs to the family.
    pub fn describe(&self, code: &str) -> Option<crate::platform::ledger::norms::NormDef> {
        (code.starts_with(self.prefix) && (self.member)(code)).then_some(self.def)
    }
}

// surface: the point NormFamilies: families of norm codes built from a pattern
// (`statements.eur_avg_rate_<year>`)
impl Point for NormFamilies {
    type Item = NormFamily;
    type Arity = Many;
    const NAME: &'static str = "norm_families";

    /// Two families of nested prefixes: D02.
    fn verify(items: &[Contribution<Self::Item>], _view: &BuildView<'_>, out: &mut Findings) {
        crate::platform::declare::d02_unique::norm_families(items, out);
    }
}

/// Two methods by name: of print (`print.document`, `print.catalogItem`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MethodPair(pub String, pub String);

/// The methods that print a document and a catalog item: without them the printable types
/// have no command `PRINT` (the crate `print` contributes).
pub struct PrintMethods;

// surface: the point PrintMethods: the methods that print a document and a catalog item
impl Point for PrintMethods {
    type Item = MethodPair;
    type Arity = Optional;
    const NAME: &'static str = "print_methods";
}

/// The demo data module's methods. Without them `system.reset {seedDemo}` answers «Модуль
/// демо-даних не підключено». The server (`infobase.create {template}`, `ledgerd seed-demo`, the
/// demo images, the print samples) seeds through them without naming the module.
pub struct DemoMethods;

/// The item of [`DemoMethods`]: the demo data module's methods by name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DemoSeeder {
    /// The seeder: `{template?, year?, volume?, through?, months?}`.
    pub seed: String,
    /// The list of the templates: `[{code, available, …}]` or `{templates: […]}`.
    pub templates: String,
    /// The method for the next steps of a volume database: `{through?, months?, budgetMs?}`; `None`
    /// if the module seeds no volume databases.
    pub extend: Option<String>,
}

impl DemoSeeder {
    /// Whether `method` is one of the seeder methods that run parts of the demo templates (seeding
    /// and its next steps, not the template list).
    pub fn runs_parts(&self, method: &str) -> bool {
        self.seed == method || self.extend.as_deref() == Some(method)
    }
}

// surface: the point DemoMethods: the methods of the demo data module
impl Point for DemoMethods {
    type Item = DemoSeeder;
    type Arity = Optional;
    const NAME: &'static str = "demo_methods";
}

impl AppBuilder {
    /// The registries of the platform from their points, at the start of `build` (see above).
    pub(crate) fn resolve_platform_points(&mut self) {
        // A repeat is D02 and the first contribution stays.
        let mut first: HashMap<String, ModuleId> = HashMap::new();
        for c in self.contributed::<ChoicePredicates>().to_vec() {
            let predicate = *c.item();
            if let Some(a) = first.get(predicate.code) {
                let body = format!(
                    "предикат вибору «@{}» оголошено двічі: модулями «{a}» і «{}»",
                    predicate.code,
                    c.module()
                );
                let subject = format!("choice_predicate:{}", predicate.code);
                crate::platform::declare::push_as(
                    self,
                    Check::D02,
                    Mode::Error,
                    c.module().as_str(),
                    subject,
                    body,
                );
                continue;
            }
            first.insert(predicate.code.to_string(), c.module());
            self.choice_predicates
                .insert(predicate.code.to_string(), predicate);
            if let Some(m) = contributor_scope(c.module()) {
                self.choice_predicate_modules
                    .insert(predicate.code.to_string(), m);
            }
        }
        let mut first: HashMap<String, ModuleId> = HashMap::new();
        for c in self.contributed::<ChoicePredicateLabels>().to_vec() {
            let PredicateLabels { code, labels } = c.item();
            if let Some(a) = first.get(code) {
                let body = format!(
                    "підписи предиката вибору «@{code}» оголошено двічі: модулями «{a}» і «{}»",
                    c.module()
                );
                crate::platform::declare::push_as(
                    self,
                    Check::D02,
                    Mode::Error,
                    c.module().as_str(),
                    format!("choice_predicate_labels:{code}"),
                    body,
                );
                continue;
            }
            first.insert(code.clone(), c.module());
            self.choice_predicate_values.insert(code.clone(), labels);
        }
        let patches: Vec<(crate::platform::ledger::accounts::ChartPatch, String)> = self
            .contributed::<ChartPatches>()
            .iter()
            .map(|c| (c.item().clone(), c.module().as_str().to_string()))
            .collect();
        if !patches.is_empty() {
            self.slot_mut::<crate::platform::ledger::accounts::ChartPatches>()
                .0
                .extend(patches);
        }
        let families: Vec<(NormFamily, String)> = self
            .contributed::<NormFamilies>()
            .iter()
            .map(|c| (*c.item(), c.module().as_str().to_string()))
            .collect();
        for (family, module) in families {
            self.hooks.norm_def_families.push(family);
            self.hooks.norm_family_owners.push(module);
        }
        self.hooks.print_methods = self
            .contributed::<PrintMethods>()
            .first()
            .map(|c| (c.item().0.clone(), c.item().1.clone()));
        let demo = self
            .contributed::<DemoMethods>()
            .first()
            .map(|c| (c.item().clone(), c.module()));
        if let Some((seeder, module)) = &demo {
            self.check_demo_methods(seeder, module.as_str());
        }
        self.hooks.demo_methods = demo.map(|(seeder, _)| seeder);
        self.widen_demo_holds();
        crate::platform::explain::rules::resolve(self);
    }
}

impl AppBuilder {
    /// The methods named in [`DemoMethods`] must belong to the module that filled the point, or
    /// `build` fails. The engine widens the hold of the seeder's methods to `LONG_DEMO_PART`, so a
    /// module naming another module's (or a core) method would give it a long class that no module
    /// may name.
    fn check_demo_methods(&mut self, seeder: &DemoSeeder, module: &str) {
        let named = [
            Some(&seeder.seed),
            Some(&seeder.templates),
            seeder.extend.as_ref(),
        ];
        for name in named.into_iter().flatten() {
            let owner = self.rpc.get(name).map(|m| m.ext().module.clone());
            if owner.as_deref() != Some(module) {
                let whose = owner.map_or_else(
                    || "такого методу в збірці немає".to_string(),
                    |o| format!("його реєструє «{o}»"),
                );
                self.errors.push(format!(
                    "модуль «{module}»: точка «{}» називає метод «{name}», а {whose} — у точці лише методи модуля, що її заповнив: рушій розширює їм клас тримання до частини демо-даних",
                    DemoMethods::NAME
                ));
            }
        }
    }

    /// The demo seeder methods run parts of the templates, so each of their steps holds the writer
    /// as a part does (`LONG_DEMO_PART`, widened by the engine in
    /// `crate::platform::demo::Demo::run_part`). Their `x-hold` is therefore derived here, from the
    /// point, not declared: the jobs declare a step, and a module names no long class
    /// (`engine-seal`: `long_hold_in_module`).
    fn widen_demo_holds(&mut self) {
        let Some(seeder) = self.hooks.demo_methods.clone() else {
            return;
        };
        let part = crate::usecase::Hold::Long(crate::usecase::LongHold::DEMO_PART);
        for name in [Some(&seeder.seed), seeder.extend.as_ref()]
            .into_iter()
            .flatten()
        {
            self.rpc
                .change_ext(name, |ext| ext.hold = ext.hold.wider(part));
        }
    }

    /// Runs the contributions to [`BuildChecks`] in their order: their problems are errors of
    /// `build`.
    pub(crate) fn run_build_checks(&self, errors: &mut Vec<String>) {
        let view = BuildView::new(self);
        for c in self.contributed::<BuildChecks>() {
            let mut own = Vec::new();
            (c.item())(&view, &mut own);
            errors.extend(own);
        }
    }
}

/// A point item that a document type's module gives per type (a document's input VAT rows, the
/// goods of a conditional supply, the group of a daily tax invoice): one per type. The type is
/// given by its marker (`ByDocType::of::<ConsignmentReport>(input_vat)`), not a string: a code with
/// a typo does not compile, and neither does a catalog marker.
///
/// ```
/// engine::document_kind!(Receipt = "shop_receipt");
/// let rows = engine::app::ByDocType::of::<Receipt>(1u8);
/// assert_eq!(rows.doc_type(), "shop_receipt");
/// ```
///
/// ```compile_fail
/// engine::catalog_kind!(Shop = "shop");
/// let _ = engine::app::ByDocType::of::<Shop>(1u8);
/// ```
pub struct ByDocType<F> {
    doc_type: &'static str,
    item: F,
}

impl<F> ByDocType<F> {
    /// The item for the document type of marker `K`.
    pub fn of<K: crate::typed::Kind>(item: F) -> Self {
        const {
            assert!(
                matches!(K::TARGET, crate::typed::RefTarget::Document),
                "ByDocType::of takes the marker of a document type"
            )
        };
        ByDocType {
            doc_type: K::CODE,
            item,
        }
    }

    /// The code of the document type.
    pub fn doc_type(&self) -> &'static str {
        self.doc_type
    }

    /// The item.
    pub fn item(&self) -> &F {
        &self.item
    }
}

/// The item of `doc_type` among the contributions (one per type: [`verify_doc_types`]).
pub fn by_doc_type<'a, F>(items: &'a [Contribution<ByDocType<F>>], doc_type: &str) -> Option<&'a F>
where
    F: Send + Sync + 'static,
{
    by_doc_type_of(items, doc_type).map(|c| c.item().item())
}

/// The contribution of [`by_doc_type`]: its function runs as its module
/// ([`Contribution::run`]).
pub(crate) fn by_doc_type_of<'a, F>(
    items: &'a [Contribution<ByDocType<F>>],
    doc_type: &str,
) -> Option<&'a Contribution<ByDocType<F>>>
where
    F: Send + Sync + 'static,
{
    items.iter().find(|c| c.item().doc_type == doc_type)
}

/// Checks a [`ByDocType`] point: the document type must exist in the build (D05: a type that is not
/// registered, e.g. a typo, would never be read) and belong to the contributing module (D06: a
/// type's behaviour belongs to its owner; the tests' composition root may contribute for any type).
/// A document type given twice is D02, because the reader would otherwise take the contribution of
/// the module registered first. All three are `build` errors.
pub fn verify_doc_types<F>(
    name: &str,
    items: &[Contribution<ByDocType<F>>],
    view: &BuildView<'_>,
    out: &mut Findings,
) where
    F: Send + Sync + 'static,
{
    for (i, c) in items.iter().enumerate() {
        let t = c.item().doc_type;
        match view.document_meta(t) {
            None => out.add_in(
                Check::D05,
                Mode::Error,
                c.module(),
                format!("point:{name}:{t}"),
                format!("точка «{name}»: тип документа «{t}» не зареєстровано"),
            ),
            Some(meta) if c.module() != ModuleId::NONE && meta.module != c.module().as_str() => {
                out.add_in(
                    Check::D06,
                    Mode::Error,
                    c.module(),
                    format!("point:{name}:{t}"),
                    format!(
                        "точка «{name}»: тип документа «{t}» належить модулю «{}»: внесок за тип документа дає лише його модуль",
                        meta.module
                    ),
                )
            }
            Some(_) => {}
        }
        if let Some(first) = items[..i].iter().find(|x| x.item().doc_type == t) {
            out.add(
                Check::D02,
                c.module(),
                format!("point:{name}:{t}"),
                format!(
                    "точка «{name}»: тип документа «{t}» оголошено двічі: модулями «{}» і «{}»",
                    first.module(),
                    c.module()
                ),
            );
        }
    }
}
