//! Step 1 of the month: the salary for worked days or hours (the month's working days by the
//! production calendar or the work schedule minus the absences), split at changes of the employment
//! terms, and the amount due for a month under the current personnel data.
//!
//! With recording on (the explanation of the filled values of a payroll,
//! [`crate::payroll::explain::salary`]), the same arithmetic gives the traces of the values the
//! fill sets in a salary row (the worked days and the norm, `payroll.worked_days`; the salary,
//! `payroll.salary_by_days`) and of the month's salary (the recalculation of past months).

use crate::hr::WorkRate;
use kernel::Exact;
use kernel::Hours;
use std::collections::BTreeSet;

use chrono::NaiveDate;
use engine::prelude::*;
use kernel::trace::{Calc, DocRef, Reason, Source, Trace, Unit, Val, Value};
use rust_decimal_macros::dec;

use crate::domain::count::Tally;
use crate::domain::text::fmt_amount;
use crate::hr::Employee;
use crate::hr::{PayBasis, Terms, Timeline, days as each_day};
use crate::payroll::calc::{AccrualRow, Env, PayrollDocs, T_ACCRUALS};
use crate::payroll::documents::payroll_accrual::model::AccrualLine;
use crate::payroll::domain::rules;
use crate::payroll::domain::rules::pay_reasons as why;
use crate::payroll::explain::salary as rule;
use crate::payroll::model::catalogs::accrual_kind::{Method, kind_codes};
use crate::payroll::model::rates;
use crate::payroll::registers::payroll_accruals::AccrualFact;
use engine::typed::{Ref, TypedRow};

/// A builder that records when `on`.
pub(crate) fn calc_of(on: bool) -> Calc {
    if on { Calc::on() } else { Calc::off() }
}

/// The hourly rate of a salaried employee: `salary / norm hours` (ст. 106, 108 КЗпП), unrounded.
/// A span without norm hours — a shift roster of the norm «Сума годин графіка» not posted yet — has
/// no rate: the payroll names the employee and the span instead of taking the salary for the rate
/// of an hour.
pub(crate) fn hourly_of_salary_t(
    c: &mut Calc,
    salary: &Val,
    norm: &Val,
    employee: &str,
    span: &str,
) -> Result<Val> {
    rules::hourly_rate_t(c, salary, norm).ok_or_else(|| {
        Error::business(format!(
            "{employee}: за графіком роботи норма годин за {span} — 0, тому годинної ставки з окладу немає. Проведіть «Графік змінності» за цей період або перевірте графік роботи працівника."
        ))
    })
}

/// Another document as the source of an operand (`Source::Input` when it cannot be read: the
/// source only names where the number came from).
pub(crate) fn doc_source(ctx: &dyn engine::BoundedReads, id: &Id) -> Source {
    match ctx.document(id) {
        Ok(d) => {
            Source::document(DocRef::new(d.id, d.doc_type, d.number, d.date).version(d.version))
        }
        Err(_) => Source::Input,
    }
}

/// The source of a legal norm on a date (`Source::Input` if it is not set: the calculation reads
/// the number itself and reports its own errors).
pub(crate) fn norm_source<T>(
    ctx: &dyn engine::BoundedReads,
    key: engine::norms::Norm<T>,
    date: NaiveDate,
) -> Source {
    crate::payroll::model::norms::source(ctx, key, date)
}

/// The source of an option of the payroll accounting policy in force on `date`: the policy record
/// that sets it, or the default value (`validFrom` empty).
pub(crate) fn policy_source(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    date: NaiveDate,
    option: &str,
) -> Source {
    let section = crate::model::policy::POLICY_KEY;
    // The edition that set the option, not its value (the typed reader of the section reads the
    // value). An option that is not set is the default from its metadata, of no edition.
    let valid_from = ctx
        .policy_record(org, date)
        // saturate: the source of a trace (an explanation, not a value): what cannot be read names no source
        .ok()
        .and_then(|p| p.set_from::<crate::model::policy::PayrollPolicy>(option));
    Source::policy(section, option, valid_from)
}

/// Where the terms of a part of the month come from: the HR order that set them, or the card.
fn terms_source(env: &Env<'_>, emp: &Employee, order: Option<Id>, field: &str) -> Source {
    match order {
        Some(id) => doc_source(env.ctx, &id),
        None => Source::catalog(crate::hr::EMPLOYEE, emp.id, field),
    }
}

/// The traces of the values the fill sets in one accrual row: `(field, trace)`.
pub type RowTraces = Vec<(&'static str, Trace)>;

/// The salary of a month on the schedule in force on a day ([`month_salary`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct MonthSalary {
    /// The salary the month is paid by.
    pub amount: Amount,
    /// The salary of the terms and the weekly hours (of the schedule, normal) it grew by; `None`
    /// when it is the salary of the terms.
    longer: Option<(Amount, Hours, Hours)>,
}

impl MonthSalary {
    /// The operand of the salary: `source` is that of the terms.
    pub fn operand(self, c: &mut Calc, source: impl FnOnce() -> Source) -> Val {
        let v = c.amount("salary", self.amount, source);
        match self.longer {
            None => v,
            Some((salary, weekly, normal)) => c.because(v, || {
                Reason::new(why::LONGER_WEEK)
                    .param("salary", Value::money(salary))
                    .param("weekly", Value::hours(weekly.value()))
                    .param("normal", Value::hours(normal.value()))
            }),
        }
    }

    /// The salary in the note of a row.
    pub fn text(self) -> String {
        match self.longer {
            None => fmt_amount(self.amount),
            Some((salary, weekly, normal)) => format!(
                "{} × {} / {} год (ч. 7 ст. 6 Закону № 2136-IX)",
                fmt_amount(salary),
                weekly.value().normalize(),
                normal.value().normalize()
            ),
        }
    }
}

