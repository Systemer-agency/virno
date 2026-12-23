//! Financial contracts: loans and borrowings received and issued, returnable financial aid,
//! deposits, finance and operating leases under НП(С)БО 14 «Оренда» as amended by наказ Мінфіну від
//! 28.12.2022 № 468. The crate README lists what the module registers. Standard module layout:
//! `lib.rs` only registers; every folder registers its own contents.
//!
//! * [`model`]: the module code and menu section, the contract kinds, the financial terms (parsed
//!   the same way for the card and the RPC methods), the financial contract with its accounts and
//!   items, the «Фінансові умови» added to the core catalog `contract`.
//! * [`registers`]: `finance.debt` (principal, overdue principal, interest) and `finance.accrual`
//!   (interest by interest periods).
//! * [`documents`], each with its print forms: «Графік платежів» `finance.schedule`, «Отримання в
//!   оренду» `finance.lease_recognition`, «Повернення орендованого об'єкта» `finance.lease_return`,
//!   «Введення залишків за фінансовими договорами» `finance.opening`.
//! * [`domain`]: pure calculations: day counts, interest, annuity, present value, schedules, the
//!   straight-line method, the book value of a currency part.
//! * [`queries`]: the timeline of a contract, its balances, the interest accrual and the read
//!   models of the RPC methods, reports and print forms.
//! * [`rules`]: `finance.interest_accrued_each_period`, `finance.overdue_principal_on_605` (Т10 for
//!   the closing steps).
//! * [`closing`]: steps 12 `finance.overdue`, 13 `finance.interest`, 14
//!   `finance.lease_straight_line`; [`reports`]: `finance.contracts`, `finance.interest_statement`,
//!   `finance.lease_disclosure`; [`usecases`]: `finance.*`; the seeder and the print samples
//!   (`setup`).
//! * [`ports`]: provides `engine::ports::DebtSettlement`: the payments that the cash module's
//!   documents post under financial contracts, and the current part of long-term liabilities for
//!   the closing step 92.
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
pub mod registers;
pub mod reports;
pub mod rules;
mod sections;
mod setup;
pub mod usecases;

use engine::prelude::*;

/// The `finance` module.
pub struct FinanceModule;

impl Module for FinanceModule {
    /// Owns the methods `finance.*` and the section `finance` of the accounting policy;
    /// provides the port of the financial contracts (`DebtSettlement`, `ports`).
    fn manifest(&self) -> engine::Manifest {
        engine::Manifest::new(model::MODULE, "Кредити, депозити й оренда")
            .applies_to_all("кредити, депозити й оренду може мати будь-яка організація")
                .version(env!("CARGO_PKG_VERSION"))
                // Returning the object of a finance lease is its disposal by the fixed assets
                // module.
                .requires::<dyn engine::ports::AssetDisposals>()
.unprinted("finance.lease_return", model::UNPRINTED)
.unprinted("finance.opening", model::UNPRINTED)
        .summary("Графік платежів, відсотки, оренда фінансова й операційна, дивіденди")
        // The text explains why the module has no api.guide recipe and where an agent should
        // look instead (D13).
        .without_guide("рецепта ще немає; шлях — api.module finance: finance.contractState.get, звіти finance.contracts, finance.interest_statement")
        // Its closing steps (the interest, the overdue payments, the straight-line rent) process
        // the contracts of any organization, because a ФОП takes loans and leases too, so the steps
        // have no separate condition.
    }

    fn register(&self, m: &mut ModuleBuilder<'_>) {
        model::register(m);
        registers::register(m);
        rules::register(m);
        documents::register(m);
        closing::register(m);
        ports::register(m);
        extensions::register(m);
        reports::register(m);
        sections::register(m);
        usecases::register(m);
        setup::register(m);
    }
}
