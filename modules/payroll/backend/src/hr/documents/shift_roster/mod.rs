//! Document `hr.shift_roster` («Графік змінності»): a month's shifts of the employees on a roster
//! or cycle schedule, each with its date, start and hours; night hours (22:00–06:00, ст. 54 КЗпП)
//! and evening hours (the policy `hr.eveningFrom` / `hr.eveningTo`) are computed. It makes no
//! movements: the timesheet reads the posted rosters when it is filled, and the schedule day of a
//! `roster` schedule comes from them.
//!
//! * A rest between shifts shorter than double the previous shift (ч. 1 ст. 59 КЗпП) gets a
//!   warning.
//! * The roster is brought to the employees in advance (ст. 58 КЗпП: shifts alternate evenly; «not
//!   later than a month before» is from п. 13 Типових правил внутрішнього трудового розпорядку
//!   № 213 від 20.07.1984, «як правило», unverified); a roster dated later gets a warning.

pub mod model;
pub mod print {
    pub mod shift_roster_print;
}

use std::collections::{BTreeMap, HashMap};

use crate::hr::rules::notices::HrDocNotice as N;
use chrono::{NaiveDate, NaiveDateTime, NaiveTime};
use engine::document::Phase;
use engine::notice::Notice;
use engine::prelude::*;
use engine::typed::{DocDraft, DocInvariants, Ref, TypedRow};
use kernel::Hours;
use kernel::OnDate;
use rust_decimal_macros::dec;

pub use model::{
    ShiftCell, ShiftRosterDayInfo, ShiftRosterEmployeeTotals, ShiftRosterHeader, ShiftRosterTables,
};

use crate::domain::text::fmt_date;
use crate::hr::model::calendar::{Calendar, days};
use crate::hr::model::catalogs::employee::Employee;
use crate::hr::model::catalogs::work_schedule::{Schedule, ScheduleKind};
use crate::hr::model::norms::keys as norms;
use crate::hr::model::policy::HrPolicy;
use crate::hr::queries::employment::Timeline;

pub const SHIFT_ROSTER: &str = "hr.shift_roster";
/// The table part of the shifts ([`ShiftRosterTables::F`]`.cells`).
pub const T_CELLS: &str = ShiftRosterTables::F.cells.name();
pub const FILL: &str = "hr.shiftRoster.fill";

/// A shift of a posted roster.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shift {
    pub start: Option<NaiveTime>,
    pub hours: Hours,
    pub night: Hours,
    pub evening: Hours,
}

fn parse_time(s: &str) -> Option<NaiveTime> {
    // saturate: the program wrote this value itself (an id, a date, a code in its own JSON); an
    // unreadable one is treated as missing
    NaiveTime::parse_from_str(s.trim(), "%H:%M").ok()
}

/// The start of the shift in a row, «ГГ:ХХ»; `None` if it is blank or not a time (the check of the
/// row reports it). A damaged value is an error of the field.
fn start_of(r: &Row) -> Result<Option<NaiveTime>> {
    Ok(r.read(ShiftCell::F.start)?.and_then(|s| parse_time(&s)))
}

/// Minutes of `[start, start + hours)` inside the daily window `[from, to)` (a window that
/// wraps midnight, like 22:00–06:00, too).
fn overlap_hours(start: NaiveTime, hours: Decimal, from: NaiveTime, to: NaiveTime) -> Decimal {
    // not-a-norm: technical: 60 minutes in an hour
    let minutes = (hours * dec!(60))
        .round_dp_with_strategy(0, kernel::ROUNDING)
        .to_string()
        .parse::<i64>()
        // saturate: an optional value that was not entered means none (0 / empty), as the form
        // shows it
        .unwrap_or(0);
    // not-a-norm: technical: an arbitrary reference date for time-of-day arithmetic (a shift
    // against the night window); the result does not depend on it
    let base = kernel::date!(2000, 1, 1);
    let s = NaiveDateTime::new(base, start);
    let e = s + chrono::Duration::minutes(minutes);
    let mut total = 0i64;
    for day in -1..=2 {
        let d = base + chrono::Duration::days(day);
        let ws = NaiveDateTime::new(d, from);
        let mut we = NaiveDateTime::new(d, to);
        if to <= from {
            we += chrono::Duration::days(1);
        }
        let a = s.max(ws);
        let b = e.min(we);
        if b > a {
            total += (b - a).num_minutes();
        }
    }
    // not-a-norm: technical: 60 minutes in an hour
    (Decimal::from(total) / dec!(60)).round_dp_with_strategy(2, kernel::ROUNDING)
}

