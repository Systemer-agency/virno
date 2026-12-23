//! Local taxes and payments of a legal entity on the general system: the land payment (земельний
//! податок і орендна плата за землю державної та комунальної власності), the tax on real estate
//! other than land, the transport tax, the environmental tax on emissions from stationary sources,
//! the rent for special water use, and the minimum tax liability (МПЗ) of agricultural plots.
//!
//! Standard module layout (`README.md` of the crate): `lib.rs` only registers; every folder
//! registers its own contents.
//!
//! * [`model`]: taxable objects are the module's catalogs, optionally linked to a fixed asset card
//!   (`localtax.land_plot`, `localtax.real_estate`, the section «Транспортний податок» of the
//!   shared `vehicle`). The rates set by local councils are dated tables of the catalog
//!   `localtax.territorial_community` (код КАТОТТГ, контролюючий орган); legislative limits and
//!   amounts are dated norms. The model also holds the expense of a tax and its entry Dt expense Ct
//!   641.
//! * [`rules`]: a council rate must exist for every month in which an object is taxed
//!   (`localtax.rate_present`).
//! * [`registers`]: settlements with the budget by community, `localtax.settlements`. A payment
//!   names its community (through an extension of the bank payment; the payee comes from the
//!   extension point `engine::ports::BudgetPayee`, [`ports`]).
//! * [`extensions`]: what the module adds to objects of the core and other modules, one file per
//!   target: the vehicle section «Транспортний податок», the local tax flag, the taxable objects of
//!   a fixed asset, the community of a bank payment.
//! * [`documents`]: the quarterly calculations `localtax.eco_tax_calc`, `localtax.water_rent_calc`
//!   with their print forms.
//! * [`closing`]: the step `localtax.local_taxes` (order 22) accrues the land payment, the property
//!   tax and the transport tax monthly; [`domain`] holds the pure arithmetic of every tax,
//!   [`queries`] the yearly calculation of the objects from the database and the tax calendar.
//! * [`reports`], [`regforms`] (J0602008, J0302108 (+J0312108, J0312208), J0303604, J0302006
//!   (+J0320106), J0800108 (+J0810508)), [`usecases`] (RPC methods `localtax.*`), the menu
//!   (`sections`), the seeders and print samples ([`setup`]).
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
mod print;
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

/// The `localtax` module.
pub struct LocalTaxModule;

impl Module for LocalTaxModule {
    /// Owns the methods `localtax.*`; provides the payee of the payments to a budget (the
    /// community of a local tax) and uses the usage of fixed assets when an application has it.
    fn manifest(&self) -> engine::Manifest {
        engine::Manifest::new(model::MODULE, "Місцеві податки")
            .applies_to_all("місцеві податки — за даними довідників земельних ділянок, нерухомості й транспорту (A7): довідники веде будь-яка організація")
                .version(env!("CARGO_PKG_VERSION"))
        .summary("Земля, нерухомість, транспорт")
        // The text explains why the module has no api.guide recipe and where an agent should
        // look instead (D13).
        .without_guide("рецепта ще немає; шлях — api.module localtax: localtax.calendar.get, звіт localtax.settlements")
        .uses::<dyn engine::ports::AssetUsage>()
    }

    fn register(&self, m: &mut ModuleBuilder<'_>) {
        model::register(m);
        registers::register(m);
        rules::register(m);
        documents::register(m);
        closing::register(m);
        reports::register(m);
        regforms::register(m);
        usecases::register(m);
        sections::register(m);
        setup::register(m);
        ports::register(m);
        extensions::register(m);
        // Registers «Перевірка обліку»: the calendar deadlines for the panel «Потребує уваги».
        review::register(m);
    }
}
