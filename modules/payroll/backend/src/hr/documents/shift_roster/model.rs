//! «Графік змінності» as a structure: the header [`ShiftRosterHeader`] (the month, the schedule)
//! and the shifts [`ShiftCell`] (the hours of a shift and its night and evening hours, all
//! [`Hours`]). It is the single source of the form's fields (including the matrix of employees ×
//! days), of their typed reading and of the field identifiers.

use chrono::NaiveDate;
use engine::kinds::{Division, Employee};
use engine::meta::MatrixShape;
use engine::prelude::*;
use engine::typed::{DocFields, DocTables, FieldSet, Ref};
use kernel::Hours;

use super::ShiftRoster;
use crate::hr::model::catalogs::work_schedule::WorkSchedule;

engine::typed_document!(
    ShiftRoster => header = ShiftRosterHeader,
    tables = ShiftRosterTables
);

/// The header of «Графік змінності».
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct ShiftRosterHeader {
    #[field(key, label = "Місяць")]
    pub period: Period,
    #[field(label = "Підрозділ")]
    pub division: Option<Ref<Division>>,
    #[field(label = "Графік роботи", hint = "Змінний графік або графік змінності")]
    pub work_schedule: Ref<WorkSchedule>,
}

/// The shift matrix: employees × days of the month, one shift per cell. After the days come the
/// hours of an employee in the month ([`ShiftRosterEmployeeTotals`]), and under the rows the hours
/// of a day ([`ShiftRosterDayInfo`]). The server sums them into `matrixInfo.cells` of the document
/// ([`super::matrix_info`]); the client adds nothing up.
fn shifts_matrix() -> MatrixShape {
    let c = ShiftCell::F;
    let day = ShiftRosterDayInfo::F.date.name();
    MatrixShape::new(c.employee.name(), c.date.name(), c.hours.name())
        .details(&[c.start.name(), c.night_hours.name(), c.evening_hours.name()])
        .cols_from(ShiftRosterHeader::F.period.name())
        .row_totals(ShiftRosterEmployeeTotals::field_metas())
        .col_attributes(
            ShiftRosterDayInfo::field_metas()
                .into_iter()
                .filter(|f| f.name != day)
                .collect(),
        )
}

/// An employee's totals, shown after the days of the shift matrix: the hours of their shifts in the
/// month and how many of them are at night and in the evening.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct ShiftRosterEmployeeTotals {
    #[field(label = "Годин", read_only)]
    pub total_hours: Option<Hours>,
    #[field(label = "Нічних годин", read_only)]
    pub total_night_hours: Option<Hours>,
    #[field(label = "Вечірніх годин", read_only)]
    pub total_evening_hours: Option<Hours>,
}

/// A column of the shift matrix: a day of the month with the hours of its shifts.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct ShiftRosterDayInfo {
    #[field(label = "Дата", read_only)]
    pub date: NaiveDate,
    #[field(label = "Разом", read_only)]
    pub day_hours: Option<Hours>,
}

/// The table parts of «Графік змінності».
#[derive(DocTables, Debug, Clone, PartialEq)]
pub struct ShiftRosterTables {
    #[table(label = "Зміни", matrix(shifts_matrix()))]
    pub cells: Vec<ShiftCell>,
}

/// A shift of an employee on a day.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct ShiftCell {
    #[field(
        label = "Працівник",
        party(role = EMPLOYEE),
        choice(crate::hr::model::choice::worked_in_month())
    )]
    pub employee: Ref<Employee>,
    #[field(label = "Дата")]
    pub date: NaiveDate,
    /// «ГГ:ХХ» as text that the form check parses (`parse_time`), so that a malformed value gets
    /// its own message.
    #[field(label = "Початок зміни", semantic(FieldSemantic::Time))]
    pub start: Option<String>,
    /// The hours of the shift: more than 0 and not more than 24. The form check enforces this, so a
    /// stored value outside the range can still be read.
    #[field(label = "Годин")]
    pub hours: Hours,
    #[field(label = "Нічних годин", read_only, skip_on_tab)]
    pub night_hours: Option<Hours>,
    #[field(label = "Вечірніх годин", read_only, skip_on_tab)]
    pub evening_hours: Option<Hours>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fields_keep_their_names() {
        assert_eq!(
            ShiftRosterHeader::key_list(),
            ["period", "division", "workSchedule"]
        );
        assert_eq!(ShiftRosterTables::F.cells.name(), super::super::T_CELLS);
        assert_eq!(
            ShiftCell::key_list(),
            [
                "employee",
                "date",
                "start",
                "hours",
                "nightHours",
                "eveningHours"
            ]
        );
    }
}
