//! Production module: cost accounting of an industrial enterprise by the classic Ukrainian scheme
//! of НП(С)БО 16 «Витрати», НП(С)БО 9 «Запаси» and Інструкція до Плану рахунків (наказ Мінфіну від
//! 30.11.1999 № 291), accounts 23, 24, 25, 26, 901, 903, 91.
//!
//! This module is the reference example of the standard module layout (`README.md` of the crate):
//! `lib.rs` only registers; every folder registers its own contents.
//!
//! * [`model`]: cost articles (attributes of expense items), the policy section `production`, the
//!   catalog `production.bom` (специфікації), typed reads of division settings and planned cost,
//!   shared field metadata. The module has no tables of its own.
//! * [`extensions`]: the cost article fields on the core's expense item card.
//! * [`registers`]: 9 accumulation registers `prod_*` and the information registers
//!   `production.division_settings`, `production.planned_cost`.
//! * [`documents`], each with its print forms (Art. 9 of Law 996-XIV): «Накладна-вимога»
//!   `production.material_issue`, «Звіт виробництва» `production.output`, «Звіт допоміжного
//!   виробництва» `production.aux_service_report`, «Акт про брак» `production.defect_act`,
//!   «Інвентаризація НЗВ» `production.wip_count`, «Дані для розподілу витрат»
//!   `production.allocation_base_input`, «Встановлення планової собівартості»
//!   `production.planned_cost_setting`, «Виробниче замовлення» `production.order`, «Налаштування
//!   виробничого підрозділу» `production.division_setup`.
//! * [`closing`]: 32 checks, 33 defects (24), 34–38 the division levels (direct costs without a
//!   product, overhead with the normal capacity, WIP, and the adjustment of output to actual cost
//!   with a red storno), 39 the final check. [`domain`] holds the pure arithmetic, [`queries`] the
//!   month data that the steps and the reports read.
//! * [`rules`]: the checks `production.wip_matches_ledger`, `production.wip_not_credit`,
//!   `production.overhead_fully_allocated` (step 39 calls these three),
//!   `production.output_matches_ledger`, `production.issues_match_ledger`.
//! * [`reports`] with drill-down to the postings (two with print forms), [`usecases`] (RPC methods
//!   `production.*`), the menu with the section «Виробництво» (`sections`), the seeder and print
//!   samples ([`setup`]).
//! * [`ports`]: provides `engine::ports::OverheadDistributor`. The steps of this module distribute
//!   91, so the fallback step `closing.overhead_allocation` of the closing module does nothing.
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
mod review;
pub mod rules;
mod sections;
pub mod setup;
pub mod usecases;

use engine::prelude::*;

/// The `production` module.
pub struct ProductionModule;

impl Module for ProductionModule {
    /// The core's costing port provides the cost estimate of the materials a document issues
    /// (README «Порти»).
    fn manifest(&self) -> Manifest {
        Manifest::new(model::MODULE, "Виробництво").version(env!("CARGO_PKG_VERSION"))
.unprinted("production.allocation_base_input", model::UNPRINTED)
.unprinted("production.planned_cost_setting", model::UNPRINTED)
.unprinted("production.order", model::UNPRINTED)
.unprinted("production.division_setup", model::UNPRINTED)
        .summary("Специфікації, випуск, собівартість")
        // The text explains why the module has no api.guide recipe and where an agent should
        // look instead (D13).
        .without_guide("рецепта ще немає; шлях — api.module production: звіти production.cost_sheet, production.wip_statement, документи випуску")
        .requires::<dyn engine::stock::CostingProvider>()
        // Whoever has production, a ФОП too (`model::applies`).
        .applies(model::applies(), "виробництво")
    }

    fn register(&self, m: &mut ModuleBuilder<'_>) {
        // The title of its forms in the print sample catalog.
        m.contribute::<::print::samples::SampleGroups>(::print::samples::group("Виробництво"));
        model::register(m);
        // «Виробниче замовлення» is a separate list of objects that may be cost objects (job-order
        // costing, НП(С)БО 16 п. 11); the closing reads an entry side by it. The dimensions of the
        // production registers remain those of the planning.
        m.analytic_type(
            engine::analytics::AnalyticTypeDecl::own_list(model::ORDER_TYPE)
                .label("Виробниче замовлення", "Виробничі замовлення")
                .cost_object()
                .place(model::SECTION, 60)
                .regulated(),
        );
        extensions::register(m);
        registers::register(m);
        documents::register(m);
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
