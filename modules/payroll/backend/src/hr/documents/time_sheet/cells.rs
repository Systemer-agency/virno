//! Timesheet v2: the table `cells` of the document `hr.time_sheet` has one row per employee, day
//! and П-5 code, with the hours. The table `rows` becomes read-only and is recalculated from the
//! cells (worked days and hours, ВЧ / РН / НУ / РВ, absences, the norm of the schedule). A posted
//! v2 timesheet writes the turnover register `hr.worked_time` (one movement per cell, on its day);
//! the salary still takes the days of Р / РС / РВ.
//!
//! A v1 timesheet (`rows.workedDays` without cells) is read and recalculated the v1 way, and its
//! rows are never rewritten.
//!
//! In `deviations` mode only the deviations are entered. The other days are taken from the schedule
//! in memory (recalc, posting, print, matrix) and never written into the document.

use crate::hr::model::work_rate::WorkRate;
use std::collections::{BTreeMap, BTreeSet, HashMap};

use chrono::NaiveDate;
use engine::document::fill::{self, FilledTable, Generated, RowKey};
use engine::prelude::*;

use crate::hr::rules::notices::HrDocNotice as N;
use engine::notice::Notice;
use engine::typed::{Code, Link, Ref, RegisterRecord, TypedRow};
use kernel::OnDate;
use kernel::{Hours, WorkingDays};
use rust_decimal_macros::dec;

use crate::domain::count::Tally;
use crate::domain::text::fmt_date;
use crate::hr::documents::average_check::OverpaymentDecision;
use crate::hr::documents::time_sheet::{
    T_ROWS, TimesheetCell, TimesheetHeader, TimesheetMode, TimesheetRow, TimesheetTables,
    TimesheetTotals,
};
use crate::hr::model::calendar::{Calendar, days};
use crate::hr::model::catalogs::employee::Employee;
use crate::hr::model::catalogs::time_code::{self, ExtraHours, TIME_CODE, TimeBucket};
use crate::hr::model::catalogs::work_schedule::{DayPlan, Norm, Schedules};
use crate::hr::queries::employment::{Absences, Timeline};
use crate::hr::registers::hr_worked_time::WorkedTimeMove;
use crate::payroll::{ExtraKind, ExtraRow, posted_extra_rows};

/// The table part of the cells ([`TimesheetTables::F`]`.cells`).
pub const T_CELLS: &str = TimesheetTables::F.cells.name();
pub const FILL: &str = "hr.timeSheet.fill";
pub const MATRIX: &str = "hr.timeSheetGrid.get";

pub const MODES: &[(&str, &str)] = TimesheetMode::OPTIONS;

/// One cell of the timesheet.
#[derive(Debug, Clone, PartialEq)]
pub struct Cell {
    pub employee: Id,
    pub date: NaiveDate,
    /// Letter code of П-5.
    pub code: String,
    pub hours: Option<Hours>,
    pub manual: bool,
    /// The posted document the cell came from (vacation, sick leave, «Робота понад норму»).
    pub source: Option<Id>,
}

impl Cell {
    fn new(employee: Id, date: NaiveDate, code: &str, hours: Option<Decimal>) -> Self {
        Cell {
            employee,
            date,
            code: code.to_string(),
            hours: hours.map(Hours::new),
            manual: false,
            source: None,
        }
    }

    fn row(&self) -> Row {
        let f = TimesheetCell::F;
        let mut r = Row::new();
        r.write(f.employee, Ref::new(self.employee));
        r.write(f.date, self.date);
        r.write(f.code, Code::new(self.code.clone()));
        if let Some(h) = self.hours {
            r.write(f.hours, Hours::new(h.value().normalize()));
        }
        if self.manual {
            r.write(f.manual, true);
        }
        if let Some(s) = self.source {
            r.write(f.source, Link::new(s));
        }
        r
    }

    /// The generated row of the cell (by the schedule or from its document).
    fn generated(&self) -> Generated {
        let rule = if self.source.is_some() {
            DOCUMENT_RULE
        } else {
            SCHEDULE_RULE
        };
        Generated::new(
            self.row(),
            RowKey::of([self.employee.to_string(), self.date.to_string()]),
            rule,
        )
    }

    fn add_on(&self) -> bool {
        time_code::by_letter(&self.code).is_some_and(|c| c.add_on)
    }
}

/// The employee `id` of a timesheet: `None` if there is no such card (a row of the document names a
/// deleted or unknown employee; the fill and its summary report it). A malformed card or a database
/// failure is an error, never a silent skip.
pub(crate) fn employee_opt(ctx: &dyn engine::BoundedReads, id: &Id) -> Result<Option<Employee>> {
    match Employee::load(ctx, id) {
        Ok(e) => Ok(Some(e)),
        Err(Error::NotFound { .. }) => Ok(None),
        Err(e) => Err(e),
    }
}

/// Whether the document is a v2 timesheet (has cells).
pub fn is_v2(doc: &Document) -> bool {
    !doc.rows(T_CELLS).is_empty()
}

/// Cells of the document as entered (rows without employee, date or code are skipped; a damaged
/// value is the error of its field).
pub fn read_cells(doc: &Document) -> Result<Vec<Cell>> {
    let f = TimesheetCell::F;
    let mut out = Vec::new();
    for r in doc.rows(T_CELLS) {
        let (Some(employee), Some(date)) = (r.read(f.employee)?, r.read(f.date)?) else {
            continue;
        };
        let code = code_of(r)?;
        if code.is_empty() {
            continue;
        }
        out.push(Cell {
            employee: employee.id(),
            date,
            code,
            hours: r.read(f.hours)?.map(Hours::value).map(Hours::new),
            manual: r.read_or_default(f.manual)?,
            source: source_of(r)?,
        });
    }
    Ok(out)
}

/// A cell's code, trimmed (empty if there is none).
fn code_of(r: &Row) -> Result<String> {
    Ok(r.read(TimesheetCell::F.code)?
        .map(|c| c.code().trim().to_string())
        // saturate: a blank code is none (empty), as the form shows it
        .unwrap_or_default())
}

/// A cell's source document (the field «Документ-джерело»); a malformed id is an error on the
/// field.
fn source_of(r: &Row) -> Result<Option<Id>> {
    Ok(r.read(TimesheetCell::F.source)?.map(|l| l.id()))
}

/// Whether the timesheet records only the deviations. A blank mode means the full record; a damaged
/// value is an error on the field.
fn deviations_only(doc: &Document) -> Result<bool> {
    Ok(doc.header.read(TimesheetHeader::F.mode)? == Some(TimesheetMode::Deviations))
}

/// The organization's employees employed for at least one day of month `p`, including civil-law
/// contractors: their absences produce no cells, but a timesheet may name them. Reads the cards by
/// a bounded page and the terms by the key of the register.
fn staff_of_month(ctx: &dyn engine::BoundedReads, org: &Id, p: Period) -> Result<Vec<Id>> {
    let mut out = Vec::new();
    for emp in Employee::list(ctx, org)? {
        let tl = Timeline::load(ctx, org, &emp)?;
        if !tl.clip(p.first_day(), p.last_day()).is_empty() {
            out.push(emp.id);
        }
    }
    Ok(out)
}