/// The night window of ч. 3 ст. 54 КЗпП on `date`: from the hour `hr.night_from_hour` (22:00) to
/// the hour `hr.night_to_hour` (06:00).
pub fn night_window(
    ctx: &dyn engine::BoundedReads,
    date: NaiveDate,
) -> Result<(NaiveTime, NaiveTime)> {
    let hour = |h: u32| {
        NaiveTime::from_hms_opt(h, 0, 0)
            .ok_or_else(|| Error::internal(format!("година нічного часу «{h}» — поза межами доби")))
    };
    Ok((
        hour(norms::NIGHT_FROM_HOUR.on(ctx, date)?)?,
        hour(norms::NIGHT_TO_HOUR.on(ctx, date)?)?,
    ))
}

/// The night window on `date` ([`night_window`]) and how many of its hours fall within a day of
/// `day_hours` counted from midnight: the most night hours a day can have (ст. 54 КЗпП:
/// 22:00–06:00, 8 hours).
pub fn night_of_day(
    ctx: &dyn engine::BoundedReads,
    date: NaiveDate,
    day_hours: Hours,
) -> Result<((NaiveTime, NaiveTime), Hours)> {
    let night = night_window(ctx, date)?;
    Ok((
        night,
        Hours::new(night_hours(NaiveTime::MIN, day_hours.value(), night)),
    ))
}

/// Night hours of a shift in the night window ([`night_window`], ст. 54 КЗпП: 22:00–06:00).
pub fn night_hours(start: NaiveTime, hours: Decimal, night: (NaiveTime, NaiveTime)) -> Decimal {
    overlap_hours(start, hours, night.0, night.1)
}

/// Evening hours of a shift by the policy window.
pub fn evening_hours(start: NaiveTime, hours: Decimal, policy: &HrPolicy) -> Decimal {
    match (
        parse_time(&policy.evening_from),
        parse_time(&policy.evening_to),
    ) {
        (Some(f), Some(t)) => overlap_hours(start, hours, f, t),
        _ => Decimal::ZERO,
    }
}

/// Shifts of the posted rosters of an organization by (employee, date): the whole organization,
/// for the reports.
pub fn posted_shifts(
    ctx: &dyn engine::PostingReads,
    org: &Id,
) -> Result<HashMap<(Id, NaiveDate), Shift>> {
    if ctx.app().document_meta(SHIFT_ROSTER).is_none() {
        return Ok(HashMap::new());
    }
    let docs = ctx.all_documents(&DocFilter {
        org: Some(*org),
        types: Some(vec![SHIFT_ROSTER.into()]),
        status: Some(DocStatus::Posted),
        include_deleted: Some(false),
        ascending: true,
        ..Default::default()
    })?;
    shifts_of(&docs, None)
}

/// [`posted_shifts`] of the employees `employees` only. It reads the rosters that plan them through
/// the index of the parties, so the read is bounded by the employees.
pub fn posted_shifts_of(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    employees: &[Id],
) -> Result<HashMap<(Id, NaiveDate), Shift>> {
    let docs =
        crate::queries::page::posted_of_parties(ctx, org, &[SHIFT_ROSTER], employees, None, None)?;
    shifts_of(&docs, Some(employees))
}

