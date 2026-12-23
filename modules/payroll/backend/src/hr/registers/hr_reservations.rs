//! Information register `hr.reservations` [employee]: the reservation of an employee liable for
//! military service (Порядок бронювання, постанова КМУ від 27.01.2023 № 76). «Бронювання
//! працівника» records its state from its date, and `hr::queries::military` reads the last one.

use chrono::NaiveDate;
use engine::info_meta::InfoRegisterDef;
use engine::kinds::Employee;
use engine::typed::{AnyDocRef, InfoRecordValue, Ref, RegisterRecord};

use crate::hr::documents::reservation::{RESERVATION_STATUSES, RESERVATIONS_REGISTER};
use crate::hr::model::catalogs::critical_decision::CriticalDecision;

/// «Кадри: бронювання військовозобов'язаних» — the reservation in force of an employee.
// A state from a date (Подано → Заброньовано → Анульовано). A later document of the same day
// supersedes the earlier one (Порядок бронювання № 76 does not forbid two changes of the state in
// one day); both records stay, and reads take the later one.
#[derive(RegisterRecord, Debug, Clone, PartialEq)]
#[register(
    code = RESERVATIONS_REGISTER,
    label = "Кадри: бронювання військовозобов'язаних",
    info, overlap = superseded_by_later, class = closing_input,
    org_scoped
)]
pub struct ReservationRecord {
    #[dim(label = "Працівник")]
    pub employee: Ref<Employee>,
    /// The state (the codes of `RESERVATION_STATUSES`).
    #[value(label = "Стан", ctor = enumeration(RESERVATION_STATUSES))]
    pub status: Option<String>,
    #[value(label = "Рішення про критичність")]
    pub decision: Option<Ref<CriticalDecision>>,
    #[value(label = "Діє до")]
    pub valid_to: Option<NaiveDate>,
    #[value(label = "Бронювання")]
    pub doc: Option<AnyDocRef>,
}

/// The definition of the register ([`ReservationRecord`]).
pub fn def() -> InfoRegisterDef {
    ReservationRecord::info_def()
}