/// A scheduled day of an employee at their rate: the work code for the rate (Р, or РС for a
/// part-time rate; наказ № 489, П-5: код 02 — неповний робочий час) and the scheduled hours × rate.
/// The fill ([`Planner::day`]) and short-typed cells ([`complete_typed_cells`]) use the same rule.
struct RatedDay {
    code: &'static str,
    /// The scheduled hours of the day × the rate, to 0,01 hour; `None` for a day with no scheduled
    /// hours (a day off, a holiday), at any rate.
    hours: Option<Hours>,
    /// The day's night and evening hours, computed the same way.
    night: Option<Hours>,
    evening: Option<Hours>,
}

impl RatedDay {
    fn of(plan: DayPlan, rate: WorkRate) -> Self {
        // The schedule says whether the day has such hours; the rate only scales them.
        let at_rate = |x: Hours| {
            x.is_positive().then(|| {
                Hours::new((x.value() * rate.value()).round_dp_with_strategy(2, kernel::ROUNDING))
            })
        };
        RatedDay {
            code: if rate < WorkRate::new(Decimal::ONE) {
                "РС"
            } else {
                "Р"
            },
            hours: at_rate(plan.hours),
            night: at_rate(plan.night),
            evening: at_rate(plan.evening),
        }
    }
}

/// Plans the P-5 cells of a month from the schedules and posted documents (`hr.timeSheet.fill`).
/// Vacations, sick leaves, maternity leaves, business trips, payments at average earnings and
/// suspensions put their codes on every calendar day. Otherwise the day comes from the schedule: Р
/// (РС for a part-time rate) with hours × rate, plus РН / ВЧ of a shift. Hours from posted «Робота
/// понад норму» documents become НУ / РН / РВ with that document as the source.
pub struct Planner<'a> {
    ctx: &'a dyn engine::BoundedReads,
    org: Id,
    cal: Calendar,
    schedules: Schedules,
    absences: Absences,
    absence_codes: HashMap<Id, &'static str>,
    extra: Vec<ExtraRow>,
}

impl<'a> Planner<'a> {
    /// Loads the plan for month `p`: the documents of the employees employed in it, found through
    /// the index of parties, so the read is bounded by the staff of the month.
    pub fn load(ctx: &'a dyn engine::BoundedReads, org: &Id, p: Period) -> Result<Self> {
        let staff = staff_of_month(ctx, org, p)?;
        let absences = Absences::load_of(ctx, org, &staff, None)?;
        let mut absence_codes = HashMap::new();
        for a in &absences.list {
            if a.to >= p.first_day() && a.from <= p.last_day() {
                absence_codes.insert(a.doc, time_code::code_of_absence_doc(ctx, a)?);
            }
        }
        Ok(Planner {
            ctx,
            org: *org,
            cal: Calendar::load(ctx)?,
            schedules: Schedules::load_of(ctx, org, &staff)?,
            absences,
            absence_codes,
            extra: posted_extra_rows(ctx, org, &staff, p.first_day(), p.last_day(), None)?,
        })
    }

    pub fn cal(&self) -> &Calendar {
        &self.cal
    }

    pub fn schedules(&self) -> &Schedules {
        &self.schedules
    }

    /// The employees on the timesheet: employed for at least one day of the month and, if a
    /// division is given, in it on any day of the month. Civil-law contractors are not on the
    /// timesheet.
    pub fn employees(&self, p: Period, division: Option<Id>) -> Result<Vec<(Employee, Timeline)>> {
        let mut out = Vec::new();
        for emp in Employee::list(self.ctx, &self.org)? {
            if emp.employment.is_contractor() {
                continue;
            }
            let tl = Timeline::load(self.ctx, &self.org, &emp)?;
            let parts = tl.clip(p.first_day(), p.last_day());
            if parts.is_empty() {
                continue;
            }
            // Uses the division of the employment terms on the days of the month.
            if division.is_some()
                && !parts
                    .iter()
                    .any(|(from, _, _)| tl.dims_on(&emp, *from).into_value().division == division)
            {
                continue;
            }
            out.push((emp, tl));
        }
        Ok(out)
    }

    /// Planned cells of one employee and day.
    pub fn day(&self, emp: &Employee, tl: &Timeline, d: NaiveDate) -> Vec<Cell> {
        let Some(terms) = tl.terms_on(d).map(OnDate::into_value) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        if let Some(a) = self.absences.of(&emp.id).find(|a| a.from <= d && d <= a.to) {
            // saturate: text for the user: a missing value shows as empty text
            let code = self.absence_codes.get(&a.doc).copied().unwrap_or("І");
            let mut c = Cell::new(emp.id, d, code, None);
            c.source = Some(a.doc);
            out.push(c);
            return out;
        }
        let day = RatedDay::of(self.schedules.day(&self.cal, emp, tl, d), terms.rate);
        if let Some(hours) = day.hours {
            out.push(Cell::new(emp.id, d, day.code, Some(hours.value())));
            if let Some(night) = day.night {
                out.push(Cell::new(emp.id, d, "РН", Some(night.value())));
            }
            if let Some(evening) = day.evening {
                out.push(Cell::new(emp.id, d, "ВЧ", Some(evening.value())));
            }
        }
        for x in self
            .extra
            .iter()
            .filter(|x| x.employee == emp.id && x.date == d)
        {
            let code = match x.kind {
                Some(ExtraKind::Night) => "РН",
                Some(ExtraKind::Weekend) => "РВ",
                Some(ExtraKind::Overtime) | None => "НУ",
            };
            // The scheduled night hours of a shift stay as they are; the document pays its own
            // hours.
            if out.iter().any(|c| c.code == code) {
                continue;
            }
            let mut c = Cell::new(emp.id, d, code, Some(x.hours.value()));
            c.source = Some(x.doc);
            out.push(c);
        }
        out
    }

    /// Planned cells of a month.
    pub fn month(&self, p: Period, emps: &[(Employee, Timeline)]) -> Vec<Cell> {
        let mut out = Vec::new();
        for (emp, tl) in emps {
            for d in days(p.first_day(), p.last_day()) {
                out.extend(self.day(emp, tl, d));
            }
        }
        out
    }

    /// An employee's monthly norm from the schedule and the rate.
    pub fn norm(&self, emp: &Employee, tl: &Timeline, p: Period) -> Norm {
        self.schedules
            .norm(&self.cal, emp, tl, p.first_day(), p.last_day())
    }

    /// Posted «Робота понад норму» rows of the month.
    pub fn extra_rows(&self) -> &[ExtraRow] {
        &self.extra
    }
}