/// The shifts of the rosters `docs` (in the order of the books, so the shift of a later roster
/// wins); with `only`, the shifts of these employees only.
fn shifts_of(docs: &[Document], only: Option<&[Id]>) -> Result<HashMap<(Id, NaiveDate), Shift>> {
    let mut out = HashMap::new();
    let c = ShiftCell::F;
    // saturate: an optional value that was not entered means none (0 / empty), as the form
    // shows it
    let value = |h: Option<Hours>| h.map(Hours::value).unwrap_or_default();
    for d in docs {
        for r in d.rows(T_CELLS) {
            let (Some(e), Some(date)) = (r.read(c.employee)?, r.read(c.date)?) else {
                continue;
            };
            if only.is_some_and(|o| !o.contains(&e.id())) {
                continue;
            }
            out.insert(
                (e.id(), date),
                Shift {
                    start: start_of(r)?,
                    hours: Hours::new(value(r.read(c.hours)?)),
                    night: Hours::new(value(r.read(c.night_hours)?)),
                    evening: Hours::new(value(r.read(c.evening_hours)?)),
                },
            );
        }
    }
    Ok(out)
}

engine::document_kind!(
    pub ShiftRoster = SHIFT_ROSTER
);

impl DocumentType for ShiftRoster {
    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::of(SHIFT_ROSTER, "Графік змінності", "Графіки змінності")
            .number_prefix("ГЗ-")
            .printable()
            .header_of::<ShiftRosterHeader>()
            .tables_of::<ShiftRosterTables>()
            .command(
                DocumentCommand::new(FILL, "Заповнити за циклом графіка")
                    .hint("Зміни працівників підрозділу з цим графіком за циклом (початок циклу — у графіку роботи)")
                    .needs(&[ShiftRosterHeader::F.period.name(), ShiftRosterHeader::F.work_schedule.name()]),
            )
    }

    fn new_draft(
        &self,
        _ctx: &dyn engine::InteractiveReads,
        doc: &mut Document,
        _b: Option<&Document>,
    ) -> Result<()> {
        // The month after the document date (the working period of the client), not after the
        // server's month.
        let p = Period::of(doc.date).next();
        doc.header.write(ShiftRosterHeader::F.period, p);
        Ok(())
    }

    fn fill(&self, ctx: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        let policy = HrPolicy::for_org(ctx, &doc.org, doc.date)?;
        let night = night_window(ctx, doc.date)?;
        let c = ShiftCell::F;
        for row in doc.rows_mut(T_CELLS) {
            row.unset(c.night_hours);
            row.unset(c.evening_hours);
            let (Some(start), Some(hours)) = (start_of(row)?, row.read(c.hours)?) else {
                continue;
            };
            let hours = hours.value();
            row.write(
                c.night_hours,
                Hours::new(night_hours(start, hours, night).normalize()),
            );
            row.write(
                c.evening_hours,
                Hours::new(evening_hours(start, hours, &policy).normalize()),
            );
        }
        Ok(())
    }

    fn post(&self, _ctx: &PostingCtx<'_>, _doc: &Document) -> Result<MovementSet> {
        Ok(MovementSet::new())
    }

    /// The figures of the shift matrix: the hours of an employee and of a day.
    fn matrix_info(
        &self,
        ctx: &dyn engine::BoundedReads,
        doc: &Document,
        table: &str,
    ) -> Result<Option<engine::meta::MatrixInfo>> {
        if table != T_CELLS {
            return Ok(None);
        }
        matrix_info(ctx, doc)
    }

    /// Rest between shifts (ч. 1 ст. 59 КЗпП), the employee's schedule, the date of the roster.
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
        let c = ShiftCell::F;
        let mut by_emp: Shifts = BTreeMap::new();
        for (i, r) in doc.rows(T_CELLS).iter().enumerate() {
            let (Some(e), Some(d), Some(start), Some(h)) = (
                r.read(c.employee)?,
                r.read(c.date)?,
                start_of(r)?,
                r.read(c.hours)?,
            ) else {
                continue;
            };
            by_emp
                .entry(e.id())
                .or_default()
                .push((i, NaiveDateTime::new(d, start), h.value()));
        }
        for shifts in by_emp.values_mut() {
            shifts.sort_by_key(|s| s.1);
            for w in shifts.windows(2) {
                let (_, s0, h0) = w[0];
                let (i1, s1, _) = w[1];
                let end0 = shift_end(s0, Hours::new(h0));
                let rest = rest_hours(end0, s1).value();
                let need = h0
                    * norms::REST_BETWEEN_SHIFTS_MULT
                        .on(ctx, s0.date())?
                        .exact()
                        .decimal();
                if rest < need {
                    out.notice(Notice::on(N::ShiftRestBetween, FieldError::new(
                        format!("{T_CELLS}[{i1}].{}", c.start.name()),
                        format!(
                            "Зміни, рядок {}: відпочинок між змінами {} год — менше подвійної тривалості попередньої зміни ({} год, ч. 1 ст. 59 КЗпП)",
                            i1 + 1,
                            rest.round_dp_with_strategy(2, kernel::ROUNDING).normalize(),
                            need.normalize()
                        ),
                    )));
                }
            }
        }
        weekly_rest_warnings(ctx, &by_emp, out)?;
        if let Some(p) = doc.header.read(ShiftRosterHeader::F.period)?
            && doc.date > p.first_day() - chrono::Months::new(1)
        {
            out.notice(Notice::on(N::ShiftRosterLateNotice, FieldError::new(
                "date",
                format!(
                    "Графік змінності доводять до відома працівників, як правило, не пізніше ніж за місяць до введення: до {} (ст. 58 КЗпП; Типові правила внутрішнього трудового розпорядку, перевірити)",
                    fmt_date(p.first_day() - chrono::Months::new(1))
                ),
            )));
        }
        Ok(())
    }
}