/// Whether [`month_salary`] raises the salary of the employee on `d` for a week longer than the
/// normal one.
pub(crate) fn raised_for_longer_week(
    env: &Env<'_>,
    emp: &Employee,
    tl: &Timeline,
    d: NaiveDate,
) -> Result<bool> {
    let terms = crate::print::common::terms_on(tl, emp, d);
    Ok(!tl.dims_on(emp, d).into_value().pay_basis.is_hourly()
        && terms.salary.is_positive()
        && month_salary(env, emp, tl, d, terms.salary)?
            .longer
            .is_some())
}

/// The salary of the terms, `salary`, for a month on the schedule in force on `d`. For workers at
/// critical infrastructure objects whose normal week is longer than the normal working time,
/// «оплата праці здійснюється у розмірі, збільшеному пропорційно до збільшення норми праці» (ч. 7
/// ст. 6 Закону № 2136-IX): `salary × weekly / 40`, while martial law is in force. That part and
/// the scope of critical infrastructure came with the same Закон № 2352-IX, so the dated norm of
/// the scope says since when. A tariff per hour already pays the longer week by its hours.
pub(crate) fn month_salary(
    env: &Env<'_>,
    emp: &Employee,
    tl: &Timeline,
    d: NaiveDate,
    salary: Amount,
) -> Result<MonthSalary> {
    let plain = MonthSalary {
        amount: salary,
        longer: None,
    };
    let sch = env.schedules(&emp.id)?;
    let s = sch.of(emp, tl, d);
    if !s.critical_infrastructure || s.salary_covers_week || !env.cal.is_martial(d) {
        return Ok(plain);
    }
    let normal = sch.week_normal(d)?;
    if s.weekly_hours <= normal || !crate::hr::critical_infrastructure_week(env.ctx, d)? {
        return Ok(plain);
    }
    // A month closed by an earlier release keeps its salary: its recalculation raises nothing.
    if env
        .longer_week_fixed_through()?
        .is_some_and(|last| d <= last)
    {
        return Ok(plain);
    }
    Ok(MonthSalary {
        amount: Amount::new(salary.decimal() * s.weekly_hours.value() / normal.value()),
        longer: Some((salary, s.weekly_hours, normal)),
    })
}

/// What the trace of a salary part keeps for the minimum wage top-up of its month ([`month_due`]):
/// the operands of the working time share and of the hours.
#[derive(Debug, Clone)]
pub(crate) struct PartTrace {
    pub rate: WorkRate,
    /// The HR order of the terms (`None` if they come from the card).
    pub order: Option<Id>,
    pub worked: u32,
    /// The trace of the worked days (`payroll.worked_days`; with the recording on).
    pub days: Option<Trace>,
    /// The norm for the working time share (at least 1 day on a schedule).
    pub share_norm: u32,
    /// Hours of an hourly row and their trace.
    pub hours: Option<(Decimal, Option<Trace>)>,
}

/// Salary of a month (or of a part of it) for an employee.
#[derive(Debug, Clone, Default)]
pub(crate) struct SalaryCalc {
    pub rows: Vec<AccrualRow>,
    pub total: Amount,
    pub share: Exact,
    pub worked: u32,
    pub norm: u32,
    pub last_salary: Amount,
    /// With recording on, the traces of the filled values of each row (`days`, `normDays`, `base`,
    /// `hours`), in the order of `rows`.
    pub traces: Vec<RowTraces>,
    /// The parts of `rows` for the top-up of the month ([`month_due`]): the share of the working
    /// time and the hours (their traces with the recording on).
    pub parts: Vec<PartTrace>,
    /// With the recording on: the trace of `total` (`payroll.salary_by_days`).
    pub total_trace: Option<Trace>,
}

pub(crate) fn salary_calc(
    env: &Env<'_>,
    salary_kind: Id,
    emp: &Employee,
    tl: &Timeline,
    p: Period,
) -> Result<SalaryCalc> {
    salary_calc_t(env, salary_kind, emp, tl, p, false)
}

/// [`salary_calc`] with the traces when `on`.
pub(crate) fn salary_calc_t(
    env: &Env<'_>,
    salary_kind: Id,
    emp: &Employee,
    tl: &Timeline,
    p: Period,
    on: bool,
) -> Result<SalaryCalc> {
    salary_in_range(
        env,
        salary_kind,
        emp,
        tl,
        p,
        (p.first_day(), p.last_day()),
        super::late_idle::salary_days(env, emp, tl, p)?,
        on,
    )
}

/// An employee's posted timesheet for month `p` as a source (the last one that names the employee),
/// else `Source::Input`. A damaged employee value in a timesheet row or cell is an error that names
/// its field, not a source «as entered».
fn timesheet_source(env: &Env<'_>, emp: &Id, p: Period) -> Result<Source> {
    if let Some(id) = env.sheet_hours(emp, p)?.and_then(|s| s.doc) {
        return Ok(doc_source(env.ctx, &id));
    }
    let doc = crate::hr::TIMESHEET_DOC;
    if env.ctx.app().document_meta(doc).is_none() {
        return Ok(Source::Input);
    }
    // Reads the month's timesheets by the index of accounting months.
    let docs = crate::queries::page::posted_of_months(env.ctx, &env.org, &[doc], p, p)?;
    for d in docs.iter().rev() {
        if timesheet_names(d, emp)? {
            return Ok(Source::document(
                DocRef::new(d.id, d.doc_type.clone(), d.number.clone(), d.date).version(d.version),
            ));
        }
    }
    Ok(Source::Input)
}

