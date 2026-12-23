//! A module template for the engine SDK: copy the crate, rename `template` to your module's code
//! and replace the subject. It is a complete small module with one short example of each of the
//! five concepts of the module API: the manifest, the verbs of [`ModuleBuilder`], an extension of a
//! core object (`extensions/`), a contribution to a core extension point, and a document read
//! through a capability and its view. The subject is valuables that a custodian holds for their
//! owner (поклажодавець) on the off-balance sub-account 023 «Матеріальні цінності на
//! відповідальному зберіганні» (Інструкція № 291, рах. 02; ЦКУ гл. 66 «Зберігання»). The crate
//! README explains every file.
//!
//! * [`model`]: the code, the account, the catalog «Місце зберігання», the policy option with its
//!   check (a contribution to the extension point `PolicyChecks`), the role of the owner;
//! * [`registers`]: `template.balance` with its ledger mirror on 023, `template.place_balance`
//!   maintained by the calculator;
//! * [`documents`]: «Операція відповідального зберігання» with its print form; it can be based on
//!   an acceptance or on a return to a supplier (a capability with its view);
//! * [`calculators`], [`closing`]: the valuables by place (`DerivedTx`) and the month-end check of
//!   closed places (`StepCtx`);
//! * [`extensions`]: the safekeeping contract on the core's counterparty card;
//! * [`domain`] (pure), [`rules`] (one rule for each core template), [`queries`], [`reports`],
//!   [`usecases`]; the menu is in `sections.rs`;
//! * [`model::access`]: permissions: a closed report, a special permission, the module's own brick
//!   and seeded role, and its additions to a core brick and a core role.
//!
//! The module is not registered in `server::app_builder()`. Its tests run on
//! `engine::testing::TestApp` with the module added (`tests/it/`), its accounting scenarios on the
//! full application plus the module.
//!
//! **Types, not strings**: documents, cards, register records and report parameters are structs, a
//! reference is `Ref<T>`, an enumeration is a `FieldEnum`, an account is a typed constant of the
//! chart (`engine::acc`). **Compiler-enforced rules**: production code has no `unwrap` / `expect`,
//! no `as` and no `_ =>` on an accounting enum; an exception is
//! `#[expect(clippy::…, reason = "…")]`.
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
pub mod queries;
pub mod registers;
pub mod reports;
pub mod review;
pub mod rules;
mod sections;
pub mod usecases;

use engine::prelude::*;

/// The version of the module (`Manifest::version`, `meta.modules`).
pub const VERSION: &str = "0.1.0";

/// The `template` module.
pub struct TemplateModule;

impl Module for TemplateModule {
    /// Who the module is and what it consumes. The code is the namespace of the module's methods
    /// (`template.*`), rules and tables, with nothing to declare; the manifest adds only what does
    /// not follow from the code. An extension point is declared by its arity, so a mismatch does
    /// not compile:
    ///
    /// ```
    /// use engine::Manifest;
    /// Manifest::new("custody", "Відповідальне зберігання")
    ///     // a service the module cannot work without (`One`): `build` fails without the module
    ///     // that contributes it, `r.service::<P>()` (mod-production)
    ///     .requires::<dyn engine::stock::CostingProvider>()
    ///     // an optional point (`Optional`): `r.port::<P>()` is `None` without a contribution
    ///     .uses::<dyn engine::WorkCalendar>()
    ///     // a point of many contributions (`Many`), `r.contributions::<P>()`
    ///     .gathers::<engine::policy_checks::PolicyChecks>();
    /// ```
    /// ```compile_fail
    /// // the work calendar is optional: a module cannot require it
    /// engine::Manifest::new("custody", "").requires::<dyn engine::WorkCalendar>();
    /// ```
    fn manifest(&self) -> Manifest {
        Manifest::new(model::MODULE, "Відповідальне зберігання (шаблон модуля)")
            // Which organizations the module applies to; every module must state this.
            .applies_to_all("відповідальне зберігання може мати будь-яка організація")
            .version(VERSION)
            .summary("Цінності поклажодавців на субрахунку 023")
            // A recipe of api.guide (`.guide(include_str!("../guides/<topic>.yaml"))`) or why there
            // is none and where an agent finds the way (D13).
            .without_guide("шаблон модуля: рецепт пише модуль, створений з шаблону; шлях — api.module template")
            // A storage term that ends on a day off moves to the next working day (ЦКУ ст. 254
            // ч. 5): by the production calendar if the application has one, otherwise by the
            // calendar of the norms (`documents::template_operation`). Not `requires`, because the
            // template builds alone on the core (`tests/it/checklist.rs`).
            .uses::<dyn engine::WorkCalendar>()
    }

    /// Only builder verbs, folder by folder: each object is owned by the module that declares it,
    /// without having to name it. The order of the calls is the order of every registry (catalogs,
    /// registers, documents, calculators, steps, rules, reports, methods, the menu), so it stays
    /// the same as the module grows.
    fn register(&self, m: &mut ModuleBuilder<'_>) {
        model::register(m);
        registers::register(m);
        documents::register(m);
        calculators::register(m);
        closing::register(m);
        rules::register(m);
        reports::register(m);
        // «Перевірка обліку»: a review with a threshold
        review::register(m);
        usecases::register(m);
        extensions::register(m);
        sections::register(m);
        model::access::register(m);
    }
}
