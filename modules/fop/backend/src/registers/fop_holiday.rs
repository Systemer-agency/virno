//! Periodic information register `fop.holiday` «ФОП: місяці без єдиного податку»: the months free
//! of the single tax (п. 295.5 ПКУ: a month of vacation, or an illness of 30 days or more), written
//! by the document «Податкова відпустка» (`InfoRegisterDef` for the report builder).

use engine::info_meta::InfoRegisterDef;
use engine::prelude::*;
use engine::typed::{AnyDocRef, FieldEnum, InfoRecordValue, RegisterRecord};

/// Periodic register of tax holidays: dims `[period, document]`, value `{kind}`.
pub const HOLIDAY_REGISTER: &str = HolidayRecord::CODE;

/// The reason of a month without the single tax (п. 295.5 ПКУ).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HolidayKind {
    #[value(
        code = "VACATION",
        label = "Відпустка (один календарний місяць на рік)"
    )]
    Vacation,
    #[value(code = "ILLNESS", label = "Хвороба 30 і більше календарних днів")]
    Illness,
}

/// A month without the single tax. The month (`РРРР-ММ`) is a code dimension; the document keeps
/// records of the same month apart. The reason is the field of the document, as the form has it.
#[derive(RegisterRecord, Debug, Clone, PartialEq)]
#[register(
    code = "fop.holiday",
    label = "ФОП: місяці без єдиного податку",
    info, overlap = exclusive, class = closing_input,
    org_scoped,
    slice_key(&["month"])
)]
pub struct HolidayRecord {
    #[dim(label = "Місяць")]
    pub month: Period,
    #[dim(label = "Документ")]
    pub doc: AnyDocRef,
    #[value(
        label = "Підстава",
        meta = |f: FieldMeta| f.required().default_value(json!(HolidayKind::Vacation.code()))
    )]
    pub kind: Option<HolidayKind>,
}

pub fn def() -> InfoRegisterDef {
    HolidayRecord::info_def()
}