/// The shifts of a roster by employee: (row, start, hours).
type Shifts = BTreeMap<Id, Vec<(usize, NaiveDateTime, Decimal)>>;

/// An employee's shift hours in the month: total, at night and in the evening.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
struct EmployeeHours {
    all: Hours,
    night: Hours,
    evening: Hours,
}

/// The hours of the shifts by employee and by day.
#[derive(Debug, Default, PartialEq)]
struct ShiftSums {
    /// By employee, in the order of the first shift of each.
    employees: Vec<(Id, EmployeeHours)>,
    days: HashMap<NaiveDate, Hours>,
}

/// The sums over the shift rows. A row without an employee or without hours (a draft being typed;
/// the form check reports it) is not a shift; a malformed value is an error of the recalculation.
fn shift_sums(doc: &Document) -> Result<ShiftSums> {
    let c = ShiftCell::F;
    let mut sums = ShiftSums::default();
    for r in doc.rows(T_CELLS) {
        let (Some(emp), Some(all)) = (r.read(c.employee)?, r.read(c.hours)?) else {
            continue;
        };
        let id = emp.id();
        let at = match sums.employees.iter().position(|(e, _)| *e == id) {
            Some(at) => at,
            None => {
                sums.employees.push((id, EmployeeHours::default()));
                sums.employees.len() - 1
            }
        };
        let s = &mut sums.employees[at].1;
        s.all += all;
        if let Some(night) = r.read(c.night_hours)? {
            s.night += night;
        }
        if let Some(evening) = r.read(c.evening_hours)? {
            s.evening += evening;
        }
        if let Some(d) = r.read(c.date)? {
            *sums.days.entry(d).or_default() += all;
        }
    }
    Ok(sums)
}

/// `matrixInfo.cells` of the roster: every employee with their name and the hours of their shifts
/// in the month (night and evening hours are blank if there are none), and every day of the month
/// with the hours of its shifts (blank on a day without one). `None` if there is no month yet.
fn matrix_info(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
) -> Result<Option<engine::meta::MatrixInfo>> {
    let Some(p) = doc.header.read(ShiftRosterHeader::F.period)? else {
        return Ok(None);
    };
    let sums = shift_sums(doc)?;
    let c = ShiftCell::F;
    let t = ShiftRosterEmployeeTotals::F;
    let hours = |h: Hours| Hours::new(h.value().normalize());
    let mut row_info = Vec::new();
    for (
        id,
        EmployeeHours {
            all,
            night,
            evening,
        },
    ) in &sums.employees
    {
        let mut r = Row::new();
        r.write(c.employee, Ref::new(*id));
        // The presentation of the employee, as in `employee$` of the document rows.
        if let Some(emp) = crate::hr::documents::time_sheet::cells::employee_opt(ctx, id)? {
            r.insert(format!("{}$", c.employee.name()), emp.name.into());
        }
        r.write(t.total_hours, hours(*all));
        if !night.is_zero() {
            r.write(t.total_night_hours, hours(*night));
        }
        if !evening.is_zero() {
            r.write(t.total_evening_hours, hours(*evening));
        }
        row_info.push(r);
    }
    let f = ShiftRosterDayInfo::F;
    let col_info = days(p.first_day(), p.last_day())
        .map(|d| {
            let mut r = Row::new();
            r.write(f.date, d);
            if let Some(h) = sums.days.get(&d).filter(|h| !h.is_zero()) {
                r.write(f.day_hours, hours(*h));
            }
            r
        })
        .collect();
    Ok(Some(engine::meta::MatrixInfo { row_info, col_info }))
}

