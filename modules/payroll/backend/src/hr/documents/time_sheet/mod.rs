//! Document `hr.time_sheet` («Табель обліку використання робочого часу»): the days employees
//! actually worked in a month. A posted timesheet replaces the production calendar for the salary
//! of the month: without it, the worked days are the working days of the employment minus
//! vacations, sick leaves and leaves without pay. A v1 timesheet has no movements; a v2 one (with
//! cells of days and codes, [`crate::hr::documents::time_sheet::cells`]) writes `hr.worked_time`.

pub mod cells;
pub mod model;
pub mod staff;
pub mod print {
    pub mod timesheet;
}

use kernel::Hours;
use std::collections::{BTreeSet, HashMap};

use engine::document::Phase;
use engine::prelude::*;

use crate::hr::rules::notices::HrDocNotice as N;
use engine::notice::Notice;
use engine::typed::{AnyDocRef, DocDraft, DocInvariants, TypedRow};
use kernel::WorkingDays;

pub use model::{
    TimesheetCell, TimesheetDayInfo, TimesheetEmployeeInfo, TimesheetHeader, TimesheetMode,
    TimesheetRow, TimesheetTables, TimesheetTotals,
};

use crate::domain::count::Tally;
use crate::hr::documents::average_check::OverpaymentDecision;
use crate::hr::documents::time_sheet::cells as v2;
use crate::hr::model::calendar::Calendar;
use crate::hr::model::catalogs::employee::{EMPLOYEE, Employee};
use crate::hr::queries::employment::{Absences, Timeline};

pub const TIMESHEET_DOC: &str = "hr.time_sheet";
/// The table part of the rows by employee ([`TimesheetTables::F`]`.rows`).
pub const T_ROWS: &str = TimesheetTables::F.rows.name();
/// Letter code of idle time («простої», код 23 типової форми П-5, наказ № 489).
pub const IDLE_CODE: &str = "П";

/// Worked days by (employee, month) from the posted timesheets of an organization.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Timesheets {
    days: HashMap<(Id, Period), u32>,
    /// Dates of idle time («П», код 23 форми П-5) of the v2 timesheets.
    idle: HashMap<(Id, Period), BTreeSet<chrono::NaiveDate>>,
    /// The decisions about the salary paid for the idle days («Переплата за дні простою»).
    idle_overpayments: HashMap<(Id, Period), OverpaymentDecision>,
}

impl Timesheets {
    /// Loads the posted timesheets (optionally without one document): the whole organization,
    /// for the reports.
    pub fn load(
        ctx: &dyn engine::PostingReads,
        org: &Id,
        exclude: Option<AnyDocRef>,
    ) -> Result<Self> {
        if ctx.app().document_meta(TIMESHEET_DOC).is_none() {
            return Ok(Timesheets::default());
        }
        let docs = ctx.all_documents(&DocFilter {
            org: Some(*org),
            types: Some(vec![TIMESHEET_DOC.into()]),
            status: Some(DocStatus::Posted),
            include_deleted: Some(false),
            ascending: true,
            ..Default::default()
        })?;
        Self::of_docs(ctx, docs, exclude)
    }

    /// Like [`Timesheets::load`], for months `from..=to`. Finds the timesheets through the index of
    /// accounting months, so the read is bounded by organization × months.
    pub fn load_months(
        ctx: &dyn engine::BoundedReads,
        org: &Id,
        from: Period,
        to: Period,
        exclude: Option<AnyDocRef>,
    ) -> Result<Self> {
        let docs = crate::queries::page::posted_of_months(ctx, org, &[TIMESHEET_DOC], from, to)?;
        Self::of_docs(ctx, docs, exclude)
    }

