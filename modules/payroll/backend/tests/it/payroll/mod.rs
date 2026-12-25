//! Integration tests of `mod-payroll` through `engine::testing::TestApp` (RPC as the client
//! uses it). Every expected number is computed by hand in the comments.

mod absence_window;
mod absences;
mod advance;
mod average_stamp;
mod benefit;
mod choice;
mod closing;
mod common;
mod damaged;
mod explain;
mod explain_payments;
mod explain_salary;
mod explain_z4;
mod hr_docs;
mod hr_seeders;
mod invariants;
mod lifecycle;
mod month_facts;
mod norms;
mod payment;
mod regforms;
mod reports;
mod retro;
mod rules;
mod salary;
mod settlements;
mod timesheet;
mod verdicts;
