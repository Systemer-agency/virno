//! Register `hr.vacation_days` (balances) — the vacation days by employee, kind and working year:
//! the rights, the used days and the opening balances.

use chrono::NaiveDate;
use engine::kinds::Employee;
use engine::prelude::*;
use engine::typed::{Ref, RegisterRecord};
use kernel::FractionalDays;

use crate::hr::queries::vacation_rights::BALANCE_KINDS;

pub const VACATION_DAYS: &str = "hr.vacation_days";

/// Balance register `hr.vacation_days`: opening balances (+), compensated days (−) and the days
/// of posted vacations (−) by employee, kind and working year.
#[derive(RegisterRecord, Debug, Clone, PartialEq)]
#[register(code = VACATION_DAYS, label = "Кадри: дні відпусток", balance)]
pub struct VacationDaysMove {
    #[dim(label = "Працівник")]
    pub employee: Ref<Employee>,
    /// The kind of the vacation (the codes of `BALANCE_KINDS`).
    #[dim(label = "Вид відпустки", ctor = enumeration(BALANCE_KINDS))]
    pub kind: String,
    /// The first day of the working year.
    #[dim(label = "Робочий рік з")]
    pub work_year: NaiveDate,
    /// Calendar days with a fraction (a quantity resource: a part of a day is kept by the
    /// proportional rights).
    #[resource(label = "Днів")]
    pub days: FractionalDays,
}

/// The definition of the register ([`VacationDaysMove`]).
pub fn def() -> RegisterDef {
    VacationDaysMove::register_def()
}
