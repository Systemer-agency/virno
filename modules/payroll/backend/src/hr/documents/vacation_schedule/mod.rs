//! Document `hr.vacation_schedule` («Графік відпусток»): the planned annual vacations of a year.
//! Posting means approval, and there are no movements. The report `hr.vacation_schedule_progress`
//! compares the plan with the posted vacations.
//!
//! * ст. 10 Закону «Про відпустки», ч. 11: the employee is notified in writing of the start of the
//!   vacation no later than two weeks before the date in the schedule (policy
//!   `hr.vacationNoticeDays`, 14); ст. 79 КЗпП: the employer approves the schedule with the trade
//!   union.
//! * ст. 12 ч. 1: a vacation may be divided into parts, with the main continuous part at least 14
//!   calendar days (warning).
//! * Model form: додаток 41 до наказу Мін'юсту від 09.07.2026 № 1860/5 (minjust.gov.ua/n/22750,
//!   графи звірено).

pub mod model;
pub mod print {
    pub mod vacation_notices;
    pub mod vacation_schedule_print;
}

use crate::hr::rules::notices::HrDocNotice as N;
use chrono::NaiveDate;
use engine::document::Phase;
use engine::notice::Notice;
use engine::prelude::*;
use engine::typed::{DocDraft, DocInvariants, Ref, TypedRow};
use kernel::FractionalDays;
use kernel::Year;

pub use model::{
    PlannedKind, ScheduleRow, VacationScheduleHeader, VacationScheduleTables,
    VacationScheduleTotals,
};

use crate::domain::text::fmt_date;
use crate::hr::model::calendar::Calendar;
use crate::hr::model::catalogs::employee::Employee;
use crate::hr::model::policy::HrPolicy;
use crate::hr::queries::employment::Timeline;
use crate::hr::queries::vacation_rights;

pub const VACATION_SCHEDULE: &str = "hr.vacation_schedule";
/// The table part of the planned vacations ([`VacationScheduleTables::F`]`.rows`).
pub const T_ROWS: &str = VacationScheduleTables::F.rows.name();
pub const FILL: &str = "hr.vacationSchedule.fill";

/// Kinds planned by the schedule: paid annual vacations.
pub const PLANNED_KINDS: &[(&str, &str)] = PlannedKind::OPTIONS;

/// The last day of a vacation of `days` calendar days from `start`; observed public holidays
/// (peacetime) lengthen it (ст. 5 Закону «Про відпустки»).
pub fn planned_end(cal: &Calendar, start: NaiveDate, days: i64) -> NaiveDate {
    let mut d = start;
    let mut left = days;
    loop {
        if !cal.is_observed_holiday(d) {
            left -= 1;
        }
        if left <= 0 {
            return d;
        }
        d = d + chrono::Days::new(1);
    }
}

engine::document_kind!(
    pub VacationSchedule = VACATION_SCHEDULE
);