/// The cells the timesheet stands for: the entered cells, plus, in `deviations` mode, the planned
/// cells for the other (employee, day) pairs of the document's employees.
pub fn effective_cells(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<Vec<Cell>> {
    let cells = read_cells(doc)?;
    if !deviations_only(doc)? {
        return Ok(cells);
    }
    let Some(p) = doc.header.read(TimesheetHeader::F.period)? else {
        return Ok(cells);
    };
    let planner = Planner::load(ctx, &doc.org, p)?;
    let entered: BTreeSet<(Id, NaiveDate)> = cells.iter().map(|c| (c.employee, c.date)).collect();
    let mut emps: Vec<Id> = cells.iter().map(|c| c.employee).collect();
    for r in doc.rows(T_ROWS) {
        if let Some(e) = r.read(TimesheetRow::F.employee)? {
            emps.push(e.id());
        }
    }
    emps.sort();
    emps.dedup();
    let mut out = cells;
    for id in emps {
        // No such card, so no cells (the document check names the row). Any other read failure is
        // an error of the recalculation, not a silent skip.
        let Some(emp) = employee_opt(ctx, &id)? else {
            continue;
        };
        let tl = Timeline::load(ctx, &doc.org, &emp)?;
        for d in days(p.first_day(), p.last_day()) {
            if !entered.contains(&(id, d)) {
                out.extend(planner.day(&emp, &tl, d));
            }
        }
    }
    Ok(out)
}

/// Totals of one employee (table `rows`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Totals {
    pub worked_days: u32,
    pub worked_hours: Hours,
    pub evening: Hours,
    pub night: Hours,
    pub overtime: Hours,
    pub weekend: Hours,
    /// Days by absence code (vacations and other absences), in the order of П-5.
    pub absences: BTreeMap<String, u32>,
    /// Hours of absence codes (ІН with hours).
    pub absence_hours: Hours,
}

impl Totals {
    pub fn absence_text(&self) -> String {
        let mut v: Vec<(&String, &u32)> = self.absences.iter().collect();
        v.sort_by_key(|(c, _)| {
            time_code::by_letter(c)
                .map(|d| d.digit.to_string())
                // saturate: an optional value that was not entered means none (0 / empty), as the
                // form shows it
                .unwrap_or_else(|| "99".into())
        });
        v.into_iter()
            .map(|(c, n)| format!("{c} {n}"))
            .collect::<Vec<_>>()
            .join(", ")
    }

    pub fn absence_days(&self) -> u32 {
        self.absences.values().sum()
    }
}

/// Totals of one employee's cells (worked days are the dates with Р / РС / РВ).
pub fn totals(cells: &[&Cell]) -> Totals {
    let mut t = Totals::default();
    let mut worked: BTreeSet<NaiveDate> = BTreeSet::new();
    let mut absent: BTreeMap<String, BTreeSet<NaiveDate>> = BTreeMap::new();
    // The bucket of the code decides: ВД counts as a day of «Неявки».
    for c in cells {
        // saturate: an optional value that was not entered means none (0 / empty), as the
        // form shows it
        let h = c.hours.unwrap_or_default();
        match time_code::bucket_of(&c.code) {
            Some(TimeBucket::Worked) => {
                worked.insert(c.date);
                t.worked_hours += h;
            }
            Some(TimeBucket::Weekend) => {
                worked.insert(c.date);
                t.worked_hours += h;
                t.weekend += h;
            }
            Some(TimeBucket::Extra(ExtraHours::Evening)) => t.evening += h,
            Some(TimeBucket::Extra(ExtraHours::Night)) => t.night += h,
            Some(TimeBucket::Extra(ExtraHours::Overtime)) => t.overtime += h,
            // A custom code from the catalog counts with the other absences.
            Some(TimeBucket::Away | TimeBucket::Vacation | TimeBucket::Absence) | None => {
                absent.entry(c.code.clone()).or_default().insert(c.date);
                t.absence_hours += h;
            }
        }
    }
    t.worked_days = worked.iter().day_count();
    t.absences = absent
        .into_iter()
        .map(|(c, d)| (c, d.iter().day_count()))
        .collect();
    t
}

/// Writes an employee's totals into the «Працівники» fields ([`TimesheetRow`]). The document row
/// and the row totals of the matrix (`matrixInfo`) are both written here.
pub fn write_totals(r: &mut Row, t: &Totals) {
    let f = TimesheetRow::F;
    r.write(f.worked_days, WorkingDays::new(i64::from(t.worked_days)));
    r.write(f.worked_hours, hours_of(t.worked_hours.value()));
    r.write(f.evening_hours, hours_of(t.evening.value()));
    r.write(f.night_hours, hours_of(t.night.value()));
    r.write(f.overtime_hours, hours_of(t.overtime.value()));
    r.write(f.weekend_hours, hours_of(t.weekend.value()));
    r.write(f.absence_days, t.absence_text());
}

/// A day of the month according to the production calendar and the default schedule (a five-day,
/// 40-hour week): a column of the grid (`hr.timeSheetGrid.get`) and of the matrix (`matrixInfo`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DayInfo {
    pub working: bool,
    pub holiday: bool,
    /// The hours of the day under the default schedule.
    pub norm: Hours,
}

impl Planner<'_> {
    /// The day `d` of the grid ([`DayInfo`]).
    pub fn day_info(&self, d: NaiveDate) -> DayInfo {
        DayInfo {
            working: self.cal.is_working_day(d),
            holiday: self.cal.is_public_holiday(d),
            norm: hours_of(
                self.schedules
                    .default_schedule()
                    .day(&self.cal, d)
                    .hours
                    .value(),
            ),
        }
    }
}

/// The values of the cell matrix (`matrixInfo.cells`, [`super::model::TimesheetDayInfo`],
/// [`super::model::TimesheetEmployeeInfo`]): the timesheet's employees in its order
/// ([`super::staff::employees`]) with their personnel numbers and the totals of the effective cells
/// ([`totals`], as in the rows and `hr.timeSheetGrid.get`), and the days of the month with
/// [`Planner::day_info`]. `None` if there is no month.
pub fn matrix_info(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
) -> Result<Option<engine::meta::MatrixInfo>> {
    let Some(p) = doc.header.read(TimesheetHeader::F.period)? else {
        return Ok(None);
    };
    let planner = Planner::load(ctx, &doc.org, p)?;
    let cells = effective_cells(ctx, doc)?;
    let mut row_info = Vec::new();
    for id in super::staff::employees(doc)? {
        // No such card, so no row, as in the grid (the document check names it).
        let Some(emp) = employee_opt(ctx, &id)? else {
            continue;
        };
        let mine: Vec<&Cell> = cells.iter().filter(|c| c.employee == id).collect();
        let mut r = Row::new();
        r.write(TimesheetCell::F.employee, Ref::new(id));
        // Writes the employee's presentation, like `employee$` in the rows of the document.
        r.insert(
            format!("{}$", TimesheetCell::F.employee.name()),
            emp.name.clone().into(),
        );
        r.write(super::model::TimesheetEmployeeInfo::F.tab_number, emp.code);
        write_totals(&mut r, &totals(&mine));
        row_info.push(r);
    }
    let f = super::model::TimesheetDayInfo::F;
    let col_info = days(p.first_day(), p.last_day())
        .map(|d| {
            let day = planner.day_info(d);
            let mut r = Row::new();
            r.write(f.date, d);
            r.write(f.norm_hours, day.norm);
            r.write(f.working, day.working);
            r.write(f.holiday, day.holiday);
            r
        })
        .collect();
    Ok(Some(engine::meta::MatrixInfo { row_info, col_info }))
}

