//! The Ukrainian accounting core: the chart of accounts of Наказ 291, shared catalogs and
//! documents, the basic GL reports and the registers of Наказ 356, the tax profile of an
//! organization, detail checks, core methods and the test harness. It builds on
//! [`crate::platform`].
//!
//! Modules use these shared concepts rather than copy them: the VAT base ([`vat`]), the tax profile
//! ([`tax_profile`]: `ctx.tax_profile(org, date)`), number formatting in messages ([`format`]),
//! seeding helpers ([`seeding`]), stock accounts ([`stock`]) and the start of accounting
//! ([`closing::accounting_start`]). The shared services are settlements with counterparties
//! ([`settlements`]), currency ([`fx`]), money ([`cash`]) and accountable persons
//! ([`accountable`]). The shared cards that modules extend are persons, employees and positions
//! ([`people`]) and the non-current asset ([`assets`]). Month and year closing, with its
//! orchestrator, document and general steps, is in [`closing`].

// Two bool parameters or more than three bool fields name a closed enum; an
// exception is `#[expect(clippy::…, reason = "…")]` on the item (xtask rule `clippy-bools`).
#![deny(clippy::fn_params_excessive_bools, clippy::struct_excessive_bools)]

pub mod access;
pub mod accountable;
pub mod analytics;
pub mod assets;
pub mod audit_kinds;
pub mod caps;
pub mod cash;
pub mod catalogs;
pub mod chart;
pub mod closing;
pub mod costs;
pub mod deferrals;
pub mod demo;
pub mod docs;
pub mod engine_module;
pub mod extensions;
pub mod finance_hooks;
pub mod format;
pub mod fx;
pub mod invariants;
pub mod key_balances;
pub mod kinds;
pub mod movable_sale;
pub mod norms;
pub mod people;
pub mod policy;
pub mod ports;
pub mod print_party;
pub mod profile_flags;
pub mod registers;
pub(crate) mod related_figures;
pub mod reports;
pub mod requisites;
pub(crate) mod review;
pub mod rule_start;
pub mod sections;
pub mod seeding;
pub mod settlements;
pub mod setup;
pub mod stock;
pub mod tax_profile;
/// The test harness, compiled only into test builds (the engine's own `cfg(test)`, or the
/// `test-stubs` feature that only `[dev-dependencies]` enable, checked by
/// `cargo xtask check-deps deps`), never into the release `ledgerd`.
#[cfg(any(test, feature = "test-stubs"))]
pub mod testing;
pub mod usecases;
pub mod vat;
pub mod year_frame;

use crate::app::CoreBuilder;
use crate::platform;

