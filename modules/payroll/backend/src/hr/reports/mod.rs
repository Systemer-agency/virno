//! Reports of the HR records: the staffing placement, the vacation schedule, the working time, the
//! personnel history and the personal card П-2, the military registration and the reservation, the
//! journal of discipline and incentives, the turnover, the lists of employees, the deadlines of
//! contracts, the register of sick-leave certificates, the records for the register of insured
//! persons and the data of the заява-розрахунок and of the notice of payment for the portal of the
//! Pension Fund. One report per file; a report with a print form is a folder with `print/`.

pub mod common;
pub mod hr_contract_control;
pub mod hr_discipline_journal;
pub mod hr_employees_list;
pub mod hr_military_check_journal;
pub mod hr_military_control;
pub mod hr_military_list;
pub mod hr_personal_card;
pub mod hr_personnel_history;
pub mod hr_pfu_claim;
pub mod hr_pfu_labour_records;
pub mod hr_pfu_payment_notice;
pub mod hr_reservation_check;
pub mod hr_sick_register;
pub mod hr_staffing;
pub mod hr_turnover;
pub mod hr_vacation_schedule_progress;
pub mod hr_work_time_usage;

use engine::ModuleBuilder;

/// Registers the reports of the area (each folder with a print form registers it too).
pub fn register(m: &mut ModuleBuilder<'_>) {
    m.report(hr_staffing::Staffing).place("hr", 50);
    m.report(hr_vacation_schedule_progress::VacationScheduleProgress)
        .place("hr", 55);
    m.report(hr_work_time_usage::WorkTimeUsage).place("hr", 60);
    m.report(hr_personnel_history::PersonnelHistory)
        .place("hr", 65);
    hr_personal_card::register(m);
    hr_military_list::register(m);
    m.report(hr_military_control::MilitaryControl)
        .place("hr", 71);
    m.report(hr_discipline_journal::DisciplineJournal)
        .place("hr", 62);
    m.report(hr_turnover::Turnover).place("hr", 63);
    m.report(hr_employees_list::EmployeesList).place("hr", 64);
    m.report(hr_contract_control::ContractControl)
        .place("hr", 65);
    m.report(hr_sick_register::SickRegister).place("hr", 66);
    m.report(hr_pfu_labour_records::PfuLabourRecords)
        .place("hr", 67);
    m.report(hr_pfu_claim::PfuClaim).place("payroll", 70);
    m.report(hr_pfu_payment_notice::PfuPaymentNotice)
        .place("payroll", 71);
    m.report(hr_reservation_check::ReservationCheck)
        .place("hr", 73);
    hr_military_check_journal::register(m);
}
