//! Information register `hr.allowances` [employee, accrual kind, order] — the regular allowances
//! and extra pays of an employee set by an order from a date (ст. 97 КЗпП): «Призначення /
//! припинення доплати» records the terms from the first day, or that the kind stops from it. The
//! records of one employee and kind follow each other: the latest one on a date is in force.
//! [`crate::hr::queries::allowances`] reads it for the monthly payroll.

use chrono::NaiveDate;
use engine::info_meta::InfoRegisterDef;
use engine::kinds::Employee;
use engine::typed::{InfoRecordValue, Ref, RegisterRecord};
use kernel::{Amount, Percent};

use super::DocId;
use crate::payroll::ACCRUAL_KIND;

pub const ALLOWANCES_REGISTER: &str = "hr.allowances";

/// «Кадри: доплати й надбавки» — the terms of an allowance from a date.
// A later order on the same kind takes the place of the earlier one from its date; both records
// stay: the history of the conditions of pay.
#[derive(RegisterRecord, Debug, Clone, PartialEq)]
#[register(
    code = ALLOWANCES_REGISTER,
    label = "Кадри: доплати й надбавки",
    info, overlap = superseded_by_later, class = closing_input,
    org_scoped
)]
pub struct AllowanceRecord {
    #[dim(label = "Працівник")]
    pub employee: Ref<Employee>,
    /// The accrual kind (the catalog `payroll.accrual_kind` of the payroll: its id).
    #[dim(label = "Вид нарахування", ctor = new(Some(ACCRUAL_KIND)))]
    pub kind: String,
    #[dim(label = "Наказ")]
    pub order: DocId,
    /// The kind is paid from the date of the record; no — it stops from this date.
    #[value(label = "Діє")]
    pub active: bool,
    #[value(label = "Відсоток")]
    pub percent: Option<Percent>,
    #[value(label = "Сума")]
    pub amount: Option<Amount>,
    /// The last day (blank — until another order).
    #[value(label = "Діє до")]
    pub to: Option<NaiveDate>,
    #[value(label = "Повна сума за неповний місяць")]
    pub full_month: bool,
}

/// The definition of the register ([`AllowanceRecord`]).
pub fn def() -> InfoRegisterDef {
    AllowanceRecord::info_def()
}
