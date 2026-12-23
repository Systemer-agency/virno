//! Information register `hr.disciplinary` [employee, action]: the disciplinary actions of an
//! employee (ст. 147, 151 КЗпП). «Наказ про дисциплінарне стягнення» records the action from its
//! date (active, with the end date of its term), and «Зняття дисциплінарного стягнення» records it
//! again as removed (ч. 2 ст. 151 КЗпП). `hr::queries::discipline` reads it.

use chrono::NaiveDate;
use engine::info_meta::InfoRegisterDef;
use engine::kinds::Employee;
use engine::typed::{AnyDocRef, InfoRecordValue, Ref, RegisterRecord};

use crate::hr::documents::disciplinary_action::DisciplinaryAction;
use crate::hr::queries::discipline::{DISCIPLINARY_REGISTER, KINDS};

/// «Кадри: дисциплінарні стягнення» — the state of each action of an employee.
// The state of an action from a date. «Зняття дисциплінарного стягнення» records the same action
// again as removed, possibly on the day of the order; both records stay, and reads take the later
// one.
#[derive(RegisterRecord, Debug, Clone, PartialEq)]
#[register(
    code = DISCIPLINARY_REGISTER,
    label = "Кадри: дисциплінарні стягнення",
    info, overlap = superseded_by_later, class = closing_input,
    org_scoped
)]
pub struct DisciplinaryRecord {
    #[dim(label = "Працівник")]
    pub employee: Ref<Employee>,
    #[dim(label = "Наказ про стягнення")]
    pub action: Ref<DisciplinaryAction>,
    /// The kind of the action (the codes of `queries::discipline::KINDS`).
    #[value(label = "Вид стягнення", ctor = enumeration(KINDS))]
    pub kind: Option<String>,
    #[value(label = "Застосовано")]
    pub from: Option<NaiveDate>,
    #[value(label = "Діє до")]
    pub to: Option<NaiveDate>,
    #[value(label = "Діє")]
    pub active: bool,
    #[value(label = "Зняття стягнення")]
    pub removed_by: Option<AnyDocRef>,
}

/// The definition of the register ([`DisciplinaryRecord`]).
pub fn def() -> InfoRegisterDef {
    DisciplinaryRecord::info_def()
}