impl DocumentType for VacationSchedule {
    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::of(VACATION_SCHEDULE, "Графік відпусток", "Графіки відпусток")
            .total_labels(&[engine::meta::total_labels::TOTAL])
            .number_prefix("ГВ-")
            .printable()
            .header_of::<VacationScheduleHeader>()
            .tables_of::<VacationScheduleTables>()
            .command(
                DocumentCommand::new(FILL, "Заповнити")
                    .hint("Працівники з невикористаним залишком на 1 січня і правом року")
                    .needs(&[VacationScheduleHeader::F.year.name()]),
            )
    }

    fn new_draft(
        &self,
        _ctx: &dyn engine::InteractiveReads,
        doc: &mut Document,
        _b: Option<&Document>,
    ) -> Result<()> {
        // The year after the document date (the client's working period), not the year after the
        // server's.
        // saturate: calendar arithmetic of a date the program accepts (kernel::MIN_YEAR…MAX_YEAR):
        // it cannot fail; the fallback is never taken
        let next = Year::of(doc.date).next().unwrap_or(Year::of(doc.date));
        doc.header.write(VacationScheduleHeader::F.year, next);
        Ok(())
    }

    fn fill(&self, ctx: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        let cal = Calendar::load(ctx)?;
        let policy = HrPolicy::for_org(ctx, &doc.org, doc.date)?;
        let f = ScheduleRow::F;
        let mut total = kernel::Days::ZERO;
        for r in doc.rows_mut(T_ROWS) {
            r.unset(f.planned_end);
            r.unset(f.notify_by);
            let (Some(start), Some(days)) = (r.read(f.planned_start)?, r.read(f.days)?) else {
                continue;
            };
            if !days.is_positive() {
                continue;
            }
            total += days;
            r.write(f.planned_end, planned_end(&cal, start, days.get()));
            r.write(f.notify_by, policy.notify_by(start));
        }
        doc.totals.write(VacationScheduleTotals::F.total, total);
        Ok(())
    }

    fn post(&self, _ctx: &PostingCtx<'_>, _doc: &Document) -> Result<MovementSet> {
        Ok(MovementSet::new())
    }

    /// The only part of an annual vacation shorter than 14 days (ст. 12 Закону «Про відпустки»)
    /// and planned days above the balance.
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
        // The norms apply as of 1 January of the year of the schedule. The year is required: a
        // draft without it has no rows to check yet.
        let Some(year) = doc.header.read(VacationScheduleHeader::F.year)? else {
            return Ok(());
        };
        let year_start = year.first_day();
        let f = ScheduleRow::F;
        let rows = doc.rows(T_ROWS);
        // A blank kind is not the annual vacation.
        let annual =
            |r: &Row| -> Result<bool> { Ok(r.read(f.vacation_kind)? == Some(PlannedKind::Annual)) };
        for (i, r) in rows.iter().enumerate() {
            let (Some(e), Some(days)) = (r.read(f.employee)?, r.read(f.days)?) else {
                continue;
            };
            if !annual(r)? {
                continue;
            }
            let mut parts: Vec<kernel::Days> = Vec::new();
            for o in rows {
                if o.read(f.employee)? == Some(e)
                    && annual(o)?
                    && let Some(d) = o.read(f.days)?
                {
                    parts.push(d);
                }
            }
            // ч. 1 ст. 12 Закону «Про відпустки» requires a part of at least 14 calendar days
            // (`hr.vacation_main_part_min_days` on 1 January of the year of the schedule).
            let main_part =
                crate::hr::model::norms::keys::VACATION_MAIN_PART_MIN_DAYS.on(ctx, year_start)?;
            if parts.iter().all(|d| *d < main_part) && parts.first() == Some(&days) {
                out.notice(Notice::on(N::VacationScheduleMainPart, FieldError::new(
                    format!("{T_ROWS}[{i}].{}", f.days.name()),
                    format!("Відпустки, рядок {}: одна з частин щорічної відпустки має бути не менше {} к. дн. (ч. 1 ст. 12 Закону «Про відпустки»)", i + 1, main_part.get()),
                )));
            }
        }
        Ok(())
    }
}