/// Whether a timesheet names the employee: a cell of v2 or a row of the employees.
fn timesheet_names(d: &Document, emp: &Id) -> Result<bool> {
    use crate::hr::{T_TIMESHEET_CELLS, T_TIMESHEET_ROWS, TimesheetCell, TimesheetRow};
    for c in d.rows(T_TIMESHEET_CELLS) {
        if c.read(TimesheetCell::F.employee)?.map(|e| e.id()) == Some(*emp) {
            return Ok(true);
        }
    }
    for r in d.rows(T_TIMESHEET_ROWS) {
        if r.read(TimesheetRow::F.employee)?.map(|e| e.id()) == Some(*emp) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The worked days of the parts of a month while they are computed: `days − absences` by part, then
/// the days the timesheet did not count are taken off the parts from the end of the month.
struct DaysOfParts {
    calcs: Vec<Calc>,
    worked: Vec<Val>,
}

/// How the timesheet of the month was used for the salary days ([`DaysOfParts::cut`]). The note of
/// the salary row says so (a row that paid calendar days is not marked «(за табелем)»).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SheetDays {
    /// No timesheet of the month.
    None,
    /// The days of the timesheet: as many as the calendar (the schedule) or fewer.
    Used,
    /// The timesheet has more worked days than the calendar (the schedule): the salary pays the
    /// days of the norm.
    Above {
        timesheet: u32,
        calendar: u32,
        summarized: bool,
    },
}

impl SheetDays {
    /// The end of the note of a salary row.
    fn note(self) -> String {
        match self {
            SheetDays::None => String::new(),
            SheetDays::Used => " (за табелем)".to_string(),
            SheetDays::Above {
                timesheet,
                calendar,
                summarized: true,
            } => format!(
                " (за табелем {timesheet} дн., за нормою {calendar} — години понад норму оплачуються наприкінці облікового періоду як надурочні, ст. 106 КЗпП)"
            ),
            SheetDays::Above {
                timesheet,
                calendar,
                summarized: false,
            } => format!(
                " (за табелем {timesheet} дн., за нормою {calendar} — дні понад норму окладом не оплачуються; робота у вихідний день — окремим рядком, ст. 72 КЗпП)"
            ),
        }
    }
}

impl DaysOfParts {
    /// Applies the timesheet days (`target` worked days of the whole month): the excess over the
    /// target is taken off the parts from the end. More days in the timesheet than in the calendar
    /// change nothing, because the salary pays the norm; the trace of the last part says why
    /// ([`SheetDays::Above`]).
    fn cut(
        &mut self,
        env: &Env<'_>,
        emp: &Id,
        p: Period,
        target: Option<u32>,
        summarized: bool,
    ) -> Result<SheetDays> {
        let Some(target) = target else {
            return Ok(SheetDays::None);
        };
        let available: u32 = self.worked.iter().map(day_count).sum();
        if target > available {
            if let Some(c) = self.calcs.last_mut() {
                let code = if summarized {
                    why::TIMESHEET_DAYS_ABOVE_SUMMARIZED
                } else {
                    why::TIMESHEET_DAYS_ABOVE
                };
                c.note(|| {
                    Reason::new(code)
                        .param("timesheet", Value::days(i64::from(target)))
                        .param("calendar", Value::days(i64::from(available)))
                });
            }
            return Ok(SheetDays::Above {
                timesheet: target,
                calendar: available,
                summarized,
            });
        }
        let mut excess = available.saturating_sub(target);
        let mut src: Option<Source> = None;
        for (c, w) in self.calcs.iter_mut().zip(self.worked.iter_mut()).rev() {
            let take = excess.min(day_count(w));
            excess -= take;
            if take == 0 {
                continue;
            }
            let source = match &src {
                Some(s) => s.clone(),
                None => {
                    let s = if c.is_on() {
                        timesheet_source(env, emp, p)?
                    } else {
                        Source::Input
                    };
                    src = Some(s.clone());
                    s
                }
            };
            let cut = c.days("timesheetCut", i64::from(take), || source);
            let v = c.sub(w, &cut);
            *w = c.because(v, || {
                Reason::new(why::TIMESHEET_DAYS)
                    .param("timesheet", Value::days(i64::from(target)))
                    .param("calendar", Value::days(i64::from(available)))
            });
        }
        Ok(SheetDays::Used)
    }
}

/// The whole number of days of a value.
fn day_count(v: &Val) -> u32 {
    // saturate: a count of days, non-negative by construction, fits the type
    rust_decimal::prelude::ToPrimitive::to_u32(&v.decimal()).unwrap_or(0)
}

/// The worked days in `from..=to`: `days` working days (of the calendar or of the schedule) minus
/// the working days of the absences, one operand per absence document (a day covered by two
/// overlapping absences is subtracted once).
fn worked_days_t(
    env: &Env<'_>,
    c: &mut Calc,
    emp: &Employee,
    from: NaiveDate,
    to: NaiveDate,
    working: u32,
    is_working: impl Fn(NaiveDate) -> bool,
) -> Result<Val> {
    let mut w = c.days("workingDays", i64::from(working), || {
        Source::calendar(from, to)
    });
    let mut counted: BTreeSet<NaiveDate> = BTreeSet::new();
    for a in env.salary_absences(&emp.id)? {
        let mut n = 0i64;
        for d in each_day(a.from.max(from), a.to.min(to)) {
            if is_working(d) && counted.insert(d) {
                n += 1;
            }
        }
        if n == 0 {
            continue;
        }
        let on = c.is_on();
        let absent = c.days("absentDays", n, || {
            if on {
                doc_source(env.ctx, &a.doc)
            } else {
                Source::Input
            }
        });
        w = c.sub(&w, &absent);
    }
    Ok(w)
}

/// Salary for the working days of `range` (within month `p`), by segments with constant terms:
/// working days of the production calendar minus absences. A timesheet for the month (`sheet`,
/// worked days of the whole month) replaces the calendar: days not worked according to the
/// timesheet are taken off the segments from the end of the month.
#[expect(
    clippy::too_many_arguments,
    reason = "the separate inputs of one step, grouping them is a separate refactor"
)]
pub(crate) fn salary_in_range(
    env: &Env<'_>,
    salary_kind: Id,
    emp: &Employee,
    tl: &Timeline,
    p: Period,
    range: (NaiveDate, NaiveDate),
    sheet: Option<u32>,
    on: bool,
) -> Result<SalaryCalc> {
    let sch = env.schedules(&emp.id)?;
    // The pay system from the terms on the first day (no order changes it yet).
    let basis = tl.dims_on(emp, range.0).into_value().pay_basis;
    if basis.is_hourly() || !sch.is_default_five_day(emp, tl, range.0, range.1) {
        return salary_by_schedule(env, salary_kind, emp, tl, p, range, sheet, on);
    }
    let norm = env.cal.month_norm(p);
    let mut out = SalaryCalc {
        norm,
        ..Default::default()
    };
    let parts: Vec<(NaiveDate, NaiveDate, Terms, Option<Id>)> = tl.clip_sourced(range.0, range.1);
    let mut days = DaysOfParts {
        calcs: Vec::new(),
        worked: Vec::new(),
    };
    for (from, to, _, _) in &parts {
        let mut c = calc_of(on);
        let working = env.cal.working_days(*from, *to);
        let w = worked_days_t(env, &mut c, emp, *from, *to, working, |d| {
            env.cal.is_working_day(d)
        })?;
        days.calcs.push(c);
        days.worked.push(w);
    }
    let summarized = sch.of(emp, tl, range.1).summarized;
    let sheet_days = days.cut(env, &emp.id, p, sheet, summarized)?;
    let mut tc = calc_of(on);
    let mut pays = Vec::new();
    for ((from, to, terms, order), (dc, w)) in parts
        .into_iter()
        .zip(days.calcs.into_iter().zip(days.worked))
    {
        let worked = day_count(&w);
        out.last_salary = terms.salary;
        if worked == 0 || !terms.salary.is_positive() {
            continue;
        }
        let days_trace = dc.finish(rule::WORKED_DAYS, &w);
        let month = (p.first_day(), p.last_day());
        let (salary, rate, d, n) = (
            tc.amount("salary", terms.salary, || {
                terms_source(env, emp, order, "salary")
            }),
            tc.coef("workRate", terms.rate.value(), || {
                terms_source(env, emp, order, "workRate")
            }),
            tc.child("days", days_trace.clone(), Value::days(i64::from(worked))),
            tc.days("normDays", i64::from(norm), || {
                Source::calendar(month.0, month.1)
            }),
        );
        let pay = rules::salary_for_days_t(&mut tc, &salary, &rate, &d, &n);
        let amount = pay.amount();
        let mut row = AccrualRow::new(emp.reference(), Ref::new(salary_kind), p, amount);
        row.from = Some(from);
        row.to = Some(to);
        row.days = i64::from(worked);
        row.norm_days = Some(norm);
        row.work_rate = Some(terms.rate);
        row.base = Some(terms.salary);
        row.note = format!(
            "Оклад {} × ставка {} × {worked} / {norm} роб. дн.{}",
            fmt_amount(terms.salary),
            terms.rate.value().normalize(),
            sheet_days.note()
        );
        if on {
            out.traces.push(filled_traces(
                env,
                emp,
                order,
                (
                    &terms,
                    MonthSalary {
                        amount: terms.salary,
                        longer: None,
                    },
                ),
                PayBasis::Monthly,
                days_trace.clone(),
                norm_trace(norm, month, None),
                None,
            ));
        }
        out.parts.push(PartTrace {
            rate: terms.rate,
            order,
            worked,
            days: days_trace,
            share_norm: norm,
            hours: None,
        });
        out.total += amount;
        out.share += Exact::new(rules::time_share(
            terms.rate.value(),
            i64::from(worked),
            i64::from(norm),
        ));
        out.worked += worked;
        out.rows.push(row);
        pays.push(pay);
    }
    out.total_trace = finish_total(tc, &pays);
    Ok(out)
}

