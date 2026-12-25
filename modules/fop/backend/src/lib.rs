//! Sole proprietors (FOP) and the single tax: groups 1–3, legal entities of the 3rd group, the
//! income book, limits, ЄП, ВЗ and ЄСВ за себе, the declarations F0103309 / F0103407 / J0103509.
//!
//! **Model**. A FOP uses the same documents and a *technical* ledger under the chart of accounts
//! 291. The registers required by law are built from operational registers:
//!
//! * the dated status is this module's part (an extension) of the core document «Податковий
//!   статус», stored in the periodic register `fop.tax_status`; the organization card shows the
//!   status «на сьогодні», computed by the core;
//! * the income book is the turnover register `fop.income`. The calculator `fop.income` writes it
//!   from the core register `cash` (касовий метод, п. 292.6 ПКУ), from manual records
//!   (`fop.income_entry`) and on status changes; the part of a receipt above the limit is split off
//!   at 15 % (п. 293.4 ПКУ);
//! * paid expenses of VAT payers and of the general system are in the register `fop.expense`;
//! * ЄП / ВЗ / ЄСВ / ПДФО are accrued by closing steps 64–67 on 949, with checks 15–17;
//! * the wizard «Нове підприємство» creates the first status in the step `fop.setup` of
//!   `org.create`;
//! * declarations are the documents `fop.declaration`, `fop.single_tax_legal_declaration`, with the
//!   XML F0103309 and annex F0133109 through `regforms`, and print forms.
//!
//! Standard module layout (`README.md` of the crate): `lib.rs` only registers; every folder
//! registers its own contents: [`model`], [`registers`], [`documents`] (each with its print forms),
//! [`calculators`], [`closing`], [`reports`] (each with its print form), [`regforms`], [`usecases`]
//! (RPC methods `fop.*`), [`setup`]. [`domain`] holds the pure rules, [`queries`] the reads shared
//! by several folders.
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
pub mod regforms;
pub mod registers;
pub mod reports;
pub mod review;
pub mod rules;
mod sections;
pub mod setup;
pub mod usecases;

use engine::prelude::*;

/// The `fop` module.
pub struct FopModule;

impl Module for FopModule {
    /// Owns the `fop.*` methods, the `fop` policy section and the income limit recipe
    /// (`api.guide`). It adds the single tax payer's part to the core's «Податковий статус»
    /// ([`extensions::tax_status`]) and reads the core register `cash`, the ledger and the core
    /// catalogs.
    fn manifest(&self) -> engine::Manifest {
        use engine::Visibility;
        engine::Manifest::new(model::MODULE, "ФОП і єдиний податок")
            .version(env!("CARGO_PKG_VERSION"))
            .unprinted("fop.income_entry", model::UNPRINTED)
            .unprinted("fop.opening", model::UNPRINTED)
            .unprinted("fop.tax_holiday", model::UNPRINTED)
            .unprinted("fop.esv_base", model::UNPRINTED)
            .summary("Єдиний податок, книга доходів, декларація")
            // A ФОП or a payer of the single tax (a ТОВ of the 3rd group too): the groups of
            // `taxSystem` one by one, a condition of visibility has no prefix.
            .applies(
                Visibility::any([
                    Visibility::fop(),
                    Visibility::flag(engine::ProfileFlag::SingleTax1),
                    Visibility::flag(engine::ProfileFlag::SingleTax2),
                    Visibility::flag(engine::ProfileFlag::SingleTax3),
                ]),
                "ФОП і єдиний податок",
            )
            .guide(include_str!("../guides/fop_income_limit.yaml"))
            // Reads the employees of a ФОП employer and of a single tax payer (for the group staff
            // limits, п. 291.4 ПКУ) when the payroll module provides them; without it there are no
            // long absences to leave out (`queries::staff`).
            .uses::<dyn engine::ports::Staffing>()
            .uses::<dyn engine::ports::AssetUsage>()
            .uses::<dyn engine::ports::LeasedAssets>()
    }

    fn register(&self, m: &mut ModuleBuilder<'_>) {
        // The title of its forms in the print sample catalog.
        m.contribute::<::print::samples::SampleGroups>(::print::samples::group(
            "ФОП і єдиний податок",
        ));
        model::register(m);
        registers::register(m);
        // Register reports before documents so that the print forms keep their order (the income
        // book, then the declaration), which is the order of `print-samples`.
        reports::register(m);
        documents::register(m);
        calculators::register(m);
        closing::register(m);
        rules::register(m);
        // The «Перевірка обліку» checks: the use of the income limit and the calendar deadlines.
        review::register(m);
        // The form F0103309 before the methods `fop.*` (the order of `regforms.form.list`).
        regforms::register(m);
        usecases::register(m);
        setup::register(m);
        sections::register(m);
    }
}
