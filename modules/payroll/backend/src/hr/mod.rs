//! The «Кадри» area (`hr`, the RPC prefix `hr.*`): the personnel records. It covers employee and
//! position cards, personnel orders, the timesheet and work schedules, the staffing table, vacation
//! rights and the vacation schedule, disciplinary and incentive orders, business trips, military
//! registration and reservation, and their reports and print forms.
//!
//! It follows the standard sub-layout: [`model`] (the fields and the rules of the card extensions,
//! the catalogs, the policy section `hr`, the parameters, the production calendar, the choice
//! predicates), [`extensions`] (what the area adds to the core cards and to the forms of other
//! modules), [`registers`], [`documents`] (one folder per document with its print forms),
//! [`queries`] (the employment timeline and absences, the vacation rights, the staffing, the
//! personnel events, the military registration), [`reports`], [`regforms`], [`print`](mod@print),
//! [`ports`] (the personnel records for the single tax and the statements), [`rules`] (the
//! integrity rules: the notice of hire) and [`usecases`]. The crate root registers them in the
//! order of the registries.

pub mod documents;

/// The only place that reads a person's sex.
pub use model::person::{PersonSex, person_sex};
/// The notices of the «Кадри» cards: Д5 of the payroll returns gives the one for a hire without an
/// order with the same code.
pub(crate) use rules::notices::HrCardNotice;
pub mod extensions;
pub mod model;
pub mod ports;
pub mod print;
pub mod queries;
pub mod regforms;
pub mod registers;
pub mod reports;
pub mod rules;
pub mod usecases;

// The facade of «Кадри»: what the area provides to «Зарплата» (the boundary between the areas).
// «Зарплата» names these items as `crate::hr::<item>` and never by a path into a folder or a file
// of the area; the xtask check `area-refs` counts every reference (`deep` is 0, `facade` is a
// ratchet). A name that makes sense only with its module gets a fuller one here (`collect` →
// `collect_diagnostics`). Adding an item is a conscious decision: add it to the group it belongs
// to.

// The card of the employee with its personnel fields, the positions, the work schedules.
pub(crate) use model::catalogs::employee::{
    EMPLOYEE, EXPENSE_ACCOUNTS, Employee, EmployeeJob, EmploymentType, digits,
};
// These give the values of the analytic types of a cost address that the wage side takes (from an
// employee card and from a contract of a contractor).
pub(crate) use model::catalogs::employee::{wage_dims_of, wage_hidden_parts};
// The rights to additional leave on the employee card: a category that is paid sick leave in full
// regardless of the tenure (п. 5 ч. 1 ст. 17 Закону № 1105-XIV) is known from them.
pub(crate) use model::catalogs::employee::{VacationRightKind, vacation_right_rows};
pub(crate) use model::catalogs::position::{POSITION, SEEDED_POSITIONS};
pub(crate) use model::catalogs::work_schedule::{
    NormBasis, ScheduleKind, Schedules, critical_infrastructure_week,
};
// The night window in force on a date and its length (ст. 54 КЗпП): the most night hours of a day
// of «Робота понад норму».
pub(crate) use documents::shift_roster::night_of_day;
// The production calendar and day arithmetic over a span.
pub(crate) use model::calendar::{Calendar, calendar_days, days, split_by_month};
// The person behind the card: the data of the natural person and the right to the social tax
// benefit.
pub(crate) use model::person::{PersonInfo, PspDecision, age_on};
// The employee choice predicates for a month, and the `hr` policy section.
pub(crate) use model::choice::{paid_in_month, worked_in_month, worked_in_range, works_on};
pub(crate) use model::policy::{HrPolicy, VacationDaysRounding};
// The hour norm behind the hourly overtime rate under summarized time accounting, by the policy
// `hr.summarizedRateMonth`.
pub(crate) use model::policy::summarized_rate_norm_t;
// The employment timeline and the absences, the codes of the documents it reads.
pub(crate) use queries::employment::{
    Absence, AbsenceKind, Absences, Terms, Timeline, absence_of, card_hire_applies, doc_types,
    new_workplace_month,
};
// The employment dimensions on a date: the only input of the postings.
pub(crate) use queries::employment_dims::{PayBasis, WageDims, WagePlaces};
pub(crate) use queries::staff_days::{Card, ListRule, StaffRules};
// The sick pay percentage that the insurance tenure of the person card gives.
pub(crate) use queries::card::offered_sick_percent;
// The headcount, the vacation rights, the personnel diagnostics of the closing check, the regular
// allowances of the orders.
pub(crate) use queries::advance_vacation::{AdvanceDismissal, advance_dismissals, vacation_months};
pub(crate) use queries::allowances::{AllowanceSize, AllowanceSpan, allowances};
pub(crate) use queries::diagnostics::collect as collect_diagnostics;
pub(crate) use queries::headcount::{Headcount, headcount, leaves_list_on};
pub(crate) use queries::vacation_rights::{
    Rights as VacationRights, rights as vacation_rights, round_days,
};
// The registers of the area that the calculation reads.
pub(crate) use model::work_rate::WorkRate;
pub(crate) use registers::hr_staff_schedule::STAFF_REGISTER;
pub(crate) use registers::hr_vacation_days::VACATION_DAYS;
pub(crate) use registers::hr_worked_time::{WORKED_TIME, WorkedTimeMove};
pub(crate) use registers::payroll_hr::{HR_REGISTER, TermsEvent};
// The personnel documents the calculation reads: their codes, the data of the timesheet, the shared
// preview of a document that pays by the average (the decision on an overpayment is the one of the
// documents paid by the average and of the row of the timesheet with idle days).
pub(crate) use documents::average_check::OverpaymentDecision;
pub(crate) use documents::business_trip::BUSINESS_TRIP;
pub(crate) use documents::common::{
    Preview, average_gap_warning, check_absence, document_average_100, load_employee_opt,
    preview_inputs,
};
pub(crate) use documents::dismissal::{Dismissal, DismissalBasis};
pub(crate) use documents::incentive_order::payroll_rows_t as incentive_payroll_rows_t;
pub(crate) use documents::staff_schedule::{STAFF_SCHEDULE, T_UNITS as T_STAFF_UNITS};
pub(crate) use documents::time_sheet::cells::{Planner, SheetHours, posted_hours_of_months};
pub(crate) use documents::time_sheet::{TIMESHEET_DOC, Timesheets};
pub(crate) use documents::vacation::{Vacation, VacationHeader, annual_excess};
pub(crate) use rules::hire_notice::HIRE_NOTICE_SUBMITTED;
// The typed fields of «Кадри» that «Зарплата» reads with their declared labels (strict reads named
// by the declaration, not by a key).
pub(crate) use documents::dismissal::DismissalHeader;
pub(crate) use documents::time_sheet::cells::T_CELLS as T_TIMESHEET_CELLS;
pub(crate) use documents::time_sheet::model::TimesheetCell;
pub(crate) use documents::time_sheet::{T_ROWS as T_TIMESHEET_ROWS, TimesheetRow};
pub(crate) use model::catalogs::position::{PositionHr, PositionProfession, classifier_code};
pub(crate) use model::catalogs::profession::ProfessionData;
pub(crate) use registers::payroll_hr::HrTermsRecord;