/// The trace of the parts' salary (`payroll.salary_by_days`): the sum of their pay.
fn finish_total(mut tc: Calc, pays: &[Val]) -> Option<Trace> {
    if !tc.is_on() || pays.is_empty() {
        return None;
    }
    let total = if pays.len() == 1 {
        pays[0].clone()
    } else {
        tc.sum(pays)
    };
    tc.finish(rule::SALARY_BY_DAYS, &total)
}

/// The trace of the norm of working days of a month: the working days of the production calendar or
/// of the schedule (`schedule` is the reason for the schedule).
fn norm_trace(norm: u32, month: (NaiveDate, NaiveDate), schedule: Option<Reason>) -> Option<Trace> {
    let mut c = Calc::on();
    let n = c.days(
        "workingDays",
        i64::from(norm),
        Source::calendar(month.0, month.1),
    );
    let n = match schedule {
        Some(r) => c.because(n, r),
        None => n,
    };
    c.finish(rule::WORKED_DAYS, &n)
}

/// The traces of the filled values of a salary row: `days`, `normDays`, `base`, `workRate` (the
/// terms from the order or the card) and, for an hourly row, `hours`.
#[expect(
    clippy::too_many_arguments,
    reason = "the separate traces of one row, as the fill writes them"
)]
fn filled_traces(
    env: &Env<'_>,
    emp: &Employee,
    order: Option<Id>,
    (terms, month): (&Terms, MonthSalary),
    basis: PayBasis,
    days: Option<Trace>,
    norm: Option<Trace>,
    hours: Option<Trace>,
) -> RowTraces {
    let mut c = Calc::on();
    let salary = match basis {
        PayBasis::Hourly => c.amount(
            "tariff",
            terms.salary,
            terms_source(env, emp, order, "salary"),
        ),
        PayBasis::Monthly => month.operand(&mut c, || terms_source(env, emp, order, "salary")),
    };
    let base = c.finish(rule::SALARY_BY_DAYS, &salary);
    let mut c = Calc::on();
    let rate = c.coef(
        "workRate",
        terms.rate.value(),
        terms_source(env, emp, order, "workRate"),
    );
    let work_rate = c.finish(rule::SALARY_BY_DAYS, &rate);
    [
        ("days", days),
        ("normDays", norm),
        ("base", base),
        ("workRate", work_rate),
        ("hours", hours),
    ]
    .into_iter()
    .filter_map(|(f, t)| t.map(|t| (f, t)))
    .collect()
}

