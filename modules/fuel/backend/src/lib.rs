//! Vehicles and fuel module «Транспорт і ПММ».
//!
//! Fuel is stock on 203 «Паливо», kept by place (subconto «Склад»): a fuel store, a vehicle's tank,
//! coupons at a supplier, a litre-based fuel card. The chart of accounts is not changed. There have
//! been no state norms since 02.11.2023 (Норми № 43 are cancelled): the enterprise sets its norms
//! by internal order, following the МР ДП «ДержавтотрансНДІпроект» ред. 1 від 17.11.2023 (a
//! recommendation).
//!
//! Standard module layout (`README.md` of the crate): `lib.rs` only registers; every folder
//! registers its own contents.
//!
//! * [`model`]: the policy section `fuel`, the section «Подорожні листи і пальне» of the shared
//!   vehicle card, «Паливна картка» (`fuel.card`), the seeded «Коригувальний коефіцієнт норми»
//!   (`fuel.coefficient_kind`), the kind of fuel place added to «Склад», the vehicle's tank, the
//!   norms in force;
//! * [`registers`]: `fuel.vehicle_work`, `fuel.vehicle_fuel` and the information register
//!   `fuel.norms`;
//! * [`documents`], each with its print forms: «Наказ про норми витрат палива» (`fuel.norm_order`),
//!   «Подорожній лист» (`fuel.waybill`: the norm is computed segment by segment by the formulas
//!   (3), (4), (5), (7) of the МР; consumption within the norm is written off to 23 / 91 / 92 / 93,
//!   consumption above it as the waybill decides), «Акт списання ПММ» (`fuel.writeoff_act`, without
//!   entries);
//! * [`domain`]: the pure formulas of the norm, the table of coefficients, consumption;
//! * [`calculators`]: `fuel.conditional` computes the VAT liabilities of fuel above the norm
//!   (п. 198.5 «г» ПКУ) and the event of the consolidated tax invoice of type 13;
//! * [`closing`]: the step `fuel.check` (order 29);
//! * [`rules`]: `fuel.register_matches_ledger`, `fuel.tank_bounds`;
//! * [`reports`]: `fuel.waybill_journal`, `fuel.norm_fact`, `fuel.movement`;
//! * [`review`]: the signal «Подорожні листи без акта списання ПММ» of the workplace «Склад»;
//! * [`usecases`]: the RPC methods `fuel.*`; [`queries`]: the reads behind them;
//! * [`setup`]: the seeders and the print samples.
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
pub mod domain;
pub mod extensions;
pub mod model;
mod print;
pub mod queries;
pub mod registers;
pub mod reports;
pub mod review;
pub mod rules;
pub mod setup;
pub mod usecases;

use engine::prelude::*;

/// The `fuel` module.
pub struct FuelModule;

impl Module for FuelModule {
    /// Owns the methods `fuel.*` and the policy section `fuel`; provides no ports (the waybill
    /// issues fuel through the costing requests of the core register `stock`).
    fn manifest(&self) -> Manifest {
        Manifest::new(model::MODULE, "Транспорт і ПММ")
            .applies(engine::Visibility::flag(engine::ProfileFlag::HasTransport), "транспорт").version(env!("CARGO_PKG_VERSION"))
        .summary("Подорожні листи, ПММ")
        // The text explains why the module has no api.guide recipe and where an agent should
        // look instead (D13).
        .without_guide("рецепта ще немає; шлях — api.module fuel: fuel.tankBalance.get, звіти fuel.movement, fuel.norm_fact")
        // The fuel is issued at cost by the provider of the costing protocol, and the calculator
        // `fuel.conditional` runs after its calculator (`engine::stock::COSTING`).
        .requires::<dyn engine::stock::CostingProvider>()
        // The drill-down of the report `fuel.movement` goes to the stock card of the module that
        // keeps it (`engine::stock::stock_card` reads the point for it).
        .uses::<engine::stock::StockCard>()
    }

    fn register(&self, m: &mut ModuleBuilder<'_>) {
        model::register(m);
        registers::register(m);
        // The types, then their print forms in the order of `print-samples`.
        documents::register(m);
        calculators::register(m);
        closing::register(m);
        reports::register(m);
        review::register(m);
        rules::register(m);
        usecases::register(m);
        setup::register(m);
    }
}
