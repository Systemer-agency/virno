//! [`EngineModule`]: the engine itself as a module of the application (re-exported as `engine::EngineModule`; the root `lib.rs` holds only declarations, `cargo xtask check-deps engine-root`).

use crate::platform::app::Module;

/// The engine itself as a module: core schema, shared registers, core catalogs and seeders, chart
/// of accounts, statutory norms, core documents, base reports and the generic RPC methods. Always
/// registered first. It registers both layers; the order of every list (migrations, registers,
/// catalogs, documents, rules, reports, methods, sections, steps, seeders) is part of the contract.
pub struct EngineModule;

impl Module for EngineModule {
    /// The recipes of the core (`api.guide`): a counterparty, opening balances, the trial
    /// balance, the closing of a month and the correction of a closed one.
    fn manifest(&self) -> crate::platform::manifest::Manifest {
        crate::platform::manifest::Manifest::new("engine", "Ядро")
            .applies_to_all("ядро обліку веде кожна організація")
            .version(env!("CARGO_PKG_VERSION"))
            // «Податковий статус» records no business operation (ст. 9 Закону № 996-XIV): no print
            // form, as `fop.tax_status` of the module before
            .unprinted(
                super::tax_profile::status_doc::TAX_STATUS_CODE,
                "records no business operation",
            )
            // The sections of the policy of the core besides its code (D03): «Основні положення»,
            // the tax accounting, the scheme of the costs, the accounts of goods and services and
            // of the settlements, and the items of the exchange differences (keys at the top level
            // of the record, options of «Основні положення»).
            .owns_policy_section(super::policy::CORE_SECTION)
            .owns_policy_section(super::policy::TAX_SECTION)
            .owns_policy_section(super::costs::scheme::SECTION)
            .owns_policy_section(super::stock::accounts::POLICY_KEY)
            .owns_policy_section(super::settlements::accounts::POLICY_KEY)
            .owns_policy_section(super::fx::NON_OPERATING_POLICY_KEY)
            .owns_policy_section(super::fx::SOLD_ASSET_DEBT_POLICY_KEY)
            .report_group("Бухгалтерський облік")
            .guide(include_str!("guides/close_month.yaml"))
            .guide(include_str!("guides/create_counterparty.yaml"))
            .guide(include_str!("guides/create_document.yaml"))
            .guide(include_str!("guides/trial_balance.yaml"))
            .guide(include_str!("guides/opening_balances.yaml"))
            .guide(include_str!("guides/correct_closed_month.yaml"))
            .guide(include_str!("guides/month_status.yaml"))
            .guide(include_str!("guides/review_period.yaml"))
            .guide(include_str!("guides/account_balance.yaml"))
            .guide(include_str!("guides/enable_analytics.yaml"))
    }

    /// Registers nothing through the module verbs: the core registers everything as the core
    /// ([`PlatformModule::register_core`](crate::platform::app::PlatformModule::register_core)), in
    /// the order of the contract.
    fn register(&self, _m: &mut crate::platform::app::ModuleBuilder<'_>) {}
}

impl crate::platform::app::PlatformModule for EngineModule {
    /// All registrations of the core, both layers, in the order of the contract.
    fn register_core(&self, c: &mut crate::platform::app::CoreBuilder<'_>) {
        super::register_engine(c);
    }
}
