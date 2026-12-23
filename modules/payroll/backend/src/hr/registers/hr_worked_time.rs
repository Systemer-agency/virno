//! Register `hr.worked_time` (turnovers): the worked time from the day and code cells of posted
//! timesheets, one movement per cell, on its day.

use engine::kinds::Employee;
use engine::prelude::*;
use engine::registers::DimDef;
use engine::typed::{Ref, RegisterRecord};

use crate::hr::model::catalogs::time_code;

pub const WORKED_TIME: &str = "hr.worked_time";

/// The dimension of the П-5 code, labelled like «Р — години роботи, …»: the letter of П-5 with the
/// name of the code (наказ № 489).
fn code_dim(name: &str, label: &str) -> DimDef {
    let labels: Vec<(&str, String)> = time_code::CODES
        .iter()
        .map(|c| (c.letter, format!("{} — {}", c.letter, c.name)))
        .collect();
    let labels: Vec<(&str, &str)> = labels.iter().map(|(c, l)| (*c, l.as_str())).collect();
    DimDef::enumeration(name, label, &labels)
}

/// Turnover register `hr.worked_time`: days and hours by employee and code of П-5.
#[derive(RegisterRecord, Debug, Clone, PartialEq)]
#[register(code = WORKED_TIME, label = "Кадри: відпрацьований час", turnover)]
pub struct WorkedTimeMove {
    #[dim(label = "Працівник")]
    pub employee: Ref<Employee>,
    /// The letter code of П-5 (`hr.time_code::CODES`).
    #[dim(label = "Вид часу (код П-5)", ctor = self::code_dim())]
    pub code: String,
    #[resource(label = "Днів")]
    pub days: i64,
    #[resource(label = "Годин")]
    pub hours: Qty,
}

/// The definition of the register ([`WorkedTimeMove`]).
pub fn def() -> RegisterDef {
    WorkedTimeMove::register_def()
}
