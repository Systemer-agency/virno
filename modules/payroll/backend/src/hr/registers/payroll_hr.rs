//! Information register `payroll.hr` «Кадри: умови праці»: the employment terms set by the
//! personnel orders (hire, transfer, dismissal), by employee, from the date the order takes effect.

use chrono::NaiveDate;
use engine::info_meta::InfoRegisterDef;
use engine::kinds::{Division, Employee};
use engine::people::position::Position;
use engine::prelude::*;
use engine::typed::{FieldEnum, InfoRecordValue, Ref, RegisterRecord};

use super::DocId;
use crate::hr::documents::hr_transfer::TRANSFER_KINDS;
use crate::hr::model::catalogs::employee::ContractKind;
use crate::hr::model::catalogs::work_schedule::WorkSchedule;
use crate::hr::model::work_rate::WorkRate;

/// The event of a record of `payroll.hr`.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TermsEvent {
    #[value(code = "HIRE", label = "Прийняття на роботу")]
    Hire,
    #[value(code = "TRANSFER", label = "Переведення")]
    Transfer,
    #[value(code = "DISMISSAL", label = "Звільнення")]
    Dismissal,
}

/// «Кадри: умови праці»: a record per personnel order (hire, transfer, dismissal) and employee from
/// the date the order takes effect. `d2` keeps orders of one date apart, so the slice of the last
/// records is by the employee: the terms in force on the date.
///
/// The orders write the value key for key (`documents::common::terms_record`, `null` included); a
/// transfer adds `expenseAccount`, a key that the definition does not describe.
#[derive(RegisterRecord, Debug, Clone, PartialEq)]
#[register(
    code = HR_REGISTER,
    label = "Кадри: умови праці",
    info,
    overlap = exclusive, class = closing_input,
    org_scoped,
    slice_key(&[Self::F.employee.name()])
)]
pub struct HrTermsRecord {
    #[dim(label = "Працівник")]
    pub employee: Ref<Employee>,
    #[dim(label = "Наказ")]
    pub order: DocId,
    #[value(label = "Подія")]
    pub event: Option<TermsEvent>,
    /// The kind of a transfer (the codes of `TRANSFER_KINDS`).
    #[value(label = "Вид переведення", ctor = enumeration(TRANSFER_KINDS))]
    pub kind: Option<String>,
    #[value(label = "Підрозділ")]
    pub division: Option<Ref<Division>>,
    #[value(label = "Посада")]
    pub position: Option<Ref<Position>>,
    #[value(label = "Оклад")]
    pub salary: Option<Amount>,
    #[value(label = "Ставка")]
    pub work_rate: Option<WorkRate>,
    #[value(label = "Графік роботи")]
    pub work_schedule: Option<Ref<WorkSchedule>>,
    #[value(label = "Вид трудового договору")]
    pub contract_kind: Option<ContractKind>,
    #[value(label = "Строк договору до")]
    pub contract_end: Option<NaiveDate>,
    #[value(label = "Випробування до")]
    pub probation_end: Option<NaiveDate>,
    #[value(label = "На час відсутності працівника")]
    pub replaces_employee: Option<Ref<Employee>>,
    #[value(label = "Тимчасово по")]
    pub end_date: Option<NaiveDate>,
    #[value(label = "Підвищення окладу: місяць стає базовим для індексації")]
    pub indexation_raise: bool,
    #[value(label = "Повернення після тимчасового переведення")]
    pub return_of_temp: bool,
    #[value(label = "Номер наказу")]
    pub number: Option<String>,
}

impl HrTermsRecord {
    /// The event of a stored record. `None` means there is none, or the record does not read as the
    /// structure; readers skip such a record, like one with an unknown event.
    pub fn event_of(r: &engine::info::InfoRecord) -> Option<TermsEvent> {
        // saturate: the program wrote this value itself (a card, an id, a period in its own JSON);
        // an unreadable one is treated as missing
        HrTermsRecord::from_record(r).ok().and_then(|x| x.event)
    }
}

/// The definition of the register ([`HrTermsRecord`]).
pub fn def() -> InfoRegisterDef {
    HrTermsRecord::info_def()
}

/// Periodic information register with personnel orders (dims: employee, order document).
pub const HR_REGISTER: &str = "payroll.hr";
