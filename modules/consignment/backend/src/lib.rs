//! Commission trade and tolling raw materials: our inventories held by another party, that is goods
//! at a commission agent (субрахунок 283, ЦКУ ст. 1011) and materials at a processor (субрахунок
//! 206, пп. 14.1.41 ПКУ, ЦКУ ст. 840). The module works only through the core (`engine`): the cost
//! of every issue comes from the core costing protocol (`engine::stock::Valuation` over the valued
//! register `consignment.stock_at_agents`), not from a separate FIFO. The crate README lists what
//! the module registers.
//!
//! * [`model`]: the module code, the contract kinds «З комісіонером» and «З переробником», the
//!   subconto «Договори» on 283 and 206, the contract card fields, the expense item for the
//!   commission fee.
//! * [`registers`]: `consignment.stock_at_agents` with its mirror on 283 / 206 and its valuation.
//! * [`documents`], each with its print form (ст. 9 Закону № 996-XIV): «Передача на комісію», «Звіт
//!   комісіонера», «Повернення від комісіонера», «Передача в переробку», «Надходження з переробки»,
//!   «Повернення матеріалів з переробки», «Списання запасів у комісіонера (переробника)».
//! * [`calculators`]: `consignment.conditional` computes the VAT liabilities of a shortage at a
//!   processor or a commission agent (п. 198.5 «г» ПКУ), as the core's conditional supply on
//!   `consignment.stock_at_agents`; `consignment.min_base` computes the minimum VAT base of a
//!   transfer (п. 188.1 ПКУ) with the core calculator.
//! * [`ports`]: `engine::ports::VatLiabilityExplainer` explains the VAT of goods at a commission
//!   agent on the debit of 643.
//! * [`closing`]: `consignment.checks`; [`reports`]: `consignment.agent_stock_balance`;
//!   [`usecases`]: `consignment.*`; the menu (`sections`); the seeder ([`setup`]).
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

pub mod calculators;
pub mod closing;
pub mod documents;
pub mod extensions;
pub mod model;
pub mod ports;
mod print;
pub mod queries;
pub mod registers;
pub mod reports;
pub mod rules;
mod sections;
pub mod setup;
pub mod usecases;

use engine::prelude::*;

/// The `consignment` module.
pub struct ConsignmentModule;

impl Module for ConsignmentModule {
    /// The issues of `consignment.stock_at_agents` are valued by the costing protocol of the core (README
    /// «Порти»); the module owns the methods `consignment.*` and the rules `consignment.*`.
    fn manifest(&self) -> Manifest {
        Manifest::new(model::MODULE, "Комісія і переробка")
            .applies(engine::Visibility::flag(engine::ProfileFlag::HasConsignment), "комісія або давальницька сировина").version(env!("CARGO_PKG_VERSION"))
        // The line of `api.overview.modules` (D13: a module an agent sees describes itself).
        .summary("Передача комісіонеру, його звіт і повернення, давальницька сировина, запаси в агентів")
        // The text explains why the module has no api.guide recipe and where an agent should
        // look instead (D13).
        .without_guide("рецепта ще немає; шлях — api.module consignment: звіт consignment.agent_stock_balance, документи комісії й переробки, consignment.goods.fill")
        .requires::<dyn engine::stock::CostingProvider>()
    }

    fn register(&self, m: &mut ModuleBuilder<'_>) {
        model::register(m);
        registers::register(m);
        // The legal operations for the core's rules are declared on the document handles
        // (`documents`).
        documents::register(m);
        calculators::register(m);
        ports::register(m);
        closing::register(m);
        rules::register(m);
        reports::register(m);
        usecases::register(m);
        sections::register(m);
        setup::register(m);
    }
}
