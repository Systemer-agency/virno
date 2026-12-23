//! Inventory module: warehouses and cost of goods. The crate README lists what the module
//! registers. Standard module layout: `lib.rs` only registers; every folder registers its own
//! contents.
//!
//! * [`model`]: the module code and menu section, the stock accounts by item kind, the shops at
//!   sale prices that this module rejects, the policy section `inventory` (`nrvTestPeriod`), the
//!   costing checkpoints table.
//! * [`documents`], each with its print forms (Art. 9 of Law 996-XIV, Положення № 879):
//!   «Переміщення товарів» `inventory.stock_transfer`, «Списання товарів»
//!   `inventory.stock_writeoff`, «Оприбуткування лишків» `inventory.stock_surplus`, «Інвентаризація
//!   товарів» `inventory.count`, «Уцінка запасів до чистої вартості реалізації»
//!   `inventory.writedown`.
//! * [`calculators`]: `inventory.costing` values stock by FIFO batches or by the moving weighted
//!   average, as the accounting policy says (НП(С)БО 9 п. 16). It is incremental, with checkpoints
//!   and early cutoff; the pure algorithm is in [`domain`], storage access and shared reads in
//!   [`queries`]. `inventory.conditional` computes the VAT liabilities of a conditional supply of
//!   written-off stock (п. 198.5 ПКУ).
//! * [`closing`]: `inventory.costing_check` (30) and `inventory.nrv_writedown` (43); [`reports`]:
//!   `inventory.stock_balance`, `inventory.stock_card`, `inventory.writedowns`; [`usecases`]:
//!   `inventory.*`; the menu (`sections`); the seeders (`setup`).
//! * [`rules`]: `inventory.nrv_restoration_within_writedown`, `inventory.return_cost_from_sale`.
//! * [`ports`]: provides `engine::stock::CostingProvider`, the core costing protocol (other modules
//!   show its cost estimate before posting); uses `engine::stock::RetailPricing` when the retail
//!   module provides it.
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
pub mod ports;
mod print;
pub mod queries;
pub mod reports;
pub mod review;
pub mod rules;
mod sections;
mod setup;
pub mod usecases;

use engine::prelude::*;

/// The `inventory` module.
pub struct InventoryModule;

/// The kinds of stock objects in the change journal and the change feed. The manifest names them
/// (`engine::Manifest::audit_entities`), the writer takes them (`WriteCtx::notify`), and the
/// journal filter and `audit.kind.list` list them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, engine::CodeEnum)]
pub enum InventoryEntity {
    /// An organization's stock costing was recalculated.
    #[value(code = "INVENTORY_COSTING", label = "Розрахунок собівартості запасів")]
    Costing,
}
engine::audit_entities!(InventoryEntity);

impl Module for InventoryModule {
    /// Owns the `inventory.*` methods and the policy section `inventory`; provides the costing port
    /// (`ports`) over the application's valued registers (`ValuedRegisters`). Shops at sale prices
    /// are recognised through `RetailPricing` when the retail module provides it (README «Порти»).
    fn manifest(&self) -> Manifest {
        Manifest::new(model::MODULE, "Склад і собівартість")
            .audit_entities::<InventoryEntity>()
            .applies(engine::Visibility::flag(engine::ProfileFlag::HasInventory), "запаси і товари")
            // The stock is the data of the area whoever moves it: a ФОП with «Є запаси» unchecked
            // that buys and sells goods through the trade still closes the month with the costing.
            .data_in(&[engine::stock::STOCK])
            .version(env!("CARGO_PKG_VERSION"))
        .summary("Переміщення, списання, інвентаризація, собівартість")
        // The text explains why the module has no api.guide recipe and where an agent should
        // look instead (D13).
        .without_guide("рецепта ще немає; шлях — api.module inventory: звіти inventory.stock_balance, inventory.stock_card, документи складу")
        .report_group("Склад")
        .uses::<dyn engine::stock::RetailPricing>()
        // This port is needed for a transfer to a charity of goods whose input VAT was compensated
        // at purchase (`engine::vat::compensated`; the VAT module reports which goods these are).
        .uses::<dyn engine::ports::PurchaseTaxInvoices>()
        // The costing provider values every valued register of the application; its calculator and
        // the NRV restoration rule read them (xtask `ports`).
        .gathers::<engine::stock::ValuedRegisters>()
    }

    fn register(&self, m: &mut ModuleBuilder<'_>) {
        // The title of its forms in the print sample catalog.
        m.contribute::<::print::samples::SampleGroups>(::print::samples::group("Склад"));
        model::register(m);
        documents::register(m);
        extensions::register(m);
        calculators::register(m);
        closing::register(m);
        reports::register(m);
        rules::register(m);
        usecases::register(m);
        sections::register(m);
        review::register(m);
        setup::register(m);
        ports::register(m);
    }
}