/// Salary of an employee on a schedule other than the five-day 40-hour week, or paid by the hour.
/// It uses the working days of the schedule (`Schedules::day`) instead of the production calendar,
/// and the norm of the month by the schedule. An hourly employee gets the hours (from the v2
/// timesheet, else from the schedule) × the tariff of the terms.
#[expect(
    clippy::too_many_arguments,
    reason = "the separate inputs of one step, grouping them is a separate refactor"
)]
fn salary_by_schedule(
    env: &Env<'_>,
    salary_kind: Id,
    emp: &Employee,
    tl: &Timeline,
    p: Period,
    range: (NaiveDate, NaiveDate),
    sheet: Option<u32>,
    on: bool,
) -> Result<SalaryCalc> {
    let sch = env.schedules(&emp.id)?;
    let sheet_hours = super::late_idle::salary_hours(env, emp, tl, p)?;
    let sheet_hours = sheet_hours.as_ref();
    let absences = env.salary_absences(&emp.id)?;
    let absent = |d: NaiveDate| absences.iter().any(|a| a.from <= d && d <= a.to);
    struct Part {
        from: NaiveDate,
        to: NaiveDate,
        terms: Terms,
        order: Option<Id>,
        basis: PayBasis,
        hours: Decimal,
        /// For an hourly part, the days of the timesheet that have hours (the days of its row come
        /// from the same cells as its hours); `None` means the days of the schedule.
        sheet_days: Option<u32>,
        norm: u32,
    }
    let mut parts: Vec<Part> = Vec::new();
    let mut days = DaysOfParts {
        calcs: Vec::new(),
        worked: Vec::new(),
    };
    for (from, to, terms, order) in tl.clip_sourced(range.0, range.1) {
        let mut working = 0u32;
        let mut hours = Decimal::ZERO;
        for d in each_day(from, to) {
            let plan = sch.day(&env.cal, emp, tl, d);
            if plan.is_working() {
                working += 1;
                if !absent(d) {
                    hours += plan.hours.value() * terms.rate.value();
                }
            }
        }
        let basis = tl.dims_on(emp, from).into_value().pay_basis;
        let mut sheet_days = None;
        if let Some(sh) = sheet_hours {
            hours = sh.worked_by_date.range(from..=to).map(|(_, h)| *h).sum();
            if basis.is_hourly() {
                let mut n = 0u32;
                for (_, h) in sh.worked_by_date.range(from..=to) {
                    if h.is_sign_positive() && !h.is_zero() {
                        n += 1;
                    }
                }
                sheet_days = Some(n);
            }
        }
        let mut c = calc_of(on);
        let w = worked_days_t(env, &mut c, emp, from, to, working, |d| {
            sch.day(&env.cal, emp, tl, d).is_working()
        })?;
        let w = c.because(w, why::BY_SCHEDULE);
        days.calcs.push(c);
        days.worked.push(w);
        let norm = schedule_norm_days(env, emp, tl, p, from)?;
        parts.push(Part {
            from,
            to,
            terms,
            order,
            basis,
            hours: hours.round_dp_with_strategy(2, kernel::ROUNDING),
            sheet_days,
            norm,
        });
    }
    let summarized = sch.of(emp, tl, range.1).summarized;
    let sheet_days = days.cut(env, &emp.id, p, sheet, summarized)?;
    let mut out = SalaryCalc::default();
    let mut tc = calc_of(on);
    let mut pays = Vec::new();
    for (part, (dc, w)) in parts
        .into_iter()
        .zip(days.calcs.into_iter().zip(days.worked))
    {
        let Part {
            from,
            to,
            terms,
            order,
            basis,
            hours,
            sheet_days: hourly_days,
            norm,
        } = part;
        let worked = hourly_days.unwrap_or_else(|| day_count(&w));
        let month = if basis.is_hourly() {
            MonthSalary {
                amount: terms.salary,
                longer: None,
            }
        } else {
            month_salary(env, emp, tl, from, terms.salary)?
        };
        out.last_salary = month.amount;
        out.norm = norm;
        if !terms.salary.is_positive() {
            continue;
        }
        let schedule = sch.of(emp, tl, from).name.clone();
        let hours_trace = || -> Result<_> {
            let source = if sheet_hours.is_some() {
                timesheet_source(env, &emp.id, p)?
            } else {
                Source::calendar(from, to)
            };
            let mut hc = Calc::on();
            let h = hc.operand("hours", hours, Unit::Hours, || source);
            let h = hc.because(
                h,
                if sheet_hours.is_some() {
                    why::TIMESHEET_HOURS
                } else {
                    why::BY_SCHEDULE
                },
            );
            Ok(hc.finish(rule::WORKED_DAYS, &h))
        };
        let days_trace = dc.finish(rule::WORKED_DAYS, &w);
        let (pay, note, hours_t) = if basis.is_hourly() {
            if hours <= Decimal::ZERO {
                continue;
            }
            let ht = if on { hours_trace()? } else { None };
            let tariff = tc.amount("tariff", terms.salary, || {
                terms_source(env, emp, order, "salary")
            });
            let h = tc.child("hours", ht.clone(), Value::hours(hours));
            (
                rules::hourly_pay_t(&mut tc, &tariff, &h),
                format!(
                    "Погодинна оплата: {} год × {} грн{}",
                    hours.normalize(),
                    fmt_amount(terms.salary),
                    if sheet_hours.is_some() {
                        " (за табелем)"
                    } else {
                        ""
                    }
                ),
                ht,
            )
        } else {
            if worked == 0 {
                continue;
            }
            let salary = month.operand(&mut tc, || terms_source(env, emp, order, "salary"));
            let rate = tc.coef("workRate", terms.rate.value(), || {
                terms_source(env, emp, order, "workRate")
            });
            let d = tc.child("days", days_trace.clone(), Value::days(i64::from(worked)));
            let n = tc.days("normDays", i64::from(norm), || {
                Source::calendar(p.first_day(), p.last_day())
            });
            (
                rules::salary_for_days_t(&mut tc, &salary, &rate, &d, &n),
                format!(
                    "Оклад {} × ставка {} × {worked} / {norm} роб. дн. за графіком «{}»{}",
                    month.text(),
                    terms.rate.value().normalize(),
                    schedule,
                    sheet_days.note()
                ),
                None,
            )
        };
        let amount = pay.amount();
        let mut row = AccrualRow::new(emp.reference(), Ref::new(salary_kind), p, amount);
        row.from = Some(from);
        row.to = Some(to);
        row.days = i64::from(worked);
        row.norm_days = Some(norm);
        row.work_rate = Some(terms.rate);
        row.base = Some(month.amount);
        if basis.is_hourly() {
            row.hours = Some(Hours::new(hours));
        }
        row.note = note;
        if on {
            let schedule_reason = Reason::new(why::BY_SCHEDULE);
            out.traces.push(filled_traces(
                env,
                emp,
                order,
                (&terms, month),
                basis,
                days_trace.clone(),
                norm_trace(norm, (p.first_day(), p.last_day()), Some(schedule_reason)),
                hours_t.clone(),
            ));
        }
        out.parts.push(PartTrace {
            rate: terms.rate,
            order,
            worked,
            days: days_trace,
            share_norm: norm.max(1),
            hours: basis.is_hourly().then_some((hours, hours_t)),
        });
        out.total += amount;
        out.share += Exact::new(rules::time_share(
            terms.rate.value(),
            i64::from(worked),
            i64::from(norm.max(1)),
        ));
        out.worked += worked;
        out.rows.push(row);
        pays.push(pay);
    }
    out.total_trace = finish_total(tc, &pays);
    Ok(out)
}

