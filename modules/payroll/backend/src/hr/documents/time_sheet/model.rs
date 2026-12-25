//! «Табель обліку використання робочого часу» as types: the header [`TimesheetHeader`] (the month,
//! the recording mode, the norm of the five-day week), the v2 cells [`TimesheetCell`] (an employee,
//! a day, a П-5 code as the [`Code`] of «Вид робочого часу», and the [`Hours`]) and the rows by
//! employee [`TimesheetRow`] (the worked days as [`WorkingDays`] and the hours by kind). These
//! types are the only source of the fields of the form (the matrix of employees × days included),
//! their typed reading and their identifiers.

use chrono::NaiveDate;
use engine::kinds::{Division, Employee};
use engine::links::Source;
use engine::meta::{MatrixShape, ValueTone};
use engine::prelude::*;
use engine::typed::{
    AnyDoc, Code, DocFields, DocTables, DocTotals, FieldEnum, FieldSet, Link, Ref,
};
use kernel::{Hours, WorkingDays};

use super::TimeSheet;
use crate::hr::model::catalogs::time_code::{self, TimeCode};

engine::typed_document!(
    TimeSheet => header = TimesheetHeader,
    tables = TimesheetTables,
    totals = TimesheetTotals
);

/// «Спосіб обліку»: the values of [`super::cells::MODES`], in its order.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TimesheetMode {
    #[value(code = "FULL", label = "Суцільний облік")]
    Full,
    /// Only the deviations are entered, the other days come from the schedule in memory.
    #[value(code = "DEVIATIONS", label = "Облік лише відхилень")]
    Deviations,
}

/// The header of «Табель обліку використання робочого часу».
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct TimesheetHeader {
    #[field(key, label = "Місяць")]
    pub period: Period,
    #[field(key, label = "Підрозділ")]
    pub division: Option<Ref<Division>>,
    #[field(
        label = "Спосіб обліку",
        default_value(json!(TimesheetMode::Full.code())),
        hint = "Лише відхилення: решту днів програма бере з графіка роботи"
    )]
    pub mode: Option<TimesheetMode>,
    #[field(
        label = "Норма робочих днів",
        read_only,
        computed,
        hint = "Рахується за виробничим календарем на місяць табеля"
    )]
    pub norm_days: Option<WorkingDays>,
    #[field(
        label = "Норма годин (п'ятиденка)",
        read_only,
        hint = "Рахується за виробничим календарем на місяць табеля для п'ятиденки 40 годин"
    )]
    pub norm_hours: Option<Hours>,
}

/// The cell matrix: employees × days of the month, where a cell holds the П-5 codes with their
/// hours (one row per code). Next to an employee's name is their «Таб. №», and after the days come
/// their totals, the fields of «Працівники» ([`TimesheetRow`]). A day carries its norm and whether
/// it is a working day or a holiday ([`TimesheetDayInfo`]). A mark changed by hand is bold, and an
/// absence (a П-5 code that is no presence at work) has the tone `INFO`. The matrix rows are those
/// of «Працівники» (`rowsTable`: Del on an employee's row deletes their days and their row there).
/// The values are the document's `matrixInfo.cells` ([`super::cells::matrix_info`]), the numbers of
/// `hr.timeSheetGrid.get`.
fn cells_matrix() -> MatrixShape {
    let c = TimesheetCell::F;
    let r = TimesheetRow::F;
    let totals = [
        r.worked_days.name(),
        r.worked_hours.name(),
        r.evening_hours.name(),
        r.night_hours.name(),
        r.overtime_hours.name(),
        r.weekend_hours.name(),
        r.absence_days.name(),
    ];
    let row_totals = TimesheetRow::field_metas()
        .into_iter()
        .filter(|f| totals.contains(&f.name.as_str()))
        .collect();
    let day = TimesheetDayInfo::F.date.name();
    MatrixShape::new(c.employee.name(), c.date.name(), c.code.name())
        .details(&[c.hours.name()])
        .cols_from(TimesheetHeader::F.period.name())
        .multiple()
        .emphasis(c.manual.name())
        .row_columns(TimesheetEmployeeInfo::field_metas())
        .row_totals(row_totals)
        .col_attributes(
            TimesheetDayInfo::field_metas()
                .into_iter()
                .filter(|f| f.name != day)
                .collect(),
        )
        .value_tones(
            time_code::CODES
                .iter()
                .filter(|c| !c.presence)
                .map(|c| (c.letter, ValueTone::Info)),
        )
        .rows_table(TimesheetTables::F.rows.name())
}

/// The fixed column of a row in the cell matrix: the employee's personnel number (the code of their
/// card), next to their name.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct TimesheetEmployeeInfo {
    #[field(label = "Таб. №", read_only)]
    pub tab_number: Option<String>,
}

/// A column of the cell matrix: a day of the month according to the production calendar and the
/// default schedule (a five-day, 40-hour week), as `hr.timeSheetGrid.get` returns it.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct TimesheetDayInfo {
    #[field(label = "Дата", read_only)]
    pub date: NaiveDate,
    #[field(label = "Норма годин", read_only)]
    pub norm_hours: Option<Hours>,
    #[field(label = "Робочий день", read_only)]
    pub working: Option<bool>,
    #[field(label = "Святковий день", read_only)]
    pub holiday: Option<bool>,
}

