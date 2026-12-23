//! Closing module: the profit tax (quarterly or yearly depending on [`queries::profit_tax_regime`],
//! the return J0100130 with the appendices РІ and ДІЯ), the tax on withdrawn capital of a Дія Сіті
//! resident, the reserve for doubtful debts, deferred taxes, the year-end adjustments, and overhead
//! when there is no production module. The layout and the list of what the module registers are in
//! `README.md` of the crate.
//!
//! The closing orchestrator, the system document `month_closing`, the impact report and the general
//! steps belong to the core (`engine::closing`). The financial statements are in the module
//! `mod-statements`, which provides the income statement that the profit tax starts from (the port
//! `engine::ports::IncomeStatementTotals`).
//!
//! * [`model`]: the policy section `closing` and the module's own tables; [`registers`]: the
//!   register of the tax on withdrawn capital with its rule;
//! * [`documents`]: `closing.doubtful_debt_assessment`, `closing.loan_schedule`,
//!   `closing.capital_withdrawal` with their print forms;
//! * [`closing`]: the steps 40, 46, 80, 81, 92, 95, 96, the fingerprint inputs, the VAT return in
//!   the snapshot of a closed month, the print form of `month_closing`;
//! * [`domain`]: pure tax arithmetic; [`queries`]: the capital tax, the profit tax regime, tax
//!   losses;
//! * [`reports`] with their print forms, [`regforms`] (J0100130), [`usecases`] (`closing.*`),
//!   [`ports`] (the return for the statements, the income statement from them), [`setup`]
//!   (seeders), the menu (`sections`).
#![forbid(unsafe_code)]
#![deny(clippy::float_arithmetic)]
#![cfg_attr(
    test,
    allow(
        clippy::as_conversions,
        clippy::wildcard_enum_match_arm,
        clippy::string_slice,
        clippy::let_underscore_must_use,
        reason = "the `#[cfg(test)]` modules (X1-c): the rules guard the production code, which \
                  the build without `test` checks; clippy.toml exempts unwrap/expect/panic there"
    )
)]

pub mod closing;
pub mod documents;
pub mod domain;
pub mod extensions;
pub mod model;
pub mod ports;
pub mod print;
pub mod queries;
pub mod regforms;
pub mod registers;
pub mod reports;
pub mod review;
pub mod rules;
mod sections;
pub mod setup;
pub mod usecases;

use engine::prelude::*;

/// The `closing` module.
pub struct ClosingModule;

impl Module for ClosingModule {
    /// Requires the income statement of the financial statements (the profit tax starts from the
    /// result before tax); uses the port of the financial contracts (current portions) when one is
    /// provided. The module's methods are `profitTax.*` (`closing.*` is the core's orchestrator).
    fn manifest(&self) -> engine::Manifest {
        engine::Manifest::new(model::MODULE, "Закриття періоду")
            .applies_to_all("закриття періоду веде кожна організація")
            .version(env!("CARGO_PKG_VERSION"))
            .summary("Податок на прибуток і ПнВК (profitTax.*), річні коригування, журнал закриття; закриття місяця й року — closing.* ядра")
            // The text explains why the module has no api.guide recipe and where an agent should
            // look instead (D13).
            .without_guide("закриття місяця й року — рецепти ядра close_month, month_status; податок на прибуток — api.module closing: profitTax.declaration.get")
            .report_group(engine::closing::REPORT_GROUP)
            .uses::<dyn engine::ports::DebtSettlement>()
            .uses::<dyn engine::ports::DividendPayments>()
            .uses::<dyn engine::ports::AccountableDeadlines>()
            .requires::<dyn engine::ports::IncomeStatementTotals>()
            // The tax differences of the non-current assets (assets) and the VAT return in the
            // reports of the closing (vat), when they are in the build.
            .uses::<dyn engine::ports::AssetTaxes>()
            .uses::<dyn engine::ports::VatReturn>()
            // The distribution of 91 by the production module: without it the step
            // `closing.overhead_allocation` allocates the overhead itself.
            .uses::<dyn engine::ports::OverheadDistributor>()
            // The counts of the work in progress for the step `closing.services_cost`: the module's
            // own «Інвентаризація незавершених послуг» and those of the production module, when it
            // is in the build.
            .gathers::<dyn engine::ports::WipCount>()
            .uses::<dyn engine::ports::CashFlowMethod>()
            // `profitTax` stays a prefix, not an area, because an area changes `api.module` and
            // `x-area` of `rpc.discover`. Its label in `x-namespaces` is the module's.
            .rpc_label(
                "profitTax",
                "Податок на прибуток і податок на виведений капітал",
            )
            // Its closing steps are the accounting of a legal entity (Закон № 996-XIV applies to
            // legal entities, ст. 2 ч. 1).
            .steps_apply(
                engine::Visibility::legal_entity(),
                engine::closing::applicability::LEGAL_ENTITY,
            )
    }

    /// The folders are registered in this order so that every registry keeps its order.
    fn register(&self, m: &mut ModuleBuilder<'_>) {
        setup::contributions::contribute(m);
        model::register(m);
        documents::register(m);
        extensions::register(m);
        registers::register(m);
        closing::register(m);
        rules::register(m);
        reports::register(m);
        review::register(m);
        usecases::register(m);
        regforms::register(m);
        ports::register(m);
        sections::register(m);
        setup::register(m);
    }
}
