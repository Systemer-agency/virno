//! Payroll and HR module «Зарплата і кадри» (code `payroll`): personnel records, monthly accruals
//! with PDFO, the military levy and ESV, deductions and payments, civil-law contracts, the Дія Сіті
//! regime, closing steps, reports, print forms and the employer's tax forms.
//!
//! The standard module layout with two areas (`README.md` of the crate), each with the same inner
//! layout: [`hr`], «Кадри» (RPC prefix `hr.*`), and [`payroll`], «Зарплата» (`payroll.*`,
//! `diiaCity.*`). The shared parts are [`model`] (the code and the policy section `payroll`),
//! [`domain`] (the notation of dates and amounts), `print` (form helpers of both areas), `sections`
//! (the menu) and [`setup`] (seeders, print samples). `lib.rs` only registers: every folder
//! registers its own contents. The calls below keep the order of every registry (`meta.*`,
//! `rpc.discover`, the seeders of `sys_core_seeders`), in which the documents and methods of the
//! two areas interleave.
#![forbid(unsafe_code)]
#![deny(clippy::float_arithmetic)]
// Two bool parameters or more than three bool fields name a closed enum; an
// exception is `#[expect(clippy::…, reason = "…")]` on the item (xtask rule `clippy-bools`).
#![deny(clippy::fn_params_excessive_bools, clippy::struct_excessive_bools)]
#![cfg_attr(
    test,
    allow(
        clippy::as_conversions,
        clippy::wildcard_enum_match_arm,
        clippy::string_slice,
        clippy::let_underscore_must_use,
        reason = "the `#[cfg(test)]` modules: the rules guard the production code, which \
                  the build without `test` checks; clippy.toml exempts unwrap/expect/panic there"
    )
)]

pub mod documents;
pub mod domain;
pub mod hr;
pub mod model;
pub mod payroll;
mod print;
pub mod queries;
mod review;
mod sections;
pub mod setup;

use engine::prelude::*;

use crate::hr::documents as hd;
use crate::payroll::documents as pd;

/// The `payroll` module.
pub struct PayrollModule;

impl Module for PayrollModule {
    /// One module, two RPC prefixes (the area `hr` is a section of the menu).
    fn manifest(&self) -> Manifest {
        Manifest::new(model::MODULE, "Зарплата і кадри")
            .version(env!("CARGO_PKG_VERSION"))
            .unprinted("payroll.history", model::UNPRINTED)
            .unprinted("hr.vacation_opening", model::UNPRINTED)
            .unprinted("hr.reservation", model::UNPRINTED)
            .summary("Нарахування, податки, ЄСВ, табель")
            // The salaries and personnel records of employees are personal data: every PDF and XLSX
            // of the module is recorded in the change journal (Типовий порядок обробки персональних
            // даних № 1/02-14, п. 3.11).
            .personal_data("зарплата і кадрові дані працівників")
            .report_group("Зарплата")
            // The namespace `payroll.*` in the discovery of the API (`x-namespaces`).
            .rpc_label(model::MODULE, "Зарплата: розрахунок, виплата, звіти")
            // The area «Кадри» with its prefix `hr.*` and its section of the menu.
            .area("hr", "Кадри")
            // Gathers the participants' dividends for annex 4ДФ (ознака 109) from every module that
            // pays income to a natural person (`engine::ports::PersonIncome`, `Many`).
            .gathers::<dyn engine::ports::PersonIncome>()
            // Gathers the DPS forms in the build (`regforms::registry::find`): the hire notice
            // (J3001005) and the warning about a payment made after the payroll return was exported
            // check whether their form is registered. The extension point is `Many`, so the area's
            // own contributions do not declare the reading.
            .gathers::<regforms::RegForms>()
            .applies(model::applies(), model::APPLIES_REASON)
            .guide(include_str!("../guides/payroll_month.yaml"))
            .guide(include_str!("../guides/payroll_summary.yaml"))
            .guide(include_str!("../guides/vacation_pay.yaml"))
    }

    fn register(&self, m: &mut ModuleBuilder<'_>) {
        // The title of its forms in the print sample catalog.
        m.contribute::<::print::samples::SampleGroups>(::print::samples::group("Зарплата і кадри"));
        m.contribute::<::print::samples::Samples>(setup::samples_on_demand::advance());
        m.contribute::<::print::samples::Samples>(setup::samples_on_demand::timesheet());
        model::register(m);
        hr::registers::register_info(m);
        payroll::registers::register(m);
        payroll::model::register(m);
        // The kind of activity of Дія Сіті on the core items and income items (ч. 4 ст. 5 Закону
        // № 1667-IX; the quick card of a new item of a resident).
        payroll::extensions::register(m);
        hr::model::register(m);
        hr::registers::register(m);
        hr::ports::register(m);
        // The fields that follow the document date.
        documents::follow::register(m);
        // The documents, each with its print forms, in the order of `meta.documentTypes`.
        pd::payroll_accrual::register(m);
        pd::salary_payment::register(m);
        hd::hire::register(m);
        hd::hr_transfer::register(m);
        hd::dismissal::register(m);
        hd::vacation::register(m);
        pd::sick_leave::register(m);
        pd::payroll_history::register(m);
        pd::salary_advance::register(m);
        hd::time_sheet::register(m);
        pd::maternity_leave::register(m);
        pd::average_payment::register(m);
        pd::extra_work::register(m);
        hd::suspension::register(m);
        hd::suspension_renewal::register(m);
        hd::military_call_up::register(m);
        hd::vacation_compensation::register(m);
        pd::indexation_base::register(m);
        pd::deduction_order::register(m);
        pd::gph_act::register(m);
        hd::shift_roster::register(m);
        hd::staff_schedule::register(m);
        hd::vacation_opening::register(m);
        hd::salary_change::register(m);
        hd::allowance_order::register(m);
        hd::vacation_schedule::register(m);
        hd::tck_notice::register(m);
        hd::disciplinary_action::register(m);
        hd::disciplinary_removal::register(m);
        hd::incentive_order::register(m);
        hd::business_trip::register(m);
        hd::military_reconciliation::register(m);
        hd::reservation::register(m);
        pd::diia_limit_opening::register(m);
        payroll::closing::register(m);
        payroll::rules::register(m);
        payroll::explain::register(m);
        hr::rules::register(m);
        payroll::reports::register(m);
        hr::reports::register(m);
        // The methods: `payroll.*`, `hr.*`, then `diiaCity.*` and the payment command.
        payroll::usecases::register(m);
        hr::usecases::register(m);
        payroll::usecases::register_after_hr(m);
        payroll::regforms::register(m);
        hr::regforms::register(m);
        sections::register(m);
        review::register(m);
        setup::register(m);
    }
}