    fn of_docs(
        ctx: &dyn engine::BoundedReads,
        docs: Vec<Document>,
        exclude: Option<AnyDocRef>,
    ) -> Result<Self> {
        let mut out = Timesheets::default();
        let r = TimesheetRow::F;
        for d in docs
            .into_iter()
            .filter(|d| exclude.is_none_or(|x| x.id() != d.id))
        {
            let Some(p) = d.header.read(TimesheetHeader::F.period)? else {
                continue;
            };
            if v2::is_v2(&d) {
                // v2: the salary pays the days in the «Worked» bucket (Р, РС); РВ is paid
                // separately and is not a salary day.
                let cells = v2::effective_cells(ctx, &d)?;
                for row in d.rows(T_ROWS) {
                    if let (Some(emp), Some(decision)) =
                        (row.read(r.employee)?, row.read(r.idle_overpayment)?)
                    {
                        out.idle_overpayments.insert((emp.id(), p), decision);
                    }
                }
                let mut by_emp: HashMap<Id, BTreeSet<chrono::NaiveDate>> = HashMap::new();
                for c in &cells {
                    by_emp.entry(c.employee).or_default();
                    if c.code == IDLE_CODE {
                        out.idle.entry((c.employee, p)).or_default().insert(c.date);
                    }
                    if crate::hr::model::catalogs::time_code::is_worked_day_code(&c.code) {
                        by_emp.entry(c.employee).or_default().insert(c.date);
                    }
                }
                for (emp, dates) in by_emp {
                    out.days.insert((emp, p), dates.iter().day_count());
                }
                continue;
            }
            for row in d.rows(T_ROWS) {
                if let Some(emp) = row.read(r.employee)? {
                    // saturate: a blank value means it was not entered (none / 0 / empty), as the
                    // form shows it
                    let worked = row.read(r.worked_days)?.unwrap_or_default().get();
                    let worked = u32::try_from(worked.max(0)).map_err(|_| {
                        Error::business(format!(
                            "Табель № {}: відпрацьовано {worked} днів — більше, ніж може бути",
                            d.number
                        ))
                    })?;
                    out.days.insert((emp.id(), p), worked);
                }
            }
        }
        Ok(out)
    }

    /// Dates of idle time of an employee in a month by the v2 timesheet.
    pub fn idle(&self, employee: &Id, p: Period) -> Vec<chrono::NaiveDate> {
        self.idle
            .get(&(*employee, p))
            .map(|d| d.iter().copied().collect())
            // saturate: an optional value that was not entered means none (0 / empty), as the form
            // shows it
            .unwrap_or_default()
    }

    /// The decision about the salary paid for the idle days of the month, entered in the timesheet.
    pub fn idle_overpayment(&self, employee: &Id, p: Period) -> Option<OverpaymentDecision> {
        self.idle_overpayments.get(&(*employee, p)).copied()
    }

    /// Worked days of an employee in a month by the timesheet, when there is one.
    pub fn worked(&self, employee: &Id, p: Period) -> Option<u32> {
        self.days.get(&(*employee, p)).copied()
    }
}

/// Working days of a month an employee can work: the working days of the employment minus
/// absences (vacations, sick leaves, leaves without pay).
pub fn available_days(
    cal: &Calendar,
    tl: &Timeline,
    absences: &Absences,
    employee: &Id,
    p: Period,
) -> u32 {
    tl.clip(p.first_day(), p.last_day())
        .into_iter()
        .map(|(from, to, _)| {
            cal.working_days(from, to)
                .saturating_sub(absences.absent_working_days(employee, from, to, cal))
        })
        .sum()
}

engine::document_kind!(
    pub TimeSheet = TIMESHEET_DOC
);