/// The end of a shift that starts at `start` and lasts `hours`.
fn shift_end(start: NaiveDateTime, hours: Hours) -> NaiveDateTime {
    // not-a-norm: technical: 60 minutes in an hour
    let minutes = (hours.value() * dec!(60))
        .round_dp_with_strategy(0, kernel::ROUNDING)
        .to_string()
        .parse::<i64>()
        // saturate: an optional value that was not entered means none (0 / empty), as the form
        // shows it
        .unwrap_or(0);
    start + chrono::Duration::minutes(minutes)
}

/// A week of an employee: the first shift that starts in it (its row) and its rests (start, hours).
type WeekRests = (Option<usize>, Vec<(NaiveDateTime, Hours)>);

/// The hours from `from` to `to`.
fn rest_hours(from: NaiveDateTime, to: NaiveDateTime) -> Hours {
    // not-a-norm: technical: 60 minutes in an hour
    Hours::new(Decimal::from((to - from).num_minutes()) / dec!(60))
}

/// Warns about the weekly uninterrupted rest (ст. 70 КЗпП, `hr.weekly_rest_min_hours`). Under
/// martial law it may be cut to `hr.weekly_rest_min_hours_martial` from the day Закон № 2136-IX
/// came into force (ч. 5 ст. 6), but not for minors from 19.07.2022 (ч. 8 ст. 6,
/// `hr.weekly_rest_martial_minors`). The week is the calendar one, Monday to Sunday. A rest is the
/// time from the end of a shift to the start of the same employee's next shift; it belongs to the
/// week it starts in, and its minimum is that of the day it starts. A week passes if one of its
/// rests reaches its minimum. A week with no closed rest, or in which the employee's last shift of
/// the roster ends (its rest runs past the roster), is not judged, so there is no false warning on
/// the border of two rosters. It is a warning, as for ст. 59.
fn weekly_rest_warnings(
    ctx: &dyn engine::BoundedReads,
    by_emp: &Shifts,
    out: &mut DocChecks,
) -> Result<()> {
    use chrono::Datelike;
    let monday =
        |d: NaiveDate| d - chrono::Days::new(u64::from(d.weekday().num_days_from_monday()));
    let cal = Calendar::load(ctx)?;
    let c = ShiftCell::F;
    for (emp_id, shifts) in by_emp {
        let Some(last) = shifts.last() else {
            continue;
        };
        let open_week = monday(shift_end(last.1, Hours::new(last.2)).date());
        // The week → the first shift that starts in it, and its rests (start, hours).
        let mut weeks: BTreeMap<NaiveDate, WeekRests> = BTreeMap::new();
        for (i, s, _) in shifts {
            let e = weeks.entry(monday(s.date())).or_default();
            if e.0.is_none() {
                e.0 = Some(*i);
            }
        }
        for w in shifts.windows(2) {
            let end0 = shift_end(w[0].1, Hours::new(w[0].2));
            let rest = rest_hours(end0, w[1].1);
            let e = weeks.entry(monday(end0.date())).or_default();
            if e.0.is_none() {
                e.0 = Some(w[1].0);
            }
            e.1.push((end0, rest));
        }
        let mut person: Option<(String, Option<NaiveDate>)> = None;
        for (week, (first, rests)) in weeks {
            if week == open_week || rests.is_empty() {
                continue;
            }
            let person = match &mut person {
                Some(p) => &*p,
                None => {
                    let e = Employee::load(ctx, emp_id)?;
                    let birth = crate::hr::model::person::PersonInfo::of(ctx, &e)?.birth_date;
                    &*person.insert((e.name.clone(), birth))
                }
            };
            // The minimum of each rest is taken on the day it starts.
            let mut judged = Vec::new();
            for (start, hours) in rests {
                let d = start.date();
                let minor = match person.1 {
                    Some(birth) => crate::hr::model::person::younger_than(
                        birth,
                        d,
                        norms::MINOR_AGE.on(ctx, d)?,
                    ),
                    None => false,
                };
                let reduced = if cal.is_martial(d) {
                    norms::WEEKLY_REST_MIN_HOURS_MARTIAL.on(ctx, d)?
                } else {
                    None
                };
                let reduced = match reduced {
                    Some(h) if !minor || norms::WEEKLY_REST_MARTIAL_MINORS.in_force(ctx, d)? => {
                        Some(h)
                    }
                    Some(_) | None => None,
                };
                let (min, norm) = match reduced {
                    Some(h) => (h, "ч. 5 ст. 6 Закону № 2136-IX"),
                    None => (norms::WEEKLY_REST_MIN_HOURS.on(ctx, d)?, "ст. 70 КЗпП"),
                };
                judged.push((hours, min, norm));
            }
            if judged.iter().any(|(h, min, _)| h >= min) {
                continue;
            }
            let Some((hours, min, norm)) = judged.iter().copied().max_by_key(|j| j.0) else {
                continue;
            };
            let Some(i) = first else {
                continue;
            };
            let name = &person.0;
            out.notice(Notice::on(N::ShiftWeeklyRest, FieldError::new(
                format!("{T_CELLS}[{i}].{}", c.start.name()),
                format!(
                    "Тиждень {}–{}, {name}: найдовший безперервний відпочинок {} год — менше {} год ({norm})",
                    week.format("%d.%m"),
                    fmt_date(
                        week + chrono::Days::new(u64::from(
                            chrono::Weekday::Sun.num_days_from_monday()
                        ))
                    ),
                    hours
                        .value()
                        .round_dp_with_strategy(2, kernel::ROUNDING)
                        .normalize(),
                    min.value().normalize()
                ),
            )));
        }
    }
    Ok(())
}