/// The norm of working days of month `p` by the schedule of the segment starting on `from` (full
/// rate, all days).
fn schedule_norm_days(
    env: &Env<'_>,
    emp: &Employee,
    tl: &Timeline,
    p: Period,
    from: NaiveDate,
) -> Result<u32> {
    let sch = env.schedules(&emp.id)?;
    let s = sch.of(emp, tl, from);
    Ok(if s.kind == crate::hr::ScheduleKind::Roster {
        sch.norm(&env.cal, emp, tl, p.first_day(), p.last_day())
            .days
    } else {
        s.norm(&env.cal, p.first_day(), p.last_day(), Decimal::ONE)
            .days
    })
}

/// The pay for the days `from..=to` (within month `p`) under the employment terms, as the salary
/// pays them when they are worked: salary × rate × working days / norm of the month (by the
/// production calendar or the schedule), or tariff × scheduled hours for an hourly employee. КЗпП
/// ч. 5 ст. 121: work on a business trip is paid «відповідно до умов, визначених трудовим або
/// колективним договором», not below the average earnings.
pub(crate) fn contract_pay(
    env: &Env<'_>,
    emp: &Employee,
    tl: &Timeline,
    p: Period,
    from: NaiveDate,
    to: NaiveDate,
) -> Result<Amount> {
    let sch = env.schedules(&emp.id)?;
    let five_day = !tl.dims_on(emp, from).into_value().pay_basis.is_hourly()
        && sch.is_default_five_day(emp, tl, from, to);
    let mut total = Amount::ZERO;
    for (f, t, terms) in tl.clip(from, to) {
        if !terms.salary.is_positive() {
            continue;
        }
        if five_day {
            let worked = env.cal.working_days(f, t);
            total += rules::salary_for_days(
                terms.salary,
                terms.rate.value(),
                worked,
                env.cal.month_norm(p),
            );
            continue;
        }
        let mut worked = 0u32;
        let mut hours = Decimal::ZERO;
        for d in each_day(f, t) {
            let plan = sch.day(&env.cal, emp, tl, d);
            if plan.is_working() {
                worked += 1;
                hours += plan.hours.value() * terms.rate.value();
            }
        }
        total += if tl.dims_on(emp, f).into_value().pay_basis.is_hourly() {
            Amount::new(terms.salary.decimal() * hours.round_dp_with_strategy(2, kernel::ROUNDING))
        } else {
            let norm = schedule_norm_days(env, emp, tl, p, f)?;
            let salary = month_salary(env, emp, tl, f, terms.salary)?.amount;
            rules::salary_for_days(salary, terms.rate.value(), worked, norm)
        };
    }
    Ok(total)
}

/// The share of full working time for the days `from..=to` (within month `p`) when they are paid by
/// [`contract_pay`]: rate × working days / norm of the month, counted as the salary counts its
/// worked days (the production calendar or the schedule), so it is the share a salary row for those
/// days would have. Days of a business trip paid under the terms of the contract count as worked
/// time in the indexation share: ч. 5 ст. 121 КЗпП calls their pay «оплата праці за виконану
/// роботу», Порядок № 1078 п. 2 абз. 4 indexes it, and п. 4 абз. 6 reduces the indexation only
/// «пропорційно відпрацьованому … часу».
pub(crate) fn contract_share(
    env: &Env<'_>,
    emp: &Employee,
    tl: &Timeline,
    p: Period,
    from: NaiveDate,
    to: NaiveDate,
) -> Result<Decimal> {
    let sch = env.schedules(&emp.id)?;
    let five_day = !tl.dims_on(emp, from).into_value().pay_basis.is_hourly()
        && sch.is_default_five_day(emp, tl, from, to);
    let mut share = Decimal::ZERO;
    for (f, t, terms) in tl.clip(from, to) {
        if !terms.salary.is_positive() {
            continue;
        }
        let (worked, norm) = if five_day {
            (env.cal.working_days(f, t), env.cal.month_norm(p))
        } else {
            let worked = each_day(f, t)
                .filter(|d| sch.day(&env.cal, emp, tl, *d).is_working())
                .day_count();
            (worked, schedule_norm_days(env, emp, tl, p, f)?)
        };
        share += rules::time_share(terms.rate.value(), i64::from(worked), i64::from(norm));
    }
    Ok(share)
}

