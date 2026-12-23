//! Primary register `fop.status_marks` «Зміни податкового статусу»: a movement of the document
//! «Податковий статус» that makes the calculator `fop.income` recalculate the book from its date
//! (the income book depends on the status).

use engine::prelude::*;
use engine::typed::RegisterRecord;

use crate::model::status::StatusReason;

/// Primary register marking the status documents: a change of status recalculates the book.
pub const STATUS_MARKS: &str = StatusMarkRecord::CODE;

/// A marker of a status document.
#[derive(RegisterRecord, Debug, Clone, PartialEq)]
#[register(
    code = "fop.status_marks",
    label = "Зміни податкового статусу",
    turnover
)]
pub struct StatusMarkRecord {
    #[dim(label = "Підстава")]
    pub reason: StatusReason,
    #[resource(label = "Кількість")]
    pub count: i64,
}

pub fn def() -> RegisterDef {
    StatusMarkRecord::register_def()
}