/// `hr.shiftRoster.fill`: shifts by the cycle of the header's schedule for the employees of the
/// division (or the listed ones) employed on the day.
pub fn fill(ctx: &ReadCtx<'_>, doc: &mut Document, only: &[Id]) -> Result<()> {
    let h = ShiftRosterHeader::F;
    let path = |name: &str| format!("doc.header.{name}");
    let missing = |label: &str| format!("Не заповнено поле «{label}»");
    let p = doc
        .header
        .read(h.period)?
        .ok_or_else(|| Error::field(path(h.period.name()), missing(h.period.label())))?;
    let sid = doc
        .header
        .read(h.work_schedule)?
        .ok_or_else(|| {
            Error::field(
                path(h.work_schedule.name()),
                missing(h.work_schedule.label()),
            )
        })?
        .id();
    let schedule = Schedule::load(ctx, &sid)?;
    if schedule.kind != ScheduleKind::Cycle {
        return Err(Error::field(
            path(h.work_schedule.name()),
            format!(
                "Графік «{}» не змінний за циклом: заповнити за циклом можна лише графік виду «Змінний за циклом»",
                schedule.name
            ),
        ));
    }
    let division = doc.header.read(h.division)?.map(|r| r.id());
    let c = ShiftCell::F;
    let cal = Calendar::load(ctx)?;
    let mut rows = Vec::new();
    for emp in Employee::list(ctx, &doc.org)? {
        if emp.employment.is_contractor() {
            continue;
        }
        if !only.is_empty() && !only.contains(&emp.id) {
            continue;
        }
        let tl = Timeline::load(ctx, &doc.org, &emp)?;
        for d in days(p.first_day(), p.last_day()) {
            let Some(terms) = tl.terms_on(d).map(OnDate::into_value) else {
                continue;
            };
            if only.is_empty() {
                if division.is_some() && terms.division != division {
                    continue;
                }
                if terms.schedule != Some(sid) {
                    continue;
                }
            }
            let plan = schedule.day(&cal, d);
            if !plan.is_working() {
                continue;
            }
            let mut r = Row::new();
            r.write(c.employee, Ref::new(emp.id));
            r.write(c.date, d);
            // The hours of the schedule day for the employee's rate, to 0,01 hour.
            r.write(
                c.hours,
                Hours::new(
                    (plan.hours.value() * terms.rate.value())
                        .round_dp_with_strategy(2, kernel::ROUNDING)
                        .normalize(),
                ),
            );
            rows.push(r);
        }
    }
    doc.tables.insert(T_CELLS.into(), rows);
    Ok(())
}