/// The hours written to a row: to 0,01 hour, without trailing zeros.
pub fn hours_of(d: Decimal) -> Hours {
    Hours::new(d.round_dp_with_strategy(2, kernel::ROUNDING).normalize())
}

/// The cells that «Заповнити» fills and the core merges. A cell is keyed by employee and day, so a
/// mark the accountant typed for a day replaces every mark the fill gives that day. The field
/// «Змінено вручну» is the origin of a cell (`FilledTable::flagged`): the core sets it on a
/// generated cell the accountant changed (a mark typed in the form or the grid), and the next fill
/// replaces any cell without it.
pub const CELLS_FILLED: FilledTable = FilledTable::new(T_CELLS, cell_key)
    .grouped(cell_employee)
    .flagged(TimesheetCell::F.manual.name());

/// The rows of «Працівники», derived from the cells by the recalculation. A row the recalculation
/// did not make (the accountant chose its employee with Ins, «Підбір», F9 in the grid, or by
/// putting another employee in a row) is «Додано вручну».
pub const ROWS_FILLED: FilledTable = FilledTable::new(T_ROWS, row_key);

fn cell_key(_doc: &Document, r: &Row) -> Result<Option<RowKey>> {
    let f = TimesheetCell::F;
    Ok(match (r.read(f.employee)?, r.read(f.date)?) {
        (Some(e), Some(d)) => Some(RowKey::of([e.id().to_string(), d.to_string()])),
        _ => None,
    })
}

fn cell_employee(r: &Row) -> Result<Option<String>> {
    Ok(r.read(TimesheetCell::F.employee)?
        .map(|e| e.id().to_string()))
}

fn row_key(_doc: &Document, r: &Row) -> Result<Option<RowKey>> {
    Ok(r.read(TimesheetRow::F.employee)?
        .map(|e| RowKey::of([e.id().to_string()])))
}

/// The rules for cells from the schedule, cells from a document and derived rows.
const SCHEDULE_RULE: &str = "hr.timesheet.schedule";
const DOCUMENT_RULE: &str = "hr.timesheet.document";
const ROW_RULE: &str = "hr.timesheet.row";

/// A derived row of «Працівники» of the employee `id` (not «Додано вручну»).
fn derived_row(r: Row, id: Id) -> Row {
    fill::derived(r, RowKey::of([id]), ROW_RULE)
}

/// What the accountant entered in a row of «Працівники»: the recalculation and «Заповнити» keep
/// it.
#[derive(Debug, Clone)]
struct EnteredRow {
    employee: Id,
    /// The flag «Додано вручну» is set, or the row has no origin — the accountant chose its
    /// employee.
    manual: bool,
    /// The reason of absences.
    note: Option<String>,
    /// The decision about the salary paid for idle days.
    idle_overpayment: Option<OverpaymentDecision>,
}

impl EnteredRow {
    /// The row of an employee the accountant entered nothing in.
    fn of(employee: Id) -> Self {
        EnteredRow {
            employee,
            manual: false,
            note: None,
            idle_overpayment: None,
        }
    }

    /// A fresh row of the employee with what the accountant entered.
    fn to_row(&self) -> Row {
        let f = TimesheetRow::F;
        let mut r = Row::new();
        r.write(f.employee, Ref::new(self.employee));
        if self.manual {
            r.write(f.manual, true);
        }
        r.write_opt(f.note, self.note.clone().filter(|n| !n.is_empty()));
        r.write_opt(f.idle_overpayment, self.idle_overpayment);
        r
    }
}

/// The rows of «Працівники» of the document ([`EnteredRow`]); a row without an employee is none (a
/// malformed value is the error of its field).
fn read_rows(doc: &Document) -> Result<Vec<EnteredRow>> {
    let f = TimesheetRow::F;
    let mut out = Vec::new();
    for r in doc.rows(T_ROWS) {
        let Some(employee) = r.read(f.employee)? else {
            continue;
        };
        out.push(EnteredRow {
            employee: employee.id(),
            manual: r.read(f.manual)? == Some(true) || ROWS_FILLED.is_entered(r)?,
            note: r.read(f.note)?,
            idle_overpayment: r.read(f.idle_overpayment)?,
        });
    }
    Ok(out)
}

/// The codes in the catalog «Види робочого часу»: the organization's own codes besides П-5.
fn custom_codes(ctx: &dyn engine::PostingReads) -> Result<BTreeSet<String>> {
    if ctx.app().catalog_meta(TIME_CODE).is_none() {
        return Ok(BTreeSet::new());
    }
    Ok(ctx
        .catalog_items(TIME_CODE, None)?
        .into_iter()
        .map(|i| i.code)
        .collect())
}

/// How messages name a cell, the same as in every timesheet check: «"Лисенко Андрій Петрович"
/// 02.03.2022», or just the day if the employee has no card.
fn cell_label(employee: Option<&str>, date: NaiveDate) -> String {
    match employee {
        Some(name) => format!("«{name}» {}", fmt_date(date)),
        None => fmt_date(date),
    }
}

/// Returns a cell's code as the form or the catalog «Види робочого часу» spells it: `code` itself
/// or in capitals («тн» → «ТН», «др» → «ДР»). `None` if neither has it. Looks the code up instead
/// of listing the catalog, because the recalculation gets only bounded reads.
fn known_code(ctx: &dyn engine::BoundedReads, code: &str) -> Result<Option<String>> {
    let catalog = ctx.app().catalog_meta(TIME_CODE).is_some();
    for c in [code.to_string(), code.to_uppercase()] {
        if time_code::by_letter(&c).is_some()
            || (catalog && ctx.catalog_by_code(TIME_CODE, &c)?.is_some())
        {
            return Ok(Some(c));
        }
    }
    Ok(None)
}

/// The error for a code that is in neither П-5 nor the catalog.
fn unknown_code(label: &str, code: &str) -> String {
    format!("{label}: невідомий код «{code}» — оберіть вид часу з довідника «Види робочого часу»")
}