impl DocumentType for TimeSheet {
    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::of(
            TIMESHEET_DOC,
            "Табель обліку використання робочого часу",
            "Табелі обліку використання робочого часу",
        )
        // The total is the worked days of all employees: a count, not an amount.
        .total_of_kind(engine::meta::total_labels::TOTAL, engine::meta::FieldKind::Int)
        .moves(&["hr.worked_time"])
        .number_prefix("ТБ-")
        .printable()
        .header_of::<TimesheetHeader>()
        .tables_of::<TimesheetTables>()
        .command(
            DocumentCommand::new(v2::FILL, "Заповнити")
                .hint("Відмітки за графіками роботи і проведеними документами: відпустки, лікарняні, відрядження, робота понад норму, графіки змінності")
                .needs(&[TimesheetHeader::F.period.name()]),
        )
    }

    fn new_draft(
        &self,
        _ctx: &dyn engine::InteractiveReads,
        doc: &mut Document,
        _based_on: Option<&Document>,
    ) -> Result<()> {
        // Takes the month of the document date (the client's working period from `doc.new {date}`,
        // the end of the working month, or else today), not the server's month.
        let p = Period::of(doc.date);
        doc.header.write(TimesheetHeader::F.period, p);
        doc.date = p.last_day();
        Ok(())
    }

    /// The cells «Заповнити» fills and the rows of «Працівники» have an origin: a mark the
    /// accountant typed in the form or the grid is «Змінено вручну», and an employee they chose is
    /// «Додано вручну». The core detects these by comparing with what the fill produced, and the
    /// recalculation and «Заповнити» keep them.
    fn filled_tables(&self) -> &'static [engine::document::fill::FilledTable] {
        &[v2::CELLS_FILLED, v2::ROWS_FILLED]
    }

    fn fill(&self, ctx: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        if v2::is_v2(doc) {
            return v2::recalc(ctx, doc);
        }
        let h = TimesheetHeader::F;
        doc.header.unset(h.norm_days);
        let Some(p) = doc.header.read(h.period)? else {
            return Ok(());
        };
        let cal = Calendar::load(ctx)?;
        // Reads the absences of only the employees in the rows, through the index of parties.
        let mut staff: Vec<Id> = Vec::new();
        for r in doc.rows(T_ROWS) {
            if let Some(e) = r.read(TimesheetRow::F.employee)? {
                staff.push(e.id());
            }
        }
        let absences = Absences::load_of(ctx, &doc.org, &staff, None)?;
        doc.header
            .write(h.norm_days, WorkingDays::new(i64::from(cal.month_norm(p))));
        let r = TimesheetRow::F;
        let mut total = WorkingDays::ZERO;
        let org = doc.org;
        for row in doc.rows_mut(T_ROWS) {
            row.unset(r.available_days);
            total += row.read_or_default(r.worked_days)?;
            let Some(item) = row
                .read(r.employee)?
                // saturate: a deleted or missing card reads as none, and the row shows it blank
                .and_then(|id| ctx.catalog_item_opt(&id.id()).ok().flatten())
            else {
                continue;
            };
            if item.catalog_type != EMPLOYEE {
                continue;
            }
            let emp = Employee::from_item(&item)?;
            let tl = Timeline::load(ctx, &org, &emp)?;
            let available = available_days(&cal, &tl, &absences, &emp.id, p);
            row.write(r.available_days, WorkingDays::new(i64::from(available)));
        }
        doc.totals.write(TimesheetTotals::F.total, total);
        Ok(())
    }

    /// The values of the cell matrix: the employees' personnel numbers and totals, and each day's
    /// norm and marks. They are the numbers of `hr.timeSheetGrid.get` for the same body.
    fn matrix_info(
        &self,
        ctx: &dyn engine::BoundedReads,
        doc: &Document,
        table: &str,
    ) -> Result<Option<engine::meta::MatrixInfo>> {
        if table != v2::T_CELLS {
            return Ok(None);
        }
        v2::matrix_info(ctx, doc)
    }

    fn post(&self, ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
        let mut set = MovementSet::new();
        if v2::is_v2(doc) {
            v2::post(ctx, doc, &mut set)?;
        }
        Ok(set)
    }

    fn check(
        &self,
        ctx: &dyn engine::BoundedReads,
        doc: &Document,
        phase: Phase,
        out: &mut DocChecks,
    ) -> Result<()> {
        match phase {
            Phase::Edit => {}
            Phase::Commit | Phase::Withdraw => return Ok(()),
        }
        out.notices(hours_over_40(ctx, doc)?);
        Ok(())
    }

    /// The absences of the posted documents and the posted payroll of the month are other
    /// documents: warnings of the posting, not of the form.
    fn check_books(
        &self,
        ctx: &dyn PostingReads,
        doc: &Document,
        phase: Phase,
        out: &mut DocChecks,
    ) -> Result<()> {
        if phase != Phase::Commit || !out.shows_warnings() {
            return Ok(());
        }
        if v2::is_v2(doc) {
            out.notices(v2::warnings(ctx, doc)?);
        }
        out.notices(payroll_posted(ctx, doc)?);
        Ok(())
    }
}