/// `hr.vacationSchedule.fill`: one row per employee working on 1 January of the year (or hired
/// during it), with the unused balance on 1 January plus the right of the year. With
/// `include_rights`, the additional kinds are included too.
pub fn fill(ctx: &ReadCtx<'_>, doc: &mut Document, include_rights: bool) -> Result<()> {
    let h = VacationScheduleHeader::F;
    let path = format!("doc.header.{}", h.year.name());
    let year = doc
        .header
        .read(h.year)?
        .ok_or_else(|| Error::field(&path, format!("Не заповнено поле «{}»", h.year.label())))?;
    let (jan1, dec31) = (year.first_day(), year.last_day());
    let division = doc.header.read(h.division)?.map(|r| r.id());
    let mut rows = Vec::new();
    for emp in Employee::list(ctx, &doc.org)? {
        if emp.employment.is_contractor() {
            continue;
        }
        let tl = Timeline::load(ctx, &doc.org, &emp)?;
        let Some((from, _, terms)) = tl.clip(jan1, dec31).into_iter().next() else {
            continue;
        };
        if division.is_some() && terms.division != division {
            continue;
        }
        // The balance on 1 January (or the hire) and the right of the working year that starts in
        // the year.
        let on = from.max(jan1);
        let r = vacation_rights::rights(ctx, &doc.org, &emp, &tl, on, None)?;
        let s = vacation_rights::Subject::load(ctx, &doc.org, &emp, &tl, None, on)?;
        let year_right = vacation_rights::annual_days(ctx, &s, on)?.0;
        let mut kinds: Vec<(String, i64)> = Vec::new();
        let (annual_code, children_code) =
            (PlannedKind::Annual.code(), PlannedKind::Children.code());
        // saturate: an optional value that was not entered means none (0 / empty), as the form
        // shows it
        let annual = r.total(annual_code).map(|t| t.balance).unwrap_or_default();
        let annual_now = r
            .current_work_year()
            .and_then(|y| y.kinds.iter().find(|k| k.kind == annual_code))
            .map(|k| k.accrued)
            // saturate: an optional value that was not entered means none (0 / empty), as the form
            // shows it
            .unwrap_or_default();
        // Whole days after `ceil`, far within `i64`.
        let carry = whole_days((annual - annual_now).positive_part().ceil());
        kinds.push((annual_code.into(), carry + year_right));
        if include_rights {
            for t in r.totals.iter().filter(|t| t.kind != annual_code) {
                let d = whole_days(t.balance.positive_part().ceil());
                // The leave of ст. 19 is for the calendar year and the rest are for the working
                // year (the Chornobyl leave and the leave of ст. 16-2 go by their balance).
                let year = if t.kind == children_code {
                    r.children_years().next_back()
                } else {
                    r.current_work_year()
                };
                let entitled = year
                    .and_then(|y| y.kinds.iter().find(|k| k.kind == t.kind))
                    .map(|k| whole_days(k.entitled))
                    // saturate: an optional value that was not entered means none (0 / empty), as the form
                    // shows it
                    .unwrap_or(0);
                if d.max(entitled) > 0 {
                    kinds.push((t.kind.clone(), d.max(entitled)));
                }
            }
        }
        let f = ScheduleRow::F;
        for (kind, days) in kinds {
            if days <= 0 {
                continue;
            }
            let mut row = Row::new();
            row.write(f.employee, Ref::new(emp.id));
            match PlannedKind::parse(&kind) {
                Some(k) => row.write(f.vacation_kind, k),
                // A right of a kind the schedule does not plan is written under its own name (the
                // check of the form reports it).
                None => {
                    row.insert(f.vacation_kind.name().to_string(), Value::String(kind));
                }
            }
            row.write(f.days, kernel::Days::new(days));
            rows.push(row);
        }
    }
    doc.tables.insert(T_ROWS.into(), rows);
    Ok(())
}

/// A row of a posted schedule (for the progress report and the vacation's `scheduleRow`).
#[derive(Debug, Clone, PartialEq)]
pub struct PlanRow {
    pub doc: Id,
    pub number: String,
    pub line: usize,
    pub employee: Id,
    pub kind: String,
    pub start: NaiveDate,
    pub days: i64,
    pub end: NaiveDate,
    pub notify_by: NaiveDate,
    pub notified_on: Option<NaiveDate>,
}

/// The «Вид відпустки» code of a row as stored. «Заповнити» writes the kinds of the rights that the
/// schedule does not offer under their own names, so the code is read as text, not as
/// [`PlannedKind`].
fn stored_kind(r: &Row) -> engine::Result<String> {
    let f = ScheduleRow::F.vacation_kind;
    r.text_of(f.name(), f.label())
}