/// Completes cells typed in short form in the timesheet grid (the grid sends what was typed; the
/// rules are the server's):
/// - hours without a code get the work code of the rate on that day ([`RatedDay`]): «8» becomes «Р
///   8», or «РС 8» for a part-time rate;
/// - a work code for a day (Р, РС, РВ) without hours gets the hours of that day in the employee's
///   schedule × their rate («Р» on an 8-hour day at 0,5 rate is «Р 4»); on a day with no scheduled
///   hours (a day off, a holiday, the employee not employed) the code stays without hours, and the
///   timesheet check asks for them;
/// - a code typed in lower case («тн», «др») becomes the code of the form or of the catalog «Види
///   робочого часу» («ТН», «ДР»);
/// - a code found in neither is an error on the cell as it is typed, not at posting;
/// - a cell for an employee and a day with neither a code nor hours is an error on the cell, unless
///   it is «Змінено вручну»: a day the accountant cleared (Delete in the grid), which «Заповнити»
///   leaves empty.
fn complete_typed_cells(
    ctx: &dyn engine::BoundedReads,
    doc: &mut Document,
    planner: &Planner<'_>,
) -> Result<()> {
    let f = TimesheetCell::F;
    let org = doc.org;
    let Some(rows) = doc.tables.get_mut(T_CELLS) else {
        return Ok(());
    };
    let mut emps: HashMap<Id, Option<(Employee, Timeline)>> = HashMap::new();
    let mut errors = Vec::new();
    for (i, r) in rows.iter_mut().enumerate() {
        let (Some(employee), Some(date)) = (r.read(f.employee)?, r.read(f.date)?) else {
            continue;
        };
        let employee = employee.id();
        let entry = match emps.entry(employee) {
            std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
            std::collections::hash_map::Entry::Vacant(v) => {
                let found = match employee_opt(ctx, &employee)? {
                    Some(emp) => {
                        let tl = Timeline::load(ctx, &org, &emp)?;
                        Some((emp, tl))
                    }
                    None => None,
                };
                v.insert(found)
            }
        };
        let rated = entry.as_ref().and_then(|(emp, tl)| {
            let rate = tl.terms_on(date).map(OnDate::into_value)?.rate;
            Some(RatedDay::of(
                planner.schedules().day(planner.cal(), emp, tl, date),
                rate,
            ))
        });
        // The document check names an unknown employee; the message about the cell gives the day.
        let label = cell_label(entry.as_ref().map(|(e, _)| e.name.as_str()), date);
        let mut code = code_of(r)?;
        if !code.is_empty() {
            match known_code(ctx, &code)? {
                // A code typed in small letters is the code of П-5 or of the catalog.
                Some(c) if c != code => {
                    code = c;
                    r.write(f.code, Code::new(code.clone()));
                }
                Some(_) => {}
                // A code found in neither is rejected as it is typed, not at posting.
                None => {
                    errors.push(FieldError::new(
                        format!("{T_CELLS}[{i}].{}", f.code.name()),
                        unknown_code(&label, &code),
                    ));
                    continue;
                }
            }
        }
        let hours = r.read(f.hours)?.map(Hours::value);
        match (code.is_empty(), hours) {
            // A day cleared by hand (Delete in the grid) is «Змінено вручну» without a mark. The
            // fill leaves it empty (`CELLS_FILLED` keeps an entered cell), and nothing is counted.
            (true, None) if r.read(f.manual)? == Some(true) => {}
            (true, None) => {
                errors.push(FieldError::new(
                    format!("{T_CELLS}[{i}].{}", f.code.name()),
                    format!("{label}: вкажіть код виду часу або години"),
                ));
            }
            (true, Some(_)) => match (&rated, entry.as_ref()) {
                (Some(day), _) => r.write(f.code, Code::new(day.code.to_string())),
                // No rate on the day: the hours have no code, the cell would be lost.
                (None, Some(_)) => errors.push(FieldError::new(
                    format!("{T_CELLS}[{i}].{}", f.employee.name()),
                    format!("{label}: працівник не працює в організації в цей день"),
                )),
                (None, None) => errors.push(FieldError::new(
                    format!("{T_CELLS}[{i}].{}", f.employee.name()),
                    format!("{label}: працівника не знайдено в організації"),
                )),
            },
            (false, None) => {
                let work = matches!(
                    time_code::bucket_of(&code),
                    Some(TimeBucket::Worked | TimeBucket::Weekend)
                );
                if let Some(h) = rated.as_ref().and_then(|d| d.hours).filter(|_| work) {
                    r.write(f.hours, hours_of(h.value()));
                }
            }
            (false, Some(_)) => {}
        }
    }
    Error::check(errors)
}

/// Recalculation of a v2 timesheet: `rows` from the cells, the norm of the month.
pub fn recalc(ctx: &dyn engine::BoundedReads, doc: &mut Document) -> Result<()> {
    let h = TimesheetHeader::F;
    let Some(p) = doc.header.read(h.period)? else {
        return Ok(());
    };
    let planner = Planner::load(ctx, &doc.org, p)?;
    complete_typed_cells(ctx, doc, &planner)?;
    let five = planner.schedules().default_schedule().norm(
        planner.cal(),
        p.first_day(),
        p.last_day(),
        Decimal::ONE,
    );
    doc.header
        .write(h.norm_days, WorkingDays::new(i64::from(five.days)));
    doc.header.write(h.norm_hours, hours_of(five.hours.value()));
    let cells = effective_cells(ctx, doc)?;
    let f = TimesheetRow::F;
    // The employees of the timesheet: the rows of the document — the ones with cells and the ones
    // added by hand without cells yet — then the employees that have only cells; a row keeps what
    // the accountant entered in it ([`EnteredRow`]).
    let mut order: Vec<EnteredRow> = Vec::new();
    for row in read_rows(doc)? {
        let has_cells = cells.iter().any(|c| c.employee == row.employee);
        if (row.manual || has_cells) && !order.iter().any(|e| e.employee == row.employee) {
            order.push(row);
        }
    }
    for c in &cells {
        if !order.iter().any(|e| e.employee == c.employee) {
            order.push(EnteredRow::of(c.employee));
        }
    }
    let mut rows = Vec::new();
    let mut total_days = WorkingDays::ZERO;
    for entered in order {
        let (id, manual) = (entered.employee, entered.manual);
        let mine: Vec<&Cell> = cells.iter().filter(|c| c.employee == id).collect();
        let t = totals(&mine);
        let worked = WorkingDays::new(i64::from(t.worked_days));
        let mut r = entered.to_row();
        write_totals(&mut r, &t);
        if let Some(emp) = employee_opt(ctx, &id)? {
            let tl = Timeline::load(ctx, &doc.org, &emp)?;
            let n = planner.norm(&emp, &tl, p);
            r.write(f.norm_days, WorkingDays::new(i64::from(n.days)));
            r.write(f.norm_hours, hours_of(n.hours.value()));
        }
        total_days += worked;
        // The row of an employee added by hand has no origin; the others are derived.
        rows.push(if manual { r } else { derived_row(r, id) });
    }
    doc.tables.insert(T_ROWS.into(), rows);
    doc.totals.write(TimesheetTotals::F.total, total_days);
    Ok(())
}

