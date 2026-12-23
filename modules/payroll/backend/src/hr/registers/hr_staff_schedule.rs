//! Information register `hr.staff_schedule`: the staffing table in force. Every posted
//! `hr.staff_schedule` writes one record from its effective date.

use chrono::NaiveDate;
use engine::info_meta::InfoRegisterDef;
use engine::typed::{FieldEnum, InfoRecordValue, RegisterRecord};

use super::DocId;
use crate::hr::documents::staff_schedule::STAFF_SCHEDULE;

/// The scope of a staffing table: the organization (one key).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StaffScope {
    #[value(code = "ORG", label = "Організація")]
    Org,
}

/// «Кадри: штатний розпис» — the staffing table in force from its date (one key `org`).
#[derive(RegisterRecord, Debug, Clone, PartialEq)]
#[register(code = STAFF_REGISTER, label = "Кадри: штатний розпис", info, overlap = exclusive, class = closing_input, org_scoped)]
pub struct StaffScheduleRecord {
    #[dim(label = "Область дії")]
    pub scope: StaffScope,
    /// The posted staffing table (a reference to the document type, as the register describes
    /// it).
    #[value(label = "Штатний розпис", ctor = reference(STAFF_SCHEDULE))]
    pub doc: Option<DocId>,
    #[value(label = "Вводиться в дію з")]
    pub effective_date: Option<NaiveDate>,
}

/// The definition of the register ([`StaffScheduleRecord`]).
pub fn def() -> InfoRegisterDef {
    StaffScheduleRecord::info_def()
}

pub const STAFF_REGISTER: &str = "hr.staff_schedule";
