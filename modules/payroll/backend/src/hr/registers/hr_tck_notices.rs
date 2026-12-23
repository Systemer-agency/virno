//! Information registers of the notices to the ТЦК (document `hr.tck_notice`, п. 34 Порядку
//! № 1487): `hr.tck_notices` for the hire, dismissal and transfer orders of persons on military
//! registration; `hr.tck_change_notices` for the dated changes of their registration data
//! (`person.dataChanges`, абз. 14 п. 34). Every dimension is typed: the order is a reference to a
//! document, and the change is the person card, the date and the kind. No text key holds an
//! identifier, and the property `textHoldsNoId` reads these registers too.

use chrono::NaiveDate;
use engine::info_meta::InfoRegisterDef;
use engine::people::person::Person;
use engine::typed::{InfoRecordValue, Ref, RegisterRecord};

use super::DocId;
use crate::hr::model::catalogs::person::DataChangeKind;

/// «Кадри: повідомлення ТЦК про накази» — the notice sent about a personnel order (п. 34 Порядку
/// № 1487).
#[derive(RegisterRecord, Debug, Clone, PartialEq)]
#[register(code = NOTICE_REGISTER, label = "Кадри: повідомлення ТЦК про накази", info, overlap = exclusive, class = closing_input, org_scoped)]
pub struct TckNoticeRecord {
    /// The hire, dismissal or transfer order notified.
    #[dim(label = "Наказ")]
    pub order: DocId,
    #[value(label = "Повідомлення")]
    pub notice: Option<DocId>,
    #[value(label = "Надіслано")]
    pub sent_on: Option<NaiveDate>,
}

/// «Кадри: повідомлення ТЦК про зміни облікових даних» — the notice sent about a dated change of
/// the registration data of a person card (абз. 14 п. 34 Порядку № 1487).
#[derive(RegisterRecord, Debug, Clone, PartialEq)]
#[register(code = CHANGE_NOTICE_REGISTER, label = "Кадри: повідомлення ТЦК про зміни облікових даних", info, overlap = exclusive, class = closing_input, org_scoped)]
pub struct TckChangeNoticeRecord {
    /// The person whose card changed.
    #[dim(label = "Фізична особа")]
    pub person: Ref<Person>,
    /// The date of the change (the row of «Зміни облікових даних» of the card).
    #[dim(label = "Дата зміни")]
    pub from: NaiveDate,
    /// The kind of the change ([`DataChangeKind`]).
    #[dim(label = "Вид зміни", ctor = enumeration(DataChangeKind::OPTIONS))]
    pub kind: String,
    #[value(label = "Повідомлення")]
    pub notice: Option<DocId>,
    #[value(label = "Надіслано")]
    pub sent_on: Option<NaiveDate>,
}

/// The definition of the register of the notices about orders ([`TckNoticeRecord`]).
pub fn def() -> InfoRegisterDef {
    TckNoticeRecord::info_def()
}

/// The definition of the register of the notices about changes ([`TckChangeNoticeRecord`]).
pub fn change_def() -> InfoRegisterDef {
    TckChangeNoticeRecord::info_def()
}

pub const NOTICE_REGISTER: &str = "hr.tck_notices";
pub const CHANGE_NOTICE_REGISTER: &str = "hr.tck_change_notices";