/// Warns when a posted timesheet belongs to a month whose «Нарахування зарплати» is already posted
/// and accrued the salary for different worked days. Without it, a changed timesheet of a reopened
/// month would be reposted silently, and only the closing step «Перевірка зарплати» would show that
/// the posted accrual no longer matches it. The salary for the time worked follows the timesheet
/// (Закон «Про оплату праці», ст. 1; КЗпП ст. 30, the record of the time worked), so the accrual
/// has to be recalculated. It is a warning, not a rejection, because the accountant may correct the
/// timesheet first and the accrual next.
fn payroll_posted(ctx: &dyn PostingReads, doc: &Document) -> Result<Vec<Notice>> {
    let accrual = crate::payroll::ACCRUAL_DOC;
    if doc.status != DocStatus::Posted || ctx.app().document_meta(accrual).is_none() {
        return Ok(Vec::new());
    }
    let period = TimesheetHeader::F.period;
    let Some(p) = doc.header.read(period)? else {
        return Ok(Vec::new());
    };
    let docs = crate::payroll::PayrollDocs::load(ctx, &doc.org, None)?;
    let Some(ids) = docs.by_period.get(&p) else {
        return Ok(Vec::new());
    };
    let kinds = crate::payroll::Kinds::load(ctx)?;
    // Collects the worked days from the salary rows of the month by employee, and the accruals.
    let mut accrued: std::collections::BTreeMap<Id, i64> = std::collections::BTreeMap::new();
    let mut numbers = Vec::new();
    for id in ids {
        let d = ctx.document(id)?;
        numbers.push(d.number.clone());
        for r in crate::payroll::accrual_rows(&d, p)? {
            if r.action == p
                && kinds
                    .get(&r.kind)
                    .is_some_and(|k| k.method == crate::payroll::AccrualMethod::Salary)
            {
                *accrued.entry(r.employee).or_insert(0) += r.days;
            }
        }
    }
    let sheets = Timesheets::load(ctx, &doc.org, None)?;
    let mut differ = Vec::new();
    for (emp, days) in &accrued {
        let Some(worked) = sheets.worked(emp, p) else {
            continue;
        };
        if i64::from(worked) != *days {
            let name = ctx
                .catalog_item_opt(emp)?
                .map(|i| i.name)
                // saturate: text for the user: a missing value shows as empty text
                .unwrap_or_default();
            differ.push(format!(
                "{name} — за табелем {worked}, у нарахуванні {days} роб. дн. оплати за окладом"
            ));
        }
    }
    if differ.is_empty() {
        return Ok(Vec::new());
    }
    Ok(vec![Notice::on(
        N::TimesheetPayrollDiffers,
        FieldError::new(
            period.name(),
            format!(
                "За {} уже проведено «Нарахування зарплати» {}, і воно не відповідає табелю ({}). Перерахуйте нарахування («Заповнити» і проведіть повторно)",
                p.label_ua(),
                numbers.join(", "),
                differ.join("; ")
            ),
        ),
    )])
}