/// Salary and minimum wage top-up due for a month under the current personnel data, and what
/// posted payroll documents accrued for it (salary, top-up and recalculations).
#[derive(Debug, Clone, PartialEq)]
pub struct MonthDue {
    pub salary: Amount,
    pub topup: Amount,
    pub accrued: Amount,
    pub worked: u32,
    pub norm: u32,
    pub last_salary: Amount,
    /// The employee has salary rows due for the month.
    pub has_salary: bool,
    /// With the recording on: the traces of `salary` (`payroll.salary_by_days`) and of `topup`
    /// (`payroll.min_wage_topup`, when there is one).
    pub salary_trace: Option<Trace>,
    pub topup_trace: Option<Trace>,
    /// The documents whose accruals make up `accrued`.
    pub accrued_by: Vec<Id>,
}

impl MonthDue {
    pub fn due(&self) -> Amount {
        self.salary + self.topup
    }
}

pub fn month_due(
    env: &Env<'_>,
    emp: &Employee,
    tl: &Timeline,
    a: Period,
    facts: &[AccrualFact],
    docs: &PayrollDocs,
) -> Result<MonthDue> {
    month_due_t(env, emp, tl, a, (facts, docs), Amount::ZERO, false)
}

/// [`month_due`] with the traces of the salary and the top-up when `on`.
pub(crate) fn month_due_t(
    env: &Env<'_>,
    emp: &Employee,
    tl: &Timeline,
    a: Period,
    (facts, docs): (&[AccrualFact], &PayrollDocs),
    pending: Amount,
    on: bool,
) -> Result<MonthDue> {
    let salary_kind = env.kinds.by_code(kind_codes::SALARY)?;
    let mut accrued = Amount::ZERO;
    // The rows of the document being filled for this month compared with the minimum wage
    // ([`super::retro::retro_rows`]).
    let mut compared_other = pending;
    let mut accrued_by: Vec<Id> = Vec::new();
    for f in facts
        .iter()
        .filter(|f| f.action == a && docs.ids.contains(&f.recorder))
    {
        let Some(k) = env.kinds.get(&f.kind) else {
            continue;
        };
        match k.method {
            Method::Salary | Method::Topup | Method::Retro | Method::AdvanceOffset => {
                accrued += f.amount;
                if !accrued_by.contains(&f.recorder) {
                    accrued_by.push(f.recorder);
                }
            }
            Method::Vacation
            | Method::SickEmployer
            | Method::SickPfu
            | Method::Compensation
            | Method::Benefit
            | Method::Indexation
            | Method::Maternity
            | Method::Gph
            | Method::Overtime
            | Method::Night
            | Method::Evening
            | Method::Weekend
            | Method::Allowance
            | Method::AverageOther
            | Method::Severance
            | Method::Idle
            | Method::Manual
            | Method::DelayCompensation
            | Method::ForcedAbsence
            | Method::LowerPaidDifference => {
                if k.min_wage_compare {
                    compared_other += f.amount;
                }
            }
        }
    }
    let calc = salary_calc_t(env, salary_kind.id, emp, tl, a, on)?;
    let mut c = calc_of(on);
    let other = c.amount("otherCompared", compared_other, || {
        Source::register(crate::payroll::registers::payroll_accruals::ACCRUALS)
            .filter("employee", emp.id)
            .filter("actionPeriod", a)
    });
    let compared = if salary_kind.min_wage_compare {
        let s = c.child("salary", calc.total_trace.clone(), Value::money(calc.total));
        if compared_other.is_zero() {
            s
        } else {
            c.add(&other, &s)
        }
    } else {
        other
    };
    let hours = hourly_hours(&calc.rows);
    let month = (a.first_day(), a.last_day());
    let topup = if let Some(h) = hours {
        let mw = c.amount(
            "minWageHourly",
            rates::min_wage_hourly(env.ctx, a.first_day())?,
            || {
                norm_source(
                    env.ctx,
                    crate::payroll::model::norms::MIN_WAGE_HOURLY,
                    a.first_day(),
                )
            },
        );
        let items: Vec<Val> = calc
            .parts
            .iter()
            .filter_map(|p| p.hours.clone())
            .map(|(v, t)| c.child("hours", t, Value::hours(v)))
            .collect();
        let units = sum_of(&mut c, &items);
        debug_assert_eq!(units.decimal(), h);
        let t = rules::min_wage_topup_t(&mut c, &mw, &units, &compared);
        c.because(t, why::TOPUP_HOURLY)
    } else if calc.share.is_zero() {
        rules::taxes::zero_t(&mut c)
    } else {
        let mw = c.amount("minWage", rates::min_wage(env.ctx, a.first_day())?, || {
            norm_source(env.ctx, engine::norms::keys::MIN_WAGE, a.first_day())
        });
        let share = share_t(&mut c, env, emp, &calc.parts, month);
        debug_assert_eq!(share.decimal(), calc.share.decimal());
        rules::min_wage_topup_t(&mut c, &mw, &share, &compared)
    };
    let topup_amount = topup.amount();
    let topup_trace = if topup.is_zero() {
        None
    } else {
        c.finish(rule::MIN_WAGE_TOPUP, &topup)
    };
    Ok(MonthDue {
        salary: calc.total,
        topup: topup_amount,
        accrued,
        worked: calc.worked,
        norm: calc.norm,
        last_salary: calc.last_salary,
        has_salary: !calc.rows.is_empty(),
        salary_trace: calc.total_trace,
        topup_trace,
        accrued_by,
    })
}

