//! The financial statements: forms 1–5 (НП(С)БО 1), 1-м/2-м and 1-мс/2-мс (НП(С)БО 25) defined as
//! data, with values from the general ledger, rounded for presentation by algorithm R. The module
//! also covers the set of forms an enterprise files and the controls between them, approval with
//! snapshots, comparatives, reports with drill-down, print forms and the DPS XML J09…. The layout
//! and the list of what the module registers are in `README.md` of the crate.
//!
//! * [`model`]: the forms as data (editions), the published mapping of the chart of accounts, the
//!   policy options, the module's own tables, the warning on the organization card;
//! * [`domain`]: algorithm R, the table forms, earnings per share (pure arithmetic);
//! * [`queries`]: exact values from the ledger (balance sheet, income statement, cash flow, equity,
//!   notes), a form for a period, the set and its controls, the enterprise category, the module's
//!   own tables, the views;
//! * [`reports`] with their print forms ([`print`] holds their shared helpers), [`regforms`]
//!   (J0901107, J0901205, J0900108, J0900207, J0900904, J0901005 and the import of filed XML),
//!   [`usecases`] (`statements.*`);
//! * [`closing`]: the checks of the year closing; [`ports`]: the totals of the balance sheet and
//!   the income statement for the closing and the profit tax;
//! * [`rules::invariants`]: the reporting rules (L4): the balance sheet balances, the controls
//!   X1–X12 and the form errors, checked by the approval (gate `Approve`) and the closing;
//! * [`queries::survey`]: the statistical form № 1-підприємництво (річна) of Держстат, with row
//!   codes for manual transfer.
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
pub mod domain;
pub mod extensions;
pub mod model;
pub mod ports;
pub mod print;
pub mod queries;
pub mod regforms;
pub mod reports;
pub mod review;
pub mod rules;
mod sections;
pub mod usecases;

use ::regforms::RegForms;
use engine::prelude::*;

/// The `statements` module.
pub struct StatementsModule;

/// The object kinds of the financial statements in the change journal and the change feed: the
/// manifest declares them (`engine::Manifest::audit_entities`), the writer accepts them
/// (`WriteCtx::notify`), and the journal filter and `audit.kind.list` list them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, engine::CodeEnum)]
pub enum StatementsEntity {
    /// The statements of an organization: their approval, categories, comparatives, lines.
    #[value(code = "STATEMENTS", label = "Фінансова звітність")]
    Statements,
}
engine::audit_entities!(StatementsEntity);

impl Module for StatementsModule {
    /// Owns the methods `statements.*`; provides the totals of the balance sheet and of the
    /// income statement, compares the profit tax return when an application has it.
    fn manifest(&self) -> engine::Manifest {
        engine::Manifest::new(model::MODULE, "Фінансова звітність")
            .audit_entities::<StatementsEntity>()
            // The signal «Вивантажено без квитанції» of each regulated report applies to any
            // organization (a ФОП files declarations too); the objects of the financial statements
            // narrow it to a legal entity themselves.
            .applies_to_all(
                "сигнал вивантажених звітів без квитанції — будь-якій організації; об'єкти фінансової звітності — юридичній особі",
            )
            .version(env!("CARGO_PKG_VERSION"))
            .summary("Баланс, звіт про фінрезультати, перевірка, затвердження")
            // The forms of its methods are those of the editions it lists (`x-valuesFrom`).
            .values_from(
                "statements.",
                "form",
                "statements.edition.list",
                "код форми (editions[].form)",
            )
            // The financial statements are in the report group of the closing that produces them.
            .report_group(engine::closing::REPORT_GROUP)
            .uses::<dyn engine::ports::ProfitTaxReturn>()
            // The signal «Фінансова звітність не затверджена» reads the deadline of the form's
            // package (regforms::registry::require).
            .gathers::<RegForms>()
            // Uses the employee headcount for the category of the enterprise and the form
            // № 1-підприємництво, when payroll is in the build.
            .uses::<dyn engine::ports::Staffing>()
            .guide(include_str!("../guides/close_year.yaml"))
    }

    /// The registration order sets the order of every registry of the financial statements: the
    /// tables, the reports (each with its print form), the methods, the DPS forms, the warning on
    /// the organization card and the checks of the year.
    fn register(&self, m: &mut ModuleBuilder<'_>) {
        // Declares the КВЕД → NACE 2.1-UA table: the set `statements.kved_nace` of the reference
        // data pack.
        m.reference_sets(&[queries::survey::nace::KVED_NACE_SET]);
        m.contribute::<dyn engine::ports::CashFlowMethod>(ports::cash_flow_method::port());
        model::register(m);
        reports::register(m);
        // Registers the section «Статистика» of the core cards and the warning on the organization
        // card.
        extensions::register(m);
        usecases::register(m);
        regforms::register(m);
        closing::register(m);
        ports::register(m);
        rules::invariants::register(m);
        sections::register(m);
        // «Перевірка обліку»: the controls and the diagnostics of the statements
        review::register(m);
        m.notices::<rules::notices::StatementsNotice>();
        m.notices::<rules::notices::survey::SurveyNotice>();
        m.notices::<rules::notices::category::CategoryNotice>();
    }
}