/// Registers the engine module ([`crate::EngineModule`]), both layers in one order. The order of
/// every list (migrations, registers, catalogs, documents, rules, reports, methods, sections,
/// steps, seeders) is part of the contract.
pub(crate) fn register_engine(app: &mut CoreBuilder<'_>) {
    // The core's extension points: the ports and the registries.
    ports::declare(app);
    // The core's baseline schema: a single migration with every table, index and trigger of the
    // engine.
    app.migrations(platform::schema::MIGRATIONS);
    // The core tables, one declaration each, from both `store` and the engine.
    app.tables(platform::storage::tables::ALL);
    // How the derived tables of the core are rebuilt from the books.
    for d in platform::storage::tiers::core::ALL {
        app.derived(d);
    }
    // The current balance of accountable persons (for the advances indicator).
    app.derived(&accountable::BALANCES);
    // The remembered verdicts of the closed months and of the documents: their check of the replay
    // is of the closing, so the declaration is of the books, not of the platform.
    app.derived(&closing::verdicts::DERIVED);
    app.derived(&crate::platform::marks::DERIVED);
    app.derived(&crate::platform::catalog::owners::DERIVED);
    app.derived(&crate::platform::catalog::texts::DERIVED);
    app.derived(&crate::platform::document::keys::REFS);
    app.derived(&crate::platform::document::keys::KEYS);
    // Files attached to documents and catalog items: the parameter of the size, the documents that
    // show the files of their contract.
    platform::attachments::register(app);
    // What the platform reads from the layer above: the parameters, the requisite checks, the
    // closing order rules, the groups of the change journal.
    norms::register(app);
    requisites::register(app);
    app.closing_order_rule(closing::order_rule);
    audit_kinds::register(app);
    registers::register(app);
    // `stock` is the valued register of the core; modules declare theirs
    stock::valued::register(app);
    for def in platform::meta::info_meta::core_info_registers() {
        app.register(def);
    }
    tax_profile::register(app);
    // The profile on a date the platform reads for the applicability.
    profile_flags::register(app);
    // The tax invoice of a purchase changes the п. 198.5 ПКУ liabilities of the uses whose shortage
    // the purchase covered, so their keys are recalculated.
    app.app()
        .slot_mut::<crate::document::SealDependents>()
        .0
        .push(std::sync::Arc::new(vat::compensated::cover_dependents));
    // In every document with a seller, the VAT rate of the lines follows the VAT treatment: it is
    // the derived line field `vatRate` (`vat::derive_line_rate`). Document types whose rate is not
    // derived yet keep the recalculation rule.
    app.derive_rule(
        vat::LINE_RATE_RULE,
        crate::meta::derived::or_gone(vat::derive_line_rate),
    );
    app.derive_force(
        vat::LINE_RATE_RULE,
        std::sync::Arc::new(vat::force_line_rate),
    );
    app.app()
        .slot_mut::<crate::document::RecalcRules>()
        .0
        .push(std::sync::Arc::new(vat::apply_line_rates));
    // The typical policy of a new organization and the details of its approval.
    policy::register(app);
    settlements::kinds::register(app);
    catalogs::register(app);
    cash::register(app);
    // Shared cards that other modules and the chart refer to: the asset, then the employee and the
    // position.
    assets::register(app);
    people::register(app);
    // The object of a deferred expense or income: the subconto of 39 and 69.
    deferrals::register(app);
    docs::register(app);
    invariants::register(app);
    // The calculators and closing steps of the core services: the core registers them before the
    // modules, so `settlement_split` runs first in every round.
    settlements::register(app);
    fx::register(app);
    // The share of transport costs of a batch whose goods have left stock or moved (registered
    // after the costing it reads).
    docs::transport_costs::register(app);
    // The closing of the core: its document, general steps, rules, methods and places.
    closing::register(app);
    // The purchase of movable property from a natural person, where the buyer is the tax agent
    // (п. 173.3 ПКУ): its norms, its rule (after the closing rules) and the 4ДФ rows of module
    // documents.
    movable_sale::register(app);
    // The payment of an invoice and the settlements of a document in the tree of related documents.
    related_figures::register(app);
    // The cost accounting scheme (classes 8 and 9): the option of the policy, the mapping of class
    // 8 and the transformation of the write path.
    costs::register(app);
    // From what day a rule changed by a release acts in a database of an earlier release.
    rule_start::register(app);
    analytics::register(app);
    reports::register(app);
    platform::report::register(app);
    usecases::register(app);
    // The methods of the closing orchestrator (`closing.*`), after those of the core.
    closing::usecases::register(app);
    // «Перевірка обліку»: the adapters of the core over what the program already
    // checks, the setting of the panel
    review::register(app);
    // The platform: sections, processors, default layout, wizard.
    sections::register(app);
    // Core permissions: special permissions, bricks and seed roles.
    access::register(app);
    setup::register_core_steps(app);
    // The predefined items of the core catalogs (an expense item, a tax, a currency…): seeded by
    // `engine.catalogs` and found by their codes.
    for (catalog, code) in catalogs::seeded_item_codes() {
        app.predefined(catalog, [code]);
    }
    app.seed(crate::app::Seed::run(
        "engine.chart_of_accounts",
        chart::seed_chart,
    ))
    // The reference chart attributes in a database seeded by an earlier version: updated once per
    // revision of the reference chart, for accounts without entries (531 currency).
    .seed(crate::app::Seed::revised(
        chart::CHART_SYNC,
        chart::reference_revision,
        chart::sync_chart,
    ))
    .seed(crate::app::Seed::run(
        "engine.catalogs",
        catalogs::seed_catalogs,
    ))
    .seed(crate::app::Seed::run(
        "engine.rule_start.fx_sold_asset_debt",
        fx::revaluation::seed_rule_start,
    ))
    // The built-in norm versions of every module: the program's layer is brought in line with the
    // data files once per revision of the files; the accountant's layer is not touched.
    .seed(crate::app::Seed::revised(
        "engine.norms_sync",
        |app| platform::ledger::norm_data::revision(app.builtin_norm_versions()),
        platform::ledger::norm_data::sync,
    ))
    // The system roles of the seed: written into a new database, and updated by their codes when a
    // release changes the seed.
    .seed(crate::app::Seed::revised(
        platform::access::seed::ROLES_SEEDER,
        platform::access::seed::revision,
        platform::access::seed::sync_roles,
    ));
}