/// Rows of the posted schedules of a year.
pub fn posted_rows(ctx: &ReadCtx<'_>, org: &Id, year: i32) -> Result<Vec<PlanRow>> {
    let mut out = Vec::new();
    let docs = ctx.all_documents(&DocFilter {
        org: Some(*org),
        types: Some(vec![VACATION_SCHEDULE.into()]),
        status: Some(DocStatus::Posted),
        include_deleted: Some(false),
        ascending: true,
        ..Default::default()
    })?;
    let cal = Calendar::load(ctx)?;
    let f = ScheduleRow::F;
    for d in docs {
        if d.header
            .read(VacationScheduleHeader::F.year)?
            .map(Year::get)
            != Some(year)
        {
            continue;
        }
        let policy = HrPolicy::for_org(ctx, org, d.date)?;
        for (i, r) in d.rows(T_ROWS).iter().enumerate() {
            let (Some(e), Some(start), Some(days)) = (
                r.read(f.employee)?,
                r.read(f.planned_start)?,
                r.read(f.days)?,
            ) else {
                continue;
            };
            let (e, days) = (e.id(), days.get());
            out.push(PlanRow {
                doc: d.id,
                number: d.number.clone(),
                line: i,
                employee: e,
                // The code as stored: a row filled with a kind outside the list keeps it.
                kind: stored_kind(r)?,
                start,
                days,
                end: planned_end(&cal, start, days),
                notify_by: policy.notify_by(start),
                notified_on: r.read(f.notified_on)?,
            });
        }
    }
    Ok(out)
}

/// The whole days of a day count that may have a fraction (after `ceil`, or an entitlement of whole
/// days). A fraction or a number out of `i64` counts as none.
fn whole_days(d: FractionalDays) -> i64 {
    // saturate: an optional value that was not entered means none (0 / empty), as the form
    // shows it
    d.whole_days().map_or(0, kernel::Days::get)
}

/// Invariants of the vacation schedule (`engine::typed::DocInvariants`): the days of a row are
/// positive, the start is in the year of the schedule, and the periods of one employee do not
/// overlap. The schedule is read as a draft; a malformed value is an error on its field and stops
/// the document's own checks.
impl DocInvariants for VacationSchedule {
    type Reading = DocDraft<VacationSchedule>;

    fn check_reads(
        doc: &Self::Reading,
        _ctx: &dyn engine::PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        doc.strict_problems()?;
        let (rows, f) = (VacationScheduleTables::F.rows, ScheduleRow::F);
        let year = doc.header.year;
        let mut spans: Vec<(usize, Ref<engine::kinds::Employee>, NaiveDate, NaiveDate)> =
            Vec::new();
        for (i, r) in doc.tables.rows.iter().enumerate() {
            if let Some(d) = r.days
                && !d.is_positive()
            {
                errors.push(rows.row_error(i, f.days, "кількість днів має бути більшою за нуль"));
            }
            let (Some(e), Some(start), Some(end)) = (r.employee, r.planned_start, r.planned_end)
            else {
                continue;
            };
            if let Some(y) = year
                && !y.contains(start)
            {
                errors.push(rows.row_error(
                    i,
                    f.planned_start,
                    format!("початок відпустки поза роком графіка {y}"),
                ));
            }
            for (j, oe, os, oend) in &spans {
                if *oe == e && start <= *oend && *os <= end {
                    errors.push(rows.row_error(
                        i,
                        f.planned_start,
                        format!(
                            "період {}–{} перетинається з рядком {} того самого працівника",
                            fmt_date(start),
                            fmt_date(end),
                            j + 1
                        ),
                    ));
                }
            }
            spans.push((i, e, start, end));
        }
        Ok(())
    }
}

/// Registers the document type and its print forms.
pub fn register(m: &mut ModuleBuilder<'_>) {
    m.document(VacationSchedule)
        .place("hr", 45)
        .print(print::vacation_schedule_print::VacationSchedulePrint)
        .print(print::vacation_notices::VacationNotices)
        .typed::<VacationSchedule>()
        .invariants();
}