/// The sum of the items as one node (the item itself when there is only one).
pub(crate) fn sum_of(c: &mut Calc, items: &[Val]) -> Val {
    match items {
        [one] => one.clone(),
        _ => c.sum(items),
    }
}

/// The working time share of the parts of a month: `Σ workRate × days / normDays`, with the worked
/// days as nested traces.
fn share_t(
    c: &mut Calc,
    env: &Env<'_>,
    emp: &Employee,
    parts: &[PartTrace],
    month: (NaiveDate, NaiveDate),
) -> Val {
    let mut shares = Vec::new();
    for part in parts {
        let rate = c.coef("workRate", part.rate.value(), || {
            terms_source(env, emp, part.order, "workRate")
        });
        let days = c.child(
            "days",
            part.days.clone(),
            Value::days(i64::from(part.worked)),
        );
        let norm = c.days("normDays", i64::from(part.share_norm), || {
            Source::calendar(month.0, month.1)
        });
        shares.push(rules::time_share_t(c, &rate, &days, &norm));
    }
    c.sum(&shares)
}

/// The hours of the hourly-paid salary rows (`None` when the rows are not paid by the hour): with
/// hourly pay the guarantee is the hourly minimum wage × the hours worked (ст. 3-1 Закону «Про
/// оплату праці», останній абзац).
pub(crate) fn hourly_hours<'a>(rows: impl IntoIterator<Item = &'a AccrualRow>) -> Option<Decimal> {
    let hours: Vec<_> = rows.into_iter().filter_map(|r| r.hours).collect();
    ((!hours.is_empty()).then(|| hours.into_iter().sum::<Hours>())).map(Hours::value)
}

/// The source of a cell of the accruals.
pub(crate) fn cell(i: usize, field: &str) -> Source {
    Source::field(format!("{T_ACCRUALS}/{i}/{field}"))
}

/// The pay systems of the employees of salary rows, from each employee's terms on the first day of
/// the row ([`crate::hr::Timeline::dims_on`]); each employee is loaded once.
pub(crate) struct RowBasis<'e> {
    env: &'e Env<'e>,
    p: Period,
    loaded: std::collections::HashMap<Id, (Employee, Timeline)>,
}

impl<'e> RowBasis<'e> {
    pub(crate) fn new(env: &'e Env<'e>, p: Period) -> Self {
        RowBasis {
            env,
            p,
            loaded: std::collections::HashMap::new(),
        }
    }

    /// The system of pay of `row`; a row without an employee is computed as a salary (its
    /// amount is kept when the cells do not give it, [`salary_row_t`]).
    pub(crate) fn of(&mut self, row: &Row) -> Result<PayBasis> {
        let f = AccrualLine::F;
        let Some(emp) = row.read(f.employee)? else {
            return Ok(PayBasis::Monthly);
        };
        let on = row.read(f.date_from)?.unwrap_or_else(|| self.p.first_day());
        let id = emp.id();
        if !self.loaded.contains_key(&id) {
            let e = Employee::load(self.env.ctx, &id)?;
            let tl = Timeline::load(self.env.ctx, &self.env.org, &e)?;
            self.loaded.insert(id, (e, tl));
        }
        let (e, tl) = &self.loaded[&id];
        Ok(tl.dims_on(e, on).into_value().pay_basis)
    }
}

/// The amount of a salary row from its cells (row `i` of the accruals), computed by the pay system
/// of its terms: `round2(tariff × hours)` for an hourly row ([`rules::hourly_pay_t`]),
/// `round2(base × workRate × days / normDays)` for a salary row ([`rules::salary_for_days_t`]).
/// `None` when the cells do not give it (an hourly row without hours, no base or norm), and the
/// amount is kept as entered. An hourly row is never computed as a salary: the first half would
/// give «150,00 × 10 / 21 = 71,43» instead of «80 год × 150,00 = 12 000,00».
pub(crate) fn salary_row_t(c: &mut Calc, row: &Row, i: usize, basis: PayBasis) -> Option<Val> {
    let f = AccrualLine::F;
    let base = row.read(f.base);
    if basis.is_hourly() {
        let (Ok(Some(hours)), Ok(Some(base))) = (row.read(f.hours), base) else {
            return None;
        };
        let tariff = c.amount("tariff", base, || cell(i, f.base.name()));
        let h = c.operand("hours", hours.value(), Unit::Hours, || {
            cell(i, f.hours.name())
        });
        return Some(rules::hourly_pay_t(c, &tariff, &h));
    }
    let (Ok(Some(norm)), Ok(Some(base)), Ok(days), Ok(work_rate)) = (
        row.read(f.norm_days),
        base,
        row.read(f.days),
        row.read(f.work_rate),
    ) else {
        return None;
    };
    if norm <= 0 {
        return None;
    }
    // saturate: a blank «Дні» in a salary row means no worked days, and the salary for 0 days is 0
    let days = days.unwrap_or(0);
    let salary = c.amount("salary", base, || cell(i, f.base.name()));
    // A blank «Ставка» means the full rate.
    let rate = match work_rate {
        Some(w) => c.coef("workRate", w.value(), || cell(i, f.work_rate.name())),
        None => c.operand("workRate", dec!(1), Unit::Coef, Source::Constant),
    };
    let d = c.days("days", days, || cell(i, f.days.name()));
    let d = if days < 0 {
        let zero = c.constant("zeroDays", Decimal::ZERO, Unit::Days);
        c.max(&d, &zero)
    } else {
        d
    };
    let n = c.days("normDays", norm, || cell(i, f.norm_days.name()));
    Some(rules::salary_for_days_t(c, &salary, &rate, &d, &n))
}