/// Checks of a v2 timesheet («Перевірки»).
pub fn validate(
    ctx: &dyn engine::PostingReads,
    doc: &Document,
    errors: &mut Vec<FieldError>,
) -> Result<()> {
    let Some(p) = doc.header.read(TimesheetHeader::F.period)? else {
        return Ok(());
    };
    let f = TimesheetCell::F;
    let planner = Planner::load(ctx, &doc.org, p)?;
    let custom = custom_codes(ctx)?;
    let mut emps: HashMap<Id, Option<(Employee, Timeline)>> = HashMap::new();
    let mut seen: BTreeSet<(Id, NaiveDate, String)> = BTreeSet::new();
    let cells_raw = doc.rows(T_CELLS);
    let mut by_day: BTreeMap<(Id, NaiveDate), Vec<(usize, Cell)>> = BTreeMap::new();
    for (i, r) in cells_raw.iter().enumerate() {
        let path = |name: &str| format!("{T_CELLS}[{i}].{name}");
        let (Some(employee), Some(date)) = (r.read(f.employee)?, r.read(f.date)?) else {
            continue;
        };
        let employee = employee.id();
        let code = code_of(r)?;
        let hours = r.read(f.hours)?.map(Hours::value);
        let entry = emps.entry(employee).or_insert_with(|| {
            Employee::load(ctx, &employee)
                // saturate: filling a draft leaves out an employee whose card or timeline cannot be
                // read; the document check reports them at posting
                .ok()
                .filter(|e| e.org == Some(doc.org))
                // saturate: the fill of a draft: what cannot be read is left out; the check of the document reports the employee when it is posted
                .and_then(|e| Timeline::load(ctx, &doc.org, &e).ok().map(|tl| (e, tl)))
        });
        let label = cell_label(entry.as_ref().map(|(e, _)| e.name.as_str()), date);
        if !p.contains(date) {
            errors.push(FieldError::new(
                path(f.date.name()),
                format!("{label}: день поза місяцем табеля {}", p.label_ua()),
            ));
            continue;
        }
        let def = time_code::by_letter(&code);
        if code.is_empty() {
            continue;
        }
        if def.is_none() && !custom.contains(&code) {
            errors.push(FieldError::new(
                path(f.code.name()),
                unknown_code(&label, &code),
            ));
            continue;
        }
        let Some((_, tl)) = entry.as_ref() else {
            errors.push(FieldError::new(
                path(f.employee.name()),
                format!("{label}: працівника не знайдено в організації"),
            ));
            continue;
        };
        if !tl.is_employed_on(date) {
            errors.push(FieldError::new(
                path(f.employee.name()),
                format!("{label}: працівник не працює в організації в цей день"),
            ));
            continue;
        }
        if !seen.insert((employee, date, code.clone())) {
            errors.push(FieldError::new(
                path(f.code.name()),
                format!("{label}: код «{code}» уже є в цьому дні"),
            ));
            continue;
        }
        let bucket = def.map(|d| d.bucket);
        match (bucket, hours) {
            (Some(b), h) if b.is_presence() && h.is_none_or(|h| h <= Decimal::ZERO) => {
                errors.push(FieldError::new(
                    path(f.hours.name()),
                    format!("{label}: для коду «{code}» вкажіть години більше нуля"),
                ));
            }
            // not-a-norm: technical: a day has 24 hours (the upper bound of a day's hours)
            (_, Some(h)) if h < Decimal::ZERO || h > dec!(24) => {
                errors.push(FieldError::new(
                    path(f.hours.name()),
                    format!("{label}: години — від 0 до 24"),
                ));
            }
            (Some(TimeBucket::Vacation | TimeBucket::Absence), Some(h))
                if h > Decimal::ZERO && code != "ІН" =>
            {
                errors.push(FieldError::new(
                    path(f.hours.name()),
                    format!("{label}: для неявки «{code}» години не вказують"),
                ));
            }
            _ => {}
        }
        // РВ only on a day off of the calendar (ст. 72 КЗпП); under martial law a public
        // holiday is a working day (ст. 6 Закону № 2136-IX)
        if code == "РВ" && planner.cal().is_working_day(date) {
            errors.push(FieldError::new(
                path(f.code.name()),
                format!(
                    "{label}: робочий день за календарем{}: роботу в цей день позначають кодом «Р», а не «РВ»",
                    if planner.cal().is_martial(date) && planner.cal().is_public_holiday(date) {
                        " (святковий день під час воєнного стану робочий, ст. 6 Закону № 2136-IX)"
                    } else {
                        ""
                    }
                ),
            ));
        }
        by_day.entry((employee, date)).or_default().push((
            i,
            Cell {
                employee,
                date,
                code,
                hours: hours.map(Hours::new),
                // saturate: a blank value means it was not entered (none / 0 / empty), as the form
                // shows it
                manual: r.read(f.manual)?.unwrap_or_default(),
                source: source_of(r)?,
            },
        ));
    }
    for ((employee, date), cells) in &by_day {
        let Some(Some((emp, tl))) = emps.get(employee) else {
            continue;
        };
        let first = cells[0].0;
        let path = |i: usize, name: &str| format!("{T_CELLS}[{i}].{name}");
        // saturate: an optional value that was not entered means none (0 / empty), as the
        // form shows it
        let h = |c: &Cell| c.hours.unwrap_or_default();
        let presence: Decimal = cells
            .iter()
            .filter(|(_, c)| matches!(c.code.as_str(), "Р" | "РС" | "РВ"))
            .map(|(_, c)| h(c).value())
            .sum();
        // not-a-norm: technical: a day has 24 hours (the upper bound of a day's hours)
        if presence > dec!(24) {
            errors.push(FieldError::new(
                path(first, f.hours.name()),
                format!(
                    "«{}» {}: годин явки {} — більше 24 за добу",
                    emp.name,
                    fmt_date(*date),
                    presence.normalize()
                ),
            ));
        }
        let absences: Vec<&(usize, Cell)> = cells
            .iter()
            // A custom code from the catalog is an absence.
            .filter(|(_, c)| time_code::bucket_of(&c.code).is_none_or(TimeBucket::is_absence))
            .collect();
        if absences.len() > 1 {
            errors.push(FieldError::new(
                path(absences[1].0, f.code.name()),
                format!(
                    "«{}» {}: дві неявки в один день ({} і {}) — залиште одну",
                    emp.name,
                    fmt_date(*date),
                    absences[0].1.code,
                    absences[1].1.code
                ),
            ));
        }
        if let Some(a) = absences.first()
            && presence > Decimal::ZERO
            && !(a.1.code == "ІН" && a.1.hours.is_some())
        {
            errors.push(FieldError::new(
                path(a.0, f.code.name()),
                format!(
                    "«{}» {}: неявка «{}» разом з годинами роботи — залиште одне",
                    emp.name,
                    fmt_date(*date),
                    a.1.code
                ),
            ));
        }
        for (i, c) in cells {
            if matches!(c.code.as_str(), "РН" | "ВЧ") && h(c) > Hours::new(presence) {
                errors.push(FieldError::new(
                    path(*i, f.hours.name()),
                    format!(
                        "«{}» {}: годин «{}» ({}) більше, ніж годин роботи ({})",
                        emp.name,
                        fmt_date(*date),
                        c.code,
                        h(c).value().normalize(),
                        presence.normalize()
                    ),
                ));
            }
            if c.code == "НУ" {
                if presence.is_zero() && !planner.schedules().of(emp, tl, *date).summarized {
                    errors.push(FieldError::new(
                        path(*i, f.code.name()),
                        format!(
                            "«{}» {}: надурочні години без годин роботи в цей день допустимі лише при підсумованому обліку робочого часу (ст. 61 КЗпП)",
                            emp.name,
                            fmt_date(*date)
                        ),
                    ));
                }
                // Under ст. 106 КЗпП, overtime is paid once: either by the document or by the
                // timesheet.
                if c.source.is_none()
                    && let Some(x) = planner.extra_rows().iter().find(|x| {
                        x.employee == *employee
                            && x.date == *date
                            && x.kind == Some(ExtraKind::Overtime)
                    })
                {
                    errors.push(FieldError::new(
                        path(*i, f.code.name()),
                        format!(
                            // The kind with the number: a number alone named two kinds.
                            "Надурочні {} уже оформлено документом «Робота понад норму» {} — приберіть рядок або документ (ст. 106 КЗпП: оплата один раз)",
                            fmt_date(*date),
                            x.number
                        ),
                    ));
                }
            }
        }
    }
    Ok(())
}

