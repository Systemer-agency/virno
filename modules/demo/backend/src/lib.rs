//! Demo module (an application crate): the demo templates, which are deterministic years of
//! operations of fictional companies, and their seeding.
//!
//! * `demo.template.list` returns the templates a database can be created from ([`templates`]):
//!   their availability given the registered modules, the years (whole years and the current year
//!   up to the last finished month, `periods`) and the working period the client opens after
//!   creation (`workingPeriodHint`).
//! * `demo.seed {template?, year?}` creates the company of a template ([`scenario`]): first its
//!   organization, then the parts of the template in order (`engine::demo`), closing every month
//!   along the way and the year at the end.
//!
//! Every template has demo users ([`templates::people`]), one for each seeded core role that keeps
//! the books, all with the password `demo`.
//!
//! The crate does not know any module: each module writes its own part of a template in its
//! `setup/demo/` folder and registers it with `m.demo`. This crate keeps the list of templates, the
//! organization, the core catalog data and the opening balances of each template, and the driver.
//! The templates:
//!
//! * `demo_trade`: «ТОВ «Приклад Трейд»», wholesale, VAT payer, FIFO ([`templates::trade`]);
//! * `demo_trade_retail`: the same year with a shop kept at sale prices (RTL-1 in December);
//! * `demo_production`: «ТОВ «Приклад Виробництво»», a bakery ([`templates::production`]);
//! * `demo_fop3`: «ФОП Тестова Олена Іванівна», single tax group 3 ([`templates::fop3`]);
//! * `demo_it_diia`: «ТОВ «Приклад Софт»», an IT company, a Дія Сіті resident on the special
//!   conditions (the capital withdrawal tax) and a VAT payer; it covers the last three months of a
//!   year ([`templates::it_diia`]).
//!
//! `ledgerd seed-demo`, `infobase.create {template}` and `system.reset {seedDemo, template}` call
//! `demo.seed`.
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

mod rpc;
pub mod scenario;
pub mod session;
pub mod templates;
pub mod usecases;

use engine::prelude::*;

pub use scenario::{SeedCounts, SeedSummary, Seeded};

/// The module code.
pub(crate) const MODULE: &str = "demo";

/// The `demo` module.
pub struct DemoModule;

impl Module for DemoModule {
    fn manifest(&self) -> engine::Manifest {
        engine::Manifest::new(MODULE, "Демо-дані")
            .applies_to_all("шаблони демо-баз — для будь-якої організації")
            .version(env!("CARGO_PKG_VERSION"))
            .summary("Шаблони демо-баз")
            // The text explains why the module has no api.guide recipe and where an agent should
            // look instead (D13).
            .without_guide("службовий модуль: демо-база створюється з шаблону (infobase.create, рецепт getting_started), агентові рецепт не потрібен")
            // The templates of `system.reset {seedDemo, template}` are those it lists.
            .values_from(
                "system.reset",
                "template",
                usecases::TEMPLATES,
                "код шаблону",
            )
    }
    fn register(&self, m: &mut ModuleBuilder<'_>) {
        // `system.reset {seedDemo}` and the server (`infobase.create {template}`, `ledgerd
        // seed-demo`, the demo images, the print samples) seed through these methods
        m.contribute::<engine::app::DemoMethods>(engine::app::DemoSeeder {
            seed: usecases::SEED.to_string(),
            templates: usecases::TEMPLATES.to_string(),
            extend: Some(usecases::EXTEND.to_string()),
        });
        m.migrations(session::MIGRATIONS);
        m.tables(session::TABLES);
        // Provides the server with the saved sessions of volume seedings (kept in the module's own
        // table).
        m.contribute::<dyn engine::demo::DemoSessions>(session::Sessions);
        templates::register(m);
        // The journal of changes files the demo methods under «База» and names the seeding
        // (thousands of documents) in one line: `AUDIT_KIND`, `audit_title` of the use cases.
        usecases::register(m);
    }
}
