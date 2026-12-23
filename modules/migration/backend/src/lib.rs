//! Migration from BAS / 1С:Бухгалтерія для України.
//!
//! The accountant saves the catalog lists («Ще → Вивести список») and the «Оборотно-сальдова
//! відомість по рахунку» from BAS as XLSX or CSV, without help from a programmer. The module reads
//! the files in memory ([`read`]), recognizes the tables by their columns ([`sheet`], dictionaries
//! in `src/dict/*.yaml`), matches the rows with existing catalog items without creating duplicates,
//! maps the chart of accounts and enters the balances through the documents `opening_balance` and
//! `assets.opening` ([`run`]). A preview is the same run as a dry run; an import keeps the result
//! and writes the migration journal ([`batches`]). The screen is a closed processor, granted by the
//! brick «Налаштування обліку» ([`access`]).
#![forbid(unsafe_code)]
#![deny(clippy::float_arithmetic)]
#![allow(
    clippy::result_large_err,
    reason = "an issue of a row (file, row, column, text) is returned once per row, not in a hot loop"
)]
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

pub mod access;
pub mod batches;
pub mod check;
pub mod dict;
pub mod help;
pub mod invariants;
pub mod links;
pub mod model;
pub mod notices;
pub mod read;
pub mod report;
pub mod request;
pub mod run;
pub mod schema;
mod sections;
pub mod sheet;
pub mod template;
pub mod usecases;

use engine::prelude::*;

/// The auxiliary account of opening balances.
pub const OPENING_ACCOUNT: engine::acc::ChartAccount<()> = engine::acc::OPENING_BALANCES;

pub struct MigrationModule;

impl Module for MigrationModule {
    fn manifest(&self) -> engine::Manifest {
        engine::Manifest::new("migration", "Перенесення з BAS / 1С")
            .applies_to_all("перенести довідники й залишки може будь-яка організація")
            .version(env!("CARGO_PKG_VERSION"))
            .summary("Довідники й залишки з файлів XLSX і CSV")
            // The text explains why the module has no api.guide recipe and where an agent should
            // look instead (D13).
            .without_guide("перенесення з BAS / 1С запускає людина з файлом вивантаження; шлях — api.module migration: migration.analyze, migration.preview")
    }
    fn register(&self, m: &mut ModuleBuilder<'_>) {
        // Program names in the BAS dictionaries that do not exist are a startup error (a
        // contribution to the checks of `build`).
        m.contribute::<engine::app::BuildChecks>(check::build_check);
        m.migrations(schema::MIGRATIONS);
        m.tables(schema::TABLES);
        usecases::register(m);
        invariants::register(m);
        m.notices::<notices::MigrationNotice>();
        sections::register(m);
    }
}
