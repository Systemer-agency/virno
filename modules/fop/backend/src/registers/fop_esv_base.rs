//! Periodic information register `fop.esv_base` «ФОП: база ЄСВ за себе»: the base chosen by the
//! entrepreneur for a month, written by the document «База ЄСВ за себе» (`InfoRegisterDef` for
//! the report builder).

use engine::info_meta::InfoRegisterDef;
use engine::prelude::*;
use engine::typed::{AnyDocRef, InfoRecordValue, RegisterRecord};

/// Periodic register of the chosen ЄСВ base: dims `[period, document]`, value `{base}`.
pub const ESV_BASE_REGISTER: &str = EsvBaseRecord::CODE;

/// The base for a month. The month (`РРРР-ММ`) is a code dimension; the document keeps records of
/// the same month apart.
#[derive(RegisterRecord, Debug, Clone, PartialEq)]
#[register(
    code = "fop.esv_base",
    label = "ФОП: база ЄСВ за себе",
    info, overlap = exclusive, class = closing_input,
    org_scoped,
    slice_key(&["month"])
)]
pub struct EsvBaseRecord {
    #[dim(label = "Місяць")]
    pub month: Period,
    #[dim(label = "Документ")]
    pub doc: AnyDocRef,
    #[value(label = "База ЄСВ")]
    pub base: Option<Amount>,
}

pub fn def() -> InfoRegisterDef {
    EsvBaseRecord::info_def()
}
