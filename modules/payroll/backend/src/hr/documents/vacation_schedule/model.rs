//! «Графік відпусток» as types: the header [`VacationScheduleHeader`] (the year as [`Year`]), the
//! planned vacations [`ScheduleRow`] (the days as calendar [`Days`]) and the total. These types are
//! the only source of the fields of the form, their typed reading and their identifiers.

use chrono::NaiveDate;
use engine::kinds::{Division, Employee};
use engine::prelude::*;
use engine::typed::{DocFields, DocTables, DocTotals, FieldEnum, Ref};
use kernel::{Days, Year};

use super::VacationSchedule;

engine::typed_document!(
    VacationSchedule => header = VacationScheduleHeader,
    tables = VacationScheduleTables,
    totals = VacationScheduleTotals
);

/// The kinds a schedule plans, the paid annual vacations: the values of [`super::PLANNED_KINDS`],
/// in its order.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PlannedKind {
    #[value(code = "ANNUAL", label = "Щорічна основна")]
    Annual,
    #[value(code = "ADDITIONAL", label = "Щорічна додаткова")]
    Additional,
    #[value(code = "CHILDREN", label = "Працівникам, які мають дітей")]
    Children,
    #[value(code = "CHORNOBYL", label = "Додаткова (ЧАЕС)")]
    Chornobyl,
    /// ст. 16-2 Закону «Про відпустки»: planned as the Chornobyl leave.
    #[value(code = "VETERAN", label = "Додаткова (ст. 16-2)")]
    Veteran,
}

/// The header of «Графік відпусток».
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct VacationScheduleHeader {
    /// The year of the schedule (a number field of the form: `ctor = int`).
    #[field(key, label = "Рік", ctor = int, plain)]
    pub year: Year,
    #[field(label = "Підрозділ", hint = "Порожньо — уся організація")]
    pub division: Option<Ref<Division>>,
}

/// The table parts of «Графік відпусток».
#[derive(DocTables, Debug, Clone, PartialEq)]
pub struct VacationScheduleTables {
    #[table(label = "Відпустки")]
    pub rows: Vec<ScheduleRow>,
}

/// A row of «Відпустки»: a planned vacation of an employee.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct ScheduleRow {
    #[field(
        label = "Працівник",
        party(role = EMPLOYEE),
        choice(crate::hr::model::choice::worked_in_month())
    )]
    pub employee: Ref<Employee>,
    #[field(
        label = "Вид відпустки",
        default_value(json!(PlannedKind::Annual.code()))
    )]
    pub vacation_kind: PlannedKind,
    #[field(label = "Початок")]
    pub planned_start: NaiveDate,
    /// Calendar days of the vacation (ст. 5 Закону «Про відпустки»).
    #[field(label = "Календарних днів")]
    pub days: Days,
    #[field(label = "Закінчення", read_only, skip_on_tab)]
    pub planned_end: Option<NaiveDate>,
    #[field(label = "Повідомити до", read_only, skip_on_tab)]
    pub notify_by: Option<NaiveDate>,
    #[field(label = "Повідомлено", hint = "Дата ознайомлення під підпис")]
    pub notified_on: Option<NaiveDate>,
    #[field(label = "Примітка")]
    pub note: Option<String>,
}

/// The schedule total: the planned days (not a column of the form).
#[derive(DocTotals, Debug, Clone, PartialEq)]
pub struct VacationScheduleTotals {
    #[field(no_meta)]
    pub total: Option<Days>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::typed::FieldSet;

    #[test]
    fn the_fields_keep_their_names() {
        assert_eq!(VacationScheduleHeader::key_list(), ["year", "division"]);
        assert_eq!(VacationScheduleTables::F.rows.name(), super::super::T_ROWS);
        assert_eq!(
            ScheduleRow::key_list(),
            [
                "employee",
                "vacationKind",
                "plannedStart",
                "days",
                "plannedEnd",
                "notifyBy",
                "notifiedOn",
                "note"
            ]
        );
    }
}