/// The invariants of the shift roster (`engine::typed::DocInvariants`): the date of a shift is in
/// the month, the start is a time, a shift lasts more than 0 and not more than 24 hours, and an
/// employee has one shift a day. The roster is read as a draft; a malformed value is an error of
/// its field and stops the document's own checks.
impl DocInvariants for ShiftRoster {
    type Reading = DocDraft<ShiftRoster>;

    fn check_reads(
        doc: &Self::Reading,
        _ctx: &dyn engine::PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        doc.strict_problems()?;
        let (cells, c) = (ShiftRosterTables::F.cells, ShiftCell::F);
        let p = doc.header.period;
        let mut seen = std::collections::BTreeSet::new();
        for (i, r) in doc.tables.cells.iter().enumerate() {
            if let (Some(p), Some(d)) = (p, r.date)
                && !p.contains(d)
            {
                errors.push(cells.row_error(
                    i,
                    c.date,
                    format!("дата {} поза місяцем {}", fmt_date(d), p.label_ua()),
                ));
            }
            if r.start.as_deref().is_some_and(|s| parse_time(s).is_none()) {
                errors.push(cells.row_error(
                    i,
                    c.start,
                    "час початку у форматі ГГ:ХХ, наприклад 08:00",
                ));
            }
            // A shift lasts more than 0 and not more than 24 hours (a day).
            if let Some(h) = r.hours
                // not-a-norm: technical: 24 hours in a day (the upper bound of a day's hours)
                && (!h.is_positive() || h > Hours::from_int(24))
            {
                errors.push(cells.row_error(
                    i,
                    c.hours,
                    "тривалість зміни — більше 0 і не більше 24 годин",
                ));
            }
            if let (Some(e), Some(d)) = (r.employee, r.date)
                && !seen.insert((e.id(), d))
            {
                errors.push(cells.row_error(
                    i,
                    c.date,
                    format!("у працівника вже є зміна {}", fmt_date(d)),
                ));
            }
        }
        Ok(())
    }
}

/// Registers the document type and its print forms.
pub fn register(m: &mut ModuleBuilder<'_>) {
    m.document(ShiftRoster)
        .place("hr", 62)
        .print(print::shift_roster_print::ShiftRosterPrint)
        .typed::<ShiftRoster>()
        .invariants();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(s: &str) -> NaiveTime {
        parse_time(s).unwrap()
    }

    #[test]
    fn night_and_evening_of_shifts() {
        // 20:00–08:00: night 22:00–06:00 = 8 hours (ст. 54 КЗпП), evening 20:00–22:00 = 2
        assert_eq!(
            night_hours(t("20:00"), dec!(12), (t("22:00"), t("06:00"))),
            dec!(8)
        );
        let p = HrPolicy::from_policy(&AccountingPolicy::default()).unwrap();
        assert_eq!(evening_hours(t("20:00"), dec!(12), &p), dec!(2));
        // 08:00–20:00: no night hours, evening 18:00–20:00 = 2
        assert_eq!(
            night_hours(t("08:00"), dec!(12), (t("22:00"), t("06:00"))),
            dec!(0)
        );
        assert_eq!(evening_hours(t("08:00"), dec!(12), &p), dec!(2));
        // 04:00–12:00: night 04:00–06:00 = 2
        assert_eq!(
            night_hours(t("04:00"), dec!(8), (t("22:00"), t("06:00"))),
            dec!(2)
        );
    }
}