/// The table parts of the timesheet: the cells of v2 and the rows by employee.
#[derive(DocTables, Debug, Clone, PartialEq)]
pub struct TimesheetTables {
    #[table(label = "Відмітки за днями", matrix(cells_matrix()))]
    pub cells: Vec<TimesheetCell>,
    #[table(label = "Працівники")]
    pub rows: Vec<TimesheetRow>,
}

/// A v2 cell: one П-5 code of an employee on a day.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct TimesheetCell {
    #[field(
        label = "Працівник",
        party(role = EMPLOYEE),
        choice(crate::hr::model::choice::worked_in_month())
    )]
    pub employee: Ref<Employee>,
    #[field(label = "Дата")]
    pub date: NaiveDate,
    #[field(
        label = "Код",
        hint = "Буквений код за типовою формою П-5: Р, РС, ВЧ, РН, НУ, РВ, ВД, В, ТН …"
    )]
    pub code: Code<TimeCode>,
    /// The hours of the code: 0–24, the check of the timesheet (its texts), so a stored value
    /// out of the range still reads.
    #[field(label = "Годин")]
    pub hours: Option<Hours>,
    #[field(label = "Змінено вручну", default_value(json!(false)))]
    pub manual: bool,
    /// The posted document the cell came from: «дані з» it (the timesheet is in the
    /// related documents of the order, the sick leave, the business trip).
    #[field(
        label = "Документ-джерело",
        read_only,
        hint = "Проведений документ, з якого взято відмітку"
    )]
    pub source: Option<Link<Source, AnyDoc>>,
}

/// A row of «Працівники»: entered (v1) or derived from the cells (v2).
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct TimesheetRow {
    #[field(
        label = "Працівник",
        party(role = EMPLOYEE),
        choice(crate::hr::model::choice::worked_in_month())
    )]
    pub employee: Ref<Employee>,
    #[field(
        label = "Відпрацьовано днів",
        hint = "Дні, фактично відпрацьовані в місяці; оклад нараховується за ними. Якщо заповнено відмітки за днями — рахується з них"
    )]
    pub worked_days: WorkingDays,
    #[field(label = "Відпрацьовано годин", read_only)]
    pub worked_hours: Option<Hours>,
    #[field(label = "Вечірніх (ВЧ)", read_only)]
    pub evening_hours: Option<Hours>,
    #[field(label = "Нічних (РН)", read_only)]
    pub night_hours: Option<Hours>,
    #[field(label = "Надурочних (НУ)", read_only)]
    pub overtime_hours: Option<Hours>,
    #[field(label = "У вихідні (РВ)", read_only)]
    pub weekend_hours: Option<Hours>,
    /// «В 5, Т 2»: absence days by code, as text.
    #[field(label = "Неявки, днів", read_only)]
    pub absence_days: Option<String>,
    #[field(label = "Норма днів", read_only)]
    pub norm_days: Option<WorkingDays>,
    #[field(label = "Норма годин", read_only)]
    pub norm_hours: Option<Hours>,
    #[field(
        label = "Робочих днів за графіком",
        read_only,
        hint = "Робочі дні трудових відносин без відпусток і лікарняних"
    )]
    pub available_days: Option<WorkingDays>,
    #[field(label = "Причина неявок", ctor = text)]
    pub note: Option<String>,
    /// The decision about the salary paid for idle days the timesheet brought after the payroll of
    /// its month (the salary paid is not withheld without the consent of the
    /// employee — ст. 127 КЗпП); while it is blank the payroll only shows the calculation.
    #[field(
        label = "Переплата за дні простою",
        hint = "Заповнюється, коли табель з простоєм проведено після розрахунку зарплати місяця: оклад за ці дні вже нараховано, а належить оплата простою (ст. 113 КЗпП). «Утримується за згодою працівника» — наступна зарплата сторнує оклад і нараховує простій; «Залишено працівникові» — сума лишається. Порожньо — зарплата лише показує розрахунок"
    )]
    pub idle_overpayment: Option<crate::hr::documents::average_check::OverpaymentDecision>,
    /// The employee was added to the timesheet by hand (Ins, «Підбір», F9 in the timesheet). The
    /// row stays through the recalculation even without cells, and «Заповнити» keeps it even
    /// outside the division of the header (with a warning), like the cells «Змінено вручну».
    #[field(label = "Додано вручну", default_value(json!(false)), read_only)]
    pub manual: bool,
}

/// The timesheet total: the worked days of all employees (not a column of the form).
#[derive(DocTotals, Debug, Clone, PartialEq)]
pub struct TimesheetTotals {
    #[field(no_meta)]
    pub total: Option<WorkingDays>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::typed::FieldSet;

    #[test]
    fn the_fields_keep_their_names() {
        assert_eq!(
            TimesheetHeader::key_list(),
            ["period", "division", "mode", "normDays", "normHours"]
        );
        assert_eq!(
            TimesheetTables::F.cells.name(),
            super::super::cells::T_CELLS
        );
        assert_eq!(TimesheetTables::F.rows.name(), super::super::T_ROWS);
        assert_eq!(
            TimesheetCell::key_list(),
            ["employee", "date", "code", "hours", "manual", "source"]
        );
        assert_eq!(
            TimesheetRow::key_list(),
            [
                "employee",
                "workedDays",
                "workedHours",
                "eveningHours",
                "nightHours",
                "overtimeHours",
                "weekendHours",
                "absenceDays",
                "normDays",
                "normHours",
                "availableDays",
                "note",
                "idleOverpayment",
                "manual"
            ]
        );
    }
}