/// Warnings of a v2 timesheet: an absence that the posted documents do not have (or a working
/// day during a posted absence).
pub fn warnings(ctx: &dyn PostingReads, doc: &Document) -> Result<Vec<Notice>> {
    let mut out = Vec::new();
    let Some(p) = doc.header.read(TimesheetHeader::F.period)? else {
        return Ok(out);
    };
    let f = TimesheetCell::F;
    let planner = Planner::load(ctx, &doc.org, p)?;
    let mut tls: HashMap<Id, Option<(Employee, Timeline)>> = HashMap::new();
    for (i, r) in doc.rows(T_CELLS).iter().enumerate() {
        let (Some(employee), Some(date)) = (r.read(f.employee)?, r.read(f.date)?) else {
            continue;
        };
        let employee = employee.id();
        // Takes the code as stored, not trimmed.
        let code = r
            .read(f.code)?
            .map(|c| c.code().to_string())
            // saturate: an optional value that was not entered means none (0 / empty), as the
            // form shows it
            .unwrap_or_default();
        let entry = tls.entry(employee).or_insert_with(|| {
            Employee::load(ctx, &employee)
                // saturate: filling a draft leaves out an employee whose card or timeline cannot be
                // read; the document check reports them at posting
                .ok()
                // saturate: the fill of a draft: what cannot be read is left out; the check of the document reports the employee when it is posted
                .and_then(|e| Timeline::load(ctx, &doc.org, &e).ok().map(|tl| (e, tl)))
        });
        let Some((emp, tl)) = entry.as_ref() else {
            continue;
        };
        let planned = planner.day(emp, tl, date);
        let planned_absence = planned
            .iter()
            .find(|c| c.source.is_some() && !c.add_on() && c.hours.is_none());
        let is_work = time_code::by_letter(&code).is_some_and(|d| d.bucket.is_presence());
        match planned_absence {
            Some(a) if is_work => out.push(Notice::on(
                N::TimesheetCodeDiffersDocument,
                FieldError::new(
                    format!("{T_CELLS}[{i}].{}", f.code.name()),
                    format!(
                        "«{}» {}: у табелі «{code}», а за проведеним документом — «{}»",
                        emp.name,
                        fmt_date(date),
                        a.code
                    ),
                ),
            )),
            Some(a) if !is_work && a.code != code => out.push(Notice::on(
                N::TimesheetCodeDiffersDocument,
                FieldError::new(
                    format!("{T_CELLS}[{i}].{}", f.code.name()),
                    format!(
                        "«{}» {}: у табелі «{code}», а за проведеним документом — «{}»",
                        emp.name,
                        fmt_date(date),
                        a.code
                    ),
                ),
            )),
            _ => {}
        }
    }
    Ok(out)
}

/// Movements of a posted v2 timesheet: `hr.worked_time` per cell on its day.
pub fn post(ctx: &dyn PostingReads, doc: &Document, set: &mut MovementSet) -> Result<()> {
    for c in effective_cells(ctx, doc)? {
        // saturate: an optional value that was not entered means none (0 / empty), as the
        // form shows it
        let hours = c.hours.unwrap_or_default();
        set.movement(
            WorkedTimeMove {
                employee: Ref::new(c.employee),
                code: c.code.clone(),
                days: if c.add_on() { 0 } else { 1 },
                hours: Qty::new(hours.value()),
            }
            .receipt()
            .at(Moment::new(c.date, doc.seq)),
        );
    }
    Ok(())
}

