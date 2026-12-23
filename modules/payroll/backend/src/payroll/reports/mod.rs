//! Payroll reports: `payroll.sheet` (розрахункова відомість), `payroll.payslip` (розрахунковий
//! лист), `payroll.tax_report` (зведення ПДФО / ВЗ / ЄСВ у стилі J0500111),
//! `payroll.vacation_balances`, `payroll.tax_quarterly` (F0500111 by months),
//! `payroll.diia_city_limit`, `payroll.diia_city_annual` (the data of the report to Мінцифри, with
//! a print form), `payroll.diia_city_qualified_income` and the Держстат forms with row codes:
//! `payroll.stat_1pv`, `payroll.stat_1pv_quarterly`, `payroll.stat_3borg`
//! ([`crate::payroll::reports::stat`]). One report per file; a report with a print form is a folder
//! with `print/`.

pub mod common;
pub mod diia_city_annual;
pub mod diia_city_limit;
pub mod diia_city_qualified;
pub mod pay_terms;
pub mod payroll_sheet;
pub mod payroll_tax_quarterly;
pub mod payroll_tax_report;
pub mod payslip;
pub mod stat;
pub mod stat_1pv;
pub mod stat_1pv_quarterly;
pub mod stat_3borg;
pub mod vacation_balances;

use engine::ModuleBuilder;
use engine::app::{ItemRef, Menu};
use engine::{Placement, Visibility};

/// Registers the reports of the area (each folder with a print form registers it too).
pub fn register(m: &mut ModuleBuilder<'_>) {
    m.report(payroll_sheet::PayrollSheet);
    m.report(pay_terms::PayTermsReport);
    payslip::register(m);
    m.report(payroll_tax_report::PayrollTaxReport);
    m.report(vacation_balances::VacationBalances)
        .place("hr", 40);
    // The forms of the tax calculation depend on the payer: F0500111 is for a ФОП-роботодавець
    // (J0500111, among the forms for ДПС, is for a legal entity, `sections.rs`), and the reports of
    // Дія Сіті are for a resident.
    m.report(payroll_tax_quarterly::PayrollTaxQuarterly);
    m.menu(Menu::place(
        ItemRef::report("payroll.tax_quarterly"),
        Placement::new("payroll", "reports", 40).visible(Visibility::fop()),
    ));
    m.report(diia_city_limit::LimitReport);
    m.menu(Menu::place(
        ItemRef::report(diia_city_limit::LIMIT_REPORT),
        Placement::new("payroll", "reports", 95)
            .visible(Visibility::flag(engine::ProfileFlag::DiiaCityResident)),
    ));
    m.report(stat_1pv::Stat1PvMonthly);
    for p in stat_1pv::placements() {
        m.menu(Menu::place(ItemRef::report(stat_1pv::STAT_1PV), p));
    }
    m.report(stat_1pv_quarterly::Stat1PvQuarterly);
    for p in stat_1pv_quarterly::placements() {
        m.menu(Menu::place(
            ItemRef::report(stat_1pv_quarterly::STAT_1PV_QUARTERLY),
            p,
        ));
    }
    m.report(stat_3borg::Stat3Borg);
    for p in stat_3borg::placements() {
        m.menu(Menu::place(ItemRef::report(stat_3borg::STAT_3BORG), p));
    }
    m.report(diia_city_qualified::QualifiedReport);
    for p in diia_city_qualified::placements() {
        m.menu(Menu::place(
            ItemRef::report(diia_city_qualified::QUALIFIED_REPORT),
            p,
        ));
    }
    diia_city_annual::register(m);
}
