//! Analytics R as the chart of accounts sees it: the ceiling of the core, that is, on which
//! accounts a side may carry the cost object and a set of dimensions ([`ceiling`]); the rules of an
//! entry at write time ([`entry`]) and over the database ([`rules`]); and the catalogs «Види
//! аналітики» ([`types`]) and «Об'єкти аналітики» with the «Об'єкт витрат» group ([`object`]). The
//! format of the books, the sets of dimensions and the rule codes belong to the platform
//! ([`crate::platform::analytics`]).

pub mod ceiling;
pub(crate) mod entry;
pub mod object;
pub mod org;
pub(crate) mod rules;
pub mod types;

pub use object::{AnalyticObject, AnalyticObjectData, ClosingMode, ObjectState};
pub use types::{AnalyticType, AnalyticTypeData, BalanceKind, TypeSource, TypeState, ValueSource};

/// The seeder of the analytic types of the core and of the modules (`types::seed_types`).
pub const TYPES_SEEDER: &str = "engine.analytic_types";

/// Registers the catalogs «Види аналітики» and «Об'єкти аналітики», their rules, the checks of an
/// entry at its write and the seeder of the declared types.
pub(crate) fn register(app: &mut crate::app::CoreBuilder<'_>) {
    app.menu(crate::app::Menu::processor(processor()));
    types::register(app);
    object::register(app);
    entry::register(app);
    // The platform's decomposition of a side reads the chart's ceiling and the facts of the types
    // through this port (the platform does not know the chart of Інструкція № 291).
    app.app()
        .slot_mut::<crate::platform::analytics::resolve::AnalyticsPortSlot>()
        .0 = Some(crate::platform::analytics::resolve::AnalyticsPort {
        ceiling: ceiling::ceiling,
        type_facts: org::type_facts,
        object_catalog: object::ANALYTIC_OBJECT,
        closing_allocates: org::closing_allocates,
    });
    app.seed(crate::app::Seed::revised(
        TYPES_SEEDER,
        types::revision,
        types::seed_types,
    ));
}

/// The core page «Довідники → Аналітика»: a single static menu item with the types of analytics,
/// the lists of their values and the organization's rules. A user-defined type has no separate menu
/// item: it is a row of this page.
pub fn processor() -> crate::platform::meta::sections::ProcessorMeta {
    use crate::platform::meta::sections::{Section, Visibility};
    crate::accounting::sections::standard_processor(
        PROCESSOR,
        "Аналітика",
        Section::Catalogs.code(),
        30,
    )
    .route("/catalogs/analytics")
    .method("analytics.rule.list")
    .hint("Види аналітики, їхні значення й правила організації з дати")
    // The analytics R lives on the accounts of the books, kept by a legal entity
    // (Закон № 996-XIV ст. 2), as its two catalogs
    .visible(Visibility::legal_entity())
}

/// The code of [`processor`].
pub const PROCESSOR: &str = "catalogs.analytics";