/// `hr.timeSheet.fill`: fills the cells of the month from schedules and documents. With
/// `keep_manual`, the (employee, day) pairs that have a cell marked `manual` keep their cells.
///
/// The employees are those of the schedule of the month and the division, plus those added to the
/// timesheet by hand (a «Додано вручну» row or «Змінено вручну» cells), whom the fill keeps, with
/// their cells by the schedule, even outside the division (the summary names them with the reason,
/// [`super::staff::fill_summary`]). With `only`, just the listed employees are filled (Ins,
/// «Підбір» of the grid): they get «Додано вручну» rows and the cells by the schedule, and the rest
/// of the timesheet is kept as it is.
pub fn fill(
    ctx: &ReadCtx<'_>,
    doc: &mut Document,
    keep_manual: bool,
    only: Option<&[Id]>,
) -> Result<()> {
    let h = TimesheetHeader::F;
    let p = doc.header.read(h.period)?.ok_or_else(|| {
        Error::field(
            format!("doc.header.{}", h.period.name()),
            format!("Не заповнено поле «{}»", h.period.label()),
        )
    })?;
    let division = doc.header.read(h.division)?.map(|r| r.id());
    let planner = Planner::load(ctx, &doc.org, p)?;
    // What the accountant entered in the document rows.
    let old_rows = read_rows(doc)?;
    // The fill leaves an employee unplanned only by a rule: no such card, or a civil-law contractor
    // (the summary names the reason, `staff::fill_summary`). Any other read failure is an error of
    // the fill, not a silent skip.
    let load = |id: &Id| -> Result<Option<(Employee, Timeline)>> {
        let Some(emp) = employee_opt(ctx, id)? else {
            return Ok(None);
        };
        if emp.employment.is_contractor() {
            return Ok(None);
        }
        let tl = Timeline::load(ctx, &doc.org, &emp)?;
        Ok(Some((emp, tl)))
    };
    // Picks whom the fill plans and which of them were added by hand.
    let (emps, by_hand): (Vec<(Employee, Timeline)>, BTreeSet<Id>) = match only {
        Some(ids) => {
            let mut v = Vec::new();
            for id in ids {
                if let Some(e) = load(id)? {
                    v.push(e);
                }
            }
            (v, ids.iter().copied().collect())
        }
        None => {
            let mut by_hand: BTreeSet<Id> = old_rows
                .iter()
                .filter(|row| row.manual)
                .map(|row| row.employee)
                .collect();
            if keep_manual {
                for r in doc.rows(T_CELLS) {
                    if !CELLS_FILLED.is_entered(r)? {
                        continue;
                    }
                    if let Some(e) = r.read(TimesheetCell::F.employee)? {
                        by_hand.insert(e.id());
                    }
                }
            }
            let mut v = planner.employees(p, division)?;
            for id in &by_hand {
                if !v.iter().any(|(e, _)| e.id == *id)
                    && let Some(e) = load(id)?
                {
                    v.push(e);
                }
            }
            (v, by_hand)
        }
    };
    let planned: BTreeSet<Id> = emps.iter().map(|(e, _)| e.id).collect();
    // Without «Зберегти змінені вручну» the typed cells are replaced too.
    if !keep_manual {
        for r in doc.rows_mut(T_CELLS) {
            r.unset(TimesheetCell::F.manual);
            r.remove(fill::ORIGIN);
        }
    }
    let mut generated: Vec<Cell> = planner.month(p, &emps);
    if deviations_only(doc)? {
        // Only the days that differ from the schedule (absences, documents' hours).
        generated.retain(|c| c.source.is_some());
    }
    // Filling only some employees keeps the cells of the others as they are.
    let of =
        |r: &Row| -> Result<Option<Id>> { Ok(r.read(TimesheetCell::F.employee)?.map(|e| e.id())) };
    let others: Vec<Row> = match only {
        Some(_) => {
            let (mut mine, mut others) = (Vec::new(), Vec::new());
            for r in doc.rows(T_CELLS) {
                if of(r)?.is_some_and(|e| planned.contains(&e)) {
                    mine.push(r.clone());
                } else {
                    others.push(r.clone());
                }
            }
            doc.tables.insert(T_CELLS.into(), mine);
            others
        }
        None => Vec::new(),
    };
    fill::merge_into(
        doc,
        &CELLS_FILLED,
        generated.iter().map(Cell::generated).collect(),
    )?;
    doc.rows_mut(T_CELLS).extend(others);
    let mut order: Vec<Id> = Vec::new();
    if only.is_some() {
        order.extend(old_rows.iter().map(|row| row.employee));
    }
    for (e, _) in &emps {
        if !order.contains(&e.id) {
            order.push(e.id);
        }
    }
    // An employee added by hand who works no day of the month keeps the row, with no cells.
    for id in &by_hand {
        if !order.contains(id) {
            order.push(*id);
        }
    }
    // Employees with cells the fill kept (typed by hand) keep their rows too.
    for r in doc.rows(T_CELLS) {
        if let Some(e) = of(r)?
            && !order.contains(&e)
        {
            order.push(e);
        }
    }
    let f_cell = TimesheetCell::F;
    let digit = |r: &Row| -> Result<&'static str> {
        Ok(time_code::by_letter(&code_of(r)?)
            .map(|d| d.digit)
            // saturate: a code with no digit sorts last, after the codes of П-5
            .unwrap_or("99"))
    };
    // By the employee in the order of the rows, the day, the digit of the code.
    let mut keyed = Vec::new();
    for r in doc.rows(T_CELLS) {
        let at = of(r)?
            .and_then(|e| order.iter().position(|x| *x == e))
            // saturate: an optional value that was not entered means none (0 / empty), as the
            // form shows it
            .unwrap_or(usize::MAX);
        keyed.push(((at, r.read(f_cell.date)?, digit(r)?), r.clone()));
    }
    keyed.sort_by(|a, b| a.0.cmp(&b.0));
    *doc.rows_mut(T_CELLS) = keyed.into_iter().map(|(_, r)| r).collect();
    // The rows of a v2 timesheet are derived: every employee of the timesheet gets one, and those
    // added by hand keep the flag.
    let rows = order
        .iter()
        .map(|id| {
            let mut entered = match old_rows.iter().find(|row| row.employee == *id) {
                Some(row) => row.clone(),
                None => EnteredRow::of(*id),
            };
            entered.manual |= by_hand.contains(id);
            let r = entered.to_row();
            if entered.manual {
                r
            } else {
                derived_row(r, *id)
            }
        })
        .collect();
    doc.tables.insert(T_ROWS.into(), rows);
    Ok(())
}

/// Per (employee, month) data of the posted v2 timesheets for the payroll.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SheetHours {
    /// Hours of Р / РС / РВ by date.
    pub worked_by_date: BTreeMap<NaiveDate, Decimal>,
    /// Night, overtime and day-off hours not covered by «Робота понад норму» (no source):
    /// `(date, code, hours)`.
    pub extras: Vec<(NaiveDate, String, Decimal)>,
    /// The evening hours («ВЧ»), a part of the hours worked on the day: `(date, hours)`.
    pub evening: Vec<(NaiveDate, Hours)>,
    /// Number of the timesheet.
    pub number: String,
    pub doc: Option<Id>,
}

/// Hours from the posted v2 timesheets of months `from..=to`, by (employee, month). Finds these
/// timesheets through the index of accounting months, so the read is bounded by organization ×
/// months.
pub fn posted_hours_of_months(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    from: Period,
    to: Period,
) -> Result<HashMap<(Id, Period), SheetHours>> {
    let docs = crate::queries::page::posted_of_months(
        ctx,
        org,
        &[crate::hr::documents::time_sheet::TIMESHEET_DOC],
        from,
        to,
    )?;
    sheet_hours_of(ctx, &docs)
}

/// Hours from the v2 timesheets among `docs` (in book order).
fn sheet_hours_of(
    ctx: &dyn engine::BoundedReads,
    docs: &[Document],
) -> Result<HashMap<(Id, Period), SheetHours>> {
    let mut out: HashMap<(Id, Period), SheetHours> = HashMap::new();
    for d in docs.iter().filter(|d| is_v2(d)) {
        let Some(p) = d.header.read(TimesheetHeader::F.period)? else {
            continue;
        };
        for c in effective_cells(ctx, d)? {
            let e = out.entry((c.employee, p)).or_default();
            e.number = d.number.clone();
            e.doc = Some(d.id);
            // saturate: an optional value that was not entered means none (0 / empty), as the
            // form shows it
            let h = c.hours.unwrap_or_default();
            match c.code.as_str() {
                "Р" | "РС" => *e.worked_by_date.entry(c.date).or_default() += h.value(),
                "РВ" => {
                    *e.worked_by_date.entry(c.date).or_default() += h.value();
                    if c.source.is_none() {
                        e.extras.push((c.date, c.code.clone(), h.value()));
                    }
                }
                "ВЧ" if h.is_positive() => e.evening.push((c.date, h)),
                "РН" | "НУ" if c.source.is_none() => {
                    e.extras.push((c.date, c.code.clone(), h.value()))
                }
                _ => {}
            }
        }
    }
    Ok(out)
}