/// Reports schedules over 40 hours a week used on days outside martial law: ч. 1 ст. 50 КЗпП allows
/// no more than 40 hours, and ч. 1 ст. 6 Закону № 2136-IX allows up to 60 only during martial law.
/// A schedule is checked on save as of the working date, so the month of the timesheet may lie
/// outside martial law. An employee's schedule is read by its id (a bounded read, for the form).
/// With no schedule from the order or the card, the default five-day week of the normal working
/// time applies, which is never above the norm.
fn hours_over_40(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<Vec<Notice>> {
    let mut out = Vec::new();
    let period = TimesheetHeader::F.period;
    let Some(p) = doc.header.read(period)? else {
        return Ok(out);
    };
    let cal = Calendar::load(ctx)?;
    let peace: Vec<chrono::NaiveDate> =
        crate::hr::model::calendar::days(p.first_day(), p.last_day())
            .filter(|d| !cal.is_martial(*d))
            .collect();
    let Some(first_peace) = peace.first().copied() else {
        return Ok(out);
    };
    let mut employees: Vec<Id> = Vec::new();
    let from_cells = doc
        .rows(v2::T_CELLS)
        .iter()
        .map(|r| r.read(TimesheetCell::F.employee));
    let from_rows = doc
        .rows(T_ROWS)
        .iter()
        .map(|r| r.read(TimesheetRow::F.employee));
    for e in from_cells.chain(from_rows) {
        if let Some(e) = e?.map(|r| r.id())
            && !employees.contains(&e)
        {
            employees.push(e);
        }
    }
    let mut named: BTreeSet<String> = BTreeSet::new();
    for e in employees {
        let Ok(emp) = Employee::load(ctx, &e) else {
            continue;
        };
        let tl = Timeline::load(ctx, &doc.org, &emp)?;
        for d in &peace {
            let Some(s) = schedule_on(ctx, &doc.org, &emp, &tl, *d)? else {
                continue;
            };
            let normal = crate::hr::model::norms::keys::WEEK_HOURS_NORMAL
                .on(ctx, *d)?
                .value();
            if s.weekly_hours > Hours::new(normal) && tl.is_employed_on(*d) {
                if named.insert(s.name.clone()) {
                    out.push(Notice::on(N::TimesheetScheduleOver40, FieldError::new(
                        period.name(),
                        format!(
                            "Графік «{}» — {} год на тиждень, а з {} воєнного стану немає: нормальна тривалість — не більше {} год (ч. 1 ст. 50 КЗпП; до 60 — лише під час воєнного стану, ч. 1 ст. 6 Закону № 2136-IX)",
                            s.name,
                            s.weekly_hours.value().normalize(),
                            kernel::format_date_ua(first_peace),
                            normal.normalize()
                        ),
                    )));
                }
                break;
            }
        }
    }
    Ok(out)
}

/// The employee's schedule on `d`, read by id (from the order in force, else from the card): the
/// same choice as `Schedules::of`, without loading the organization's catalog. `None` if no
/// schedule is named or it is not a schedule of the organization (the default five-day week).
fn schedule_on(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    emp: &Employee,
    tl: &Timeline,
    d: chrono::NaiveDate,
) -> Result<Option<crate::hr::model::catalogs::work_schedule::Schedule>> {
    use crate::hr::model::catalogs::work_schedule::{Schedule, WORK_SCHEDULE};
    let Some(id) = tl
        .terms_on(d)
        .and_then(|t| t.into_value().schedule)
        .or(emp.work_schedule)
    else {
        return Ok(None);
    };
    match ctx.catalog_item_opt(&id)? {
        Some(item)
            if item.catalog_type == WORK_SCHEDULE
                && item.org == Some(*org)
                && !item.deletion_mark
                && !item.is_group =>
        {
            Ok(Some(Schedule::from_item(ctx, &item)?))
        }
        _ => Ok(None),
    }
}

/// One posted timesheet per organization and month.
fn check_single(ctx: &dyn engine::PostingReads, doc: &Document, p: Period) -> Result<()> {
    {
        let others = ctx.all_documents(&{
            let mut f = DocFilter {
                org: Some(doc.org),
                types: Some(vec![TIMESHEET_DOC.into()]),
                status: Some(DocStatus::Posted),
                include_deleted: Some(false),
                ..Default::default()
            };
            f.where_.push(TimesheetHeader::K.period.eq(&p));
            f
        })?;
        if let Some(other) = others.iter().find(|d| d.id != doc.id) {
            // saturate: a document without a title shows an empty one
            let title = ctx.document_title(&other.id)?.unwrap_or_default();
            return Err(Error::business(format!(
                "За {} уже проведено «{title}». Внесіть зміни в той табель або скасуйте його проведення.",
                p.label_ua()
            )));
        }
        Ok(())
    }
}

/// Invariants of the timesheet (`engine::typed::DocInvariants`): the month and the date. A
/// day-by-day timesheet gets the checks of [`v2`]; a summary timesheet needs at least one employee
/// of the organization, each listed once, with days worked neither negative nor more than
/// available. Then there may be only one posted timesheet a month. A malformed month or summary row
/// is an error on its field and stops the document's own checks. These errors are returned
/// immediately, and the checks that follow run only if there are none.
impl DocInvariants for TimeSheet {
    type Reading = DocDraft<TimeSheet>;

    fn check_reads(
        doc: &Self::Reading,
        ctx: &dyn engine::PostingReads,
        _errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        let h = TimesheetHeader::F;
        doc.strict_fields(&[h.period.erased()], &[])?;
        let (org, date) = (doc.doc.org, doc.doc.date);
        let mut errors = Vec::new();
        let Some(p) = doc.header.period else {
            return Err(Error::field(
                h.period.name(),
                "Місяць табеля має формат РРРР-ММ, наприклад 2026-03",
            ));
        };
        if !p.contains(date) {
            errors.push(FieldError::new(
                "date",
                format!(
                    "Дата табеля має належати місяцю {}; зазвичай це останній день місяця",
                    p.label_ua()
                ),
            ));
        }
        if v2::is_v2(&doc.doc) {
            v2::validate(ctx, &doc.doc, &mut errors)?;
            Error::check(errors)?;
            return check_single(ctx, &doc.doc, p);
        }
        let (rows, r) = (TimesheetTables::F.rows, TimesheetRow::F);
        doc.strict_table(rows)?;
        if doc.tables.rows.is_empty() {
            errors.push(FieldError::new(
                rows.name(),
                "Додайте хоча б одного працівника",
            ));
        }
        let cal = Calendar::load(ctx)?;
        let absences = Absences::load(ctx, &org, None)?;
        let mut seen = BTreeSet::new();
        for (i, row) in doc.tables.rows.iter().enumerate() {
            // saturate: an optional value that was not entered means none (0 / empty), as the form
            // shows it
            let worked = row.worked_days.unwrap_or_default();
            if worked.get() < 0 {
                errors.push(rows.row_error(
                    i,
                    r.worked_days,
                    "кількість днів не може бути від'ємною",
                ));
            }
            let Some(id) = row.employee else {
                continue;
            };
            let id = id.id();
            let Some(item) = ctx.catalog_item_opt(&id)? else {
                continue;
            };
            if item.org != Some(org) {
                errors.push(rows.row_error(
                    i,
                    r.employee,
                    format!("працівник «{}» належить іншій організації", item.name),
                ));
                continue;
            }
            if !seen.insert(id) {
                errors.push(rows.row_error(
                    i,
                    r.employee,
                    format!("працівник «{}» уже є в табелі", item.name),
                ));
                continue;
            }
            let emp = Employee::from_item(&item)?;
            let tl = Timeline::load(ctx, &org, &emp)?;
            let available = available_days(&cal, &tl, &absences, &emp.id, p);
            if worked.get() > i64::from(available) {
                errors.push(rows.row_error(
                    i,
                    r.worked_days,
                    format!(
                        "«{}» може відпрацювати в {} не більше {available} роб. дн. (робочі дні трудових відносин без відпусток і лікарняних)",
                        emp.name,
                        p.label_ua()
                    ),
                ));
            }
        }
        Error::check(errors)?;
        check_single(ctx, &doc.doc, p)
    }
}

/// Registers the document type and its print forms.
pub fn register(m: &mut ModuleBuilder<'_>) {
    m.document(TimeSheet)
        .print(print::timesheet::TimesheetForm)
        .typed::<TimeSheet>()
        .invariants()
        // Legally posted without records (a source document of the payroll calculation: it may
        // record no deviations): `engine.posted_has_movements`.
        .legal_path("engine.posted_has_movements");
}
