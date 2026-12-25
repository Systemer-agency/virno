//! Work beyond the schedule: document `payroll.extra_work` («Робота понад норму»).
//!
//! * Hourly rate of a salaried employee = salary for the full rate / norm hours of the month
//!   (five-day 40-hour week: 8 hours per working day of the production calendar). It is not
//!   rounded; only the amount of a row is.
//! * Overtime is paid at double the hourly rate (ст. 106 КЗпП). Going over 4 hours in two
//!   consecutive days or 120 hours a year (ст. 65) raises a warning, but the work is paid anyway
//!   (under martial law the working week may be up to 60 hours, ст. 6 Закону № 2136-IX).
//! * Night work, 22:00–06:00 (ст. 54), gets the extra pay of the policy `nightPercent`, not less
//!   than 20 % of the hourly rate (ст. 108).
//! * Work on a day off (ст. 72) is paid double in money, or single with another day of rest. Under
//!   martial law public holidays are working days (ст. 6 Закону № 2136-IX), so work on such a day
//!   is not work on a day off.
//!
//! The monthly payroll for the month the work was done accrues the rows (Dt 9x Ct 661); overtime
//! and night work are not compared with the minimum wage (ст. 3¹ Закону № 108/95).

pub mod print {
    pub mod extra_work_order;
}

use std::collections::BTreeMap;

use chrono::{NaiveDate, Timelike};
use engine::document::Phase;
use engine::notice::Notice;
use engine::prelude::*;

use crate::payroll::rules::notices::PayrollDocNotice as N;
use kernel::trace::{Calc, Source, Unit, Val};
use rust_decimal_macros::dec;

use crate::domain::text::fmt_date;
use crate::hr::Calendar;
use crate::hr::Employee;
use crate::hr::Timeline;
use crate::payroll::calc::salary::{
    RowTraces, calc_of, doc_source, hourly_of_salary_t, month_salary,
};
use crate::payroll::calc::{AccrualRow, Env, MonthSheets};
use crate::payroll::domain::rules;
use crate::payroll::domain::rules::pay_reasons as why;
use crate::payroll::explain::salary as rule;
use crate::payroll::model::catalogs::accrual_kind::kind_codes;
use crate::payroll::model::norms as payroll_norms;
use crate::print::common::terms_on;
use engine::kinds;
use engine::typed::{
    AnyDocRef, DocDraft, DocFields, DocInvariants, DocTables, FieldEnum, Kind, Ref, TableId,
    TypedRow,
};

use engine::norms::Multiple;
use kernel::{Hours, Percent};

engine::document_kind!(
    /// «Робота понад норму».
    pub ExtraWork = "payroll.extra_work"
);

engine::typed_document!(ExtraWork => header = ExtraWorkHeader, tables = ExtraWorkTables);

pub const EXTRA_WORK_DOC: &str = ExtraWork::CODE;
pub const T_ROWS: &str = ROWS.name();

/// The kind of the work above the norm.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ExtraKind {
    #[value(code = "OVERTIME", label = "Надурочна робота (ст. 106 КЗпП)")]
    Overtime,
    #[value(code = "NIGHT", label = "Робота в нічний час (ст. 108 КЗпП)")]
    Night,
    #[value(code = "WEEKEND", label = "Робота у вихідний день (ст. 72 КЗпП)")]
    Weekend,
}

/// Ordered by code, so a payroll's groups of hours ([`GroupKey`]) and their accruals follow the
/// order of the codes.
impl Ord for ExtraKind {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.code().cmp(other.code())
    }
}

impl PartialOrd for ExtraKind {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

/// How work on a day off is compensated (ст. 107 КЗпП).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Compensation {
    #[value(code = "MONEY", label = "Оплата в подвійному розмірі")]
    Money,
    #[value(code = "DAY_OFF", label = "Інший день відпочинку + одинарна оплата")]
    DayOff,
}

/// Ordered by the code, as [`ExtraKind`].
impl Ord for Compensation {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.code().cmp(other.code())
    }
}

impl PartialOrd for Compensation {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

/// The header: the basis of the order.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct ExtraWorkHeader {
    #[field(label = "Підстава (наказ, погодження профспілки)")]
    pub basis: Option<String>,
}

/// A row of «Години»: the hours of an employee on a date.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct ExtraWorkLine {
    #[field(party(role = EMPLOYEE),
        label = "Працівник",
        choice(crate::hr::works_on(Self::F.date.name(), "на дату роботи"))
    )]
    pub employee: Ref<kinds::Employee>,
    #[field(label = "Дата")]
    pub date: NaiveDate,
    #[field(label = "Вид", default_value(json!(ExtraKind::Overtime.code())))]
    pub kind: ExtraKind,
    #[field(label = "Годин")]
    pub hours: Hours,
    #[field(
        label = "Компенсація роботи у вихідний",
        default_value(json!(Compensation::Money.code()))
    )]
    pub compensation: Option<Compensation>,
}

/// The table parts of the document.
#[derive(DocTables, Debug, Clone, PartialEq)]
pub struct ExtraWorkTables {
    #[table(label = "Години")]
    pub rows: Vec<ExtraWorkLine>,
}

/// The table of hours in the document.
pub const ROWS: TableId<ExtraWorkLine, ExtraWorkTables> = ExtraWorkTables::F.rows;

pub const EXTRA_KINDS: &[(&str, &str)] = ExtraKind::OPTIONS;

pub const COMPENSATIONS: &[(&str, &str)] = Compensation::OPTIONS;

/// One row of a posted document.
#[derive(Debug, Clone, PartialEq)]
pub struct ExtraRow {
    pub doc: Id,
    pub number: String,
    pub employee: Id,
    pub date: NaiveDate,
    /// `None` if a row has no kind: it is paid as overtime but does not count toward the overtime
    /// limit.
    pub kind: Option<ExtraKind>,
    pub hours: Hours,
    pub compensation: Option<Compensation>,
}

pub fn posted_rows(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    employees: &[Id],
    from: NaiveDate,
    to: NaiveDate,
    exclude: Option<AnyDocRef>,
) -> Result<Vec<ExtraRow>> {
    // Finds the employees' documents by the index of the parties, not by document date, because an
    // order may be dated after the days it pays.
    let docs = crate::queries::page::posted_of_parties(
        ctx,
        org,
        &[EXTRA_WORK_DOC],
        employees,
        None,
        None,
    )?;
    let mut out = Vec::new();
    for d in docs
        .iter()
        .filter(|d| exclude.is_none_or(|x| x.id() != d.id))
    {
        for r in d.table_draft(ROWS).strict()? {
            let (Some(employee), Some(date), Some(hours)) = (r.employee, r.date, r.hours) else {
                continue;
            };
            if date < from || date > to || !employees.contains(&employee.id()) {
                continue;
            }
            out.push(ExtraRow {
                doc: d.id,
                number: d.number.clone(),
                employee: employee.id(),
                date,
                kind: r.kind,
                hours: Hours::new(hours.value()),
                compensation: r.compensation,
            });
        }
    }
    Ok(out)
}

/// Whether a «Робота понад норму» row is work on a day off that the employee's posted timesheet for
/// month `p` does not confirm, that is, has no worked hours (РВ) on that date. Without a timesheet
/// for the month, the order is the only record and is paid.
fn is_unconfirmed_weekend(sheets: &MonthSheets, p: Period, r: &ExtraRow) -> bool {
    r.kind == Some(ExtraKind::Weekend)
        && sheets.hours.get(&(r.employee, p)).is_some_and(|sh| {
            !sh.worked_by_date
                .get(&r.date)
                .is_some_and(|h| *h > Decimal::ZERO)
        })
}

/// The rows of the posted «Робота понад норму» of month `p` for work on a day off that the posted
/// timesheet does not confirm. They are not paid; the payroll warns about each, with the number of
/// the timesheet, so that the primary documents are checked.
pub fn unconfirmed_weekend(env: &Env<'_>, p: Period) -> Result<Vec<(ExtraRow, String)>> {
    let sheets = env.sheets(p)?;
    let all: Vec<Id> = env.employees().map(|e| e.id).collect();
    Ok(
        posted_rows(env.ctx, &env.org, &all, p.first_day(), p.last_day(), None)?
            .into_iter()
            .filter(|r| is_unconfirmed_weekend(&sheets, p, r))
            .map(|r| {
                let sheet = sheets
                    .hours
                    .get(&(r.employee, p))
                    .map(|sh| sh.number.clone())
                    // saturate: an optional value that was not entered means none (0 / empty), as
                    // the form shows it
                    .unwrap_or_default();
                (r, sheet)
            })
            .collect(),
    )
}

/// The multipliers of the hourly rate for work beyond the schedule in force on a date: overtime
/// (ч. 1 ст. 106 КЗпП) and a day off paid in money (ст. 72, п. 1 ч. 1 ст. 107 КЗпП). These are the
/// norms with their sources for a trace.
struct PayMults {
    overtime: (Multiple, Source),
    rest_day: (Multiple, Source),
}

impl PayMults {
    fn on(ctx: &dyn engine::BoundedReads, date: NaiveDate) -> Result<Self> {
        Ok(PayMults {
            overtime: payroll_norms::sourced_on(ctx, payroll_norms::OVERTIME_PAY_MULT, date)?,
            rest_day: payroll_norms::sourced_on(ctx, payroll_norms::REST_DAY_PAY_MULT, date)?,
        })
    }
}

/// A row's percent of the hourly rate. Night work: the policy or the legal minimum (`night` with
/// its source). A day off with another day of rest: the single pay (ст. 72 КЗпП: «в одинарному
/// розмірі»). A day off paid in money and overtime: the multiplier of the law × 100 (`payMult`, the
/// norm of the date).
fn percent_t(
    c: &mut Calc,
    kind: Option<ExtraKind>,
    compensation: Option<Compensation>,
    night: (Percent, &Source),
    mults: &PayMults,
) -> Val {
    let mult = match kind {
        Some(ExtraKind::Night) => {
            return c.percent("percent", night.0.value(), || night.1.clone());
        }
        Some(ExtraKind::Weekend) if compensation == Some(Compensation::DayOff) => {
            return single_pay_t(c);
        }
        Some(ExtraKind::Weekend) => &mults.rest_day,
        // A row without its kind is paid as overtime.
        Some(ExtraKind::Overtime) | None => &mults.overtime,
    };
    mult_percent_t(c, mult)
}

/// The single pay: 100 % of the hourly rate.
fn single_pay_t(c: &mut Calc) -> Val {
    c.operand(
        "percent",
        Percent::HUNDRED.value(),
        Unit::Percent,
        Source::Constant,
    )
}

/// `payMult × 100` as the percent of the hourly rate.
fn mult_percent_t(c: &mut Calc, mult: &(Multiple, Source)) -> Val {
    let m = c.coef("payMult", mult.0.exact().decimal(), || mult.1.clone());
    let hundred = rules::Hundred::new(c, "hundred", Unit::Coef);
    let p = c.mul(&m, hundred.val());
    c.as_unit(p, Unit::Percent)
}

/// Employee, kind, compensation, salary, norm hours of the month (`None` — hourly pay: the salary
/// is the tariff of an hour), whether the hours are already paid once by the hours of an hourly
/// employee, and the document: a row per document, so that a document of a month posted after its payroll is paid once by
/// a later one (`crate::payroll::calc::late`).
type GroupKey = (
    Id,
    Option<ExtraKind>,
    Option<Compensation>,
    Amount,
    Option<Decimal>,
    bool,
    Id,
);
/// Hours, numbers of the documents, the first document of a group and the first date (the terms
/// of the salary).
type GroupHours = (Decimal, Vec<String>, Option<Id>, NaiveDate);

/// The monthly payroll rows of month `p` for every employee: the posted «Робота понад норму» and
/// the hours РН / НУ / РВ of the posted v2 timesheets that no such document covers. The hourly rate
/// is `salary × rate / normHours(M)` by the employee's schedule; for the five-day 40-hour week, the
/// norm is that of the production calendar × 8. An hourly employee's rate is the tariff.
pub fn month_rows(env: &Env<'_>, p: Period) -> Result<Vec<AccrualRow>> {
    Ok(month_rows_t(env, p, false)?
        .into_iter()
        .map(|(r, _)| r)
        .collect())
}

/// [`month_rows`] plus, if `on`, the trace of each row's amount (`payroll.extra_work`:
/// `round2(salary / normHours × hours × percent / 100)`).
pub fn month_rows_t(env: &Env<'_>, p: Period, on: bool) -> Result<Vec<(AccrualRow, RowTraces)>> {
    let sheets = env.sheets(p)?;
    let all: Vec<Id> = env.employees().map(|e| e.id).collect();
    let mut rows = posted_rows(env.ctx, &env.org, &all, p.first_day(), p.last_day(), None)?;
    // The timesheet records the time actually worked (ст. 30 Закону «Про оплату праці»), and
    // ст. 107 КЗпП pays «за години, фактично відпрацьовані у відповідний день». So a day off of an
    // order is not paid if the posted timesheet of the month shows it without worked hours (the
    // warning is [`unconfirmed_weekend`]).
    rows.retain(|r| !is_unconfirmed_weekend(&sheets, p, r));
    for ((employee, period), sh) in &sheets.hours {
        if *period != p {
            continue;
        }
        for (date, code, hours) in &sh.extras {
            rows.push(ExtraRow {
                // saturate: an optional value that was not entered means none (0 / empty), as
                // the form shows it
                doc: sh.doc.unwrap_or(*employee),
                number: sh.number.clone(),
                employee: *employee,
                date: *date,
                kind: Some(match code.as_str() {
                    "РН" => ExtraKind::Night,
                    "РВ" => ExtraKind::Weekend,
                    _ => ExtraKind::Overtime,
                }),
                hours: Hours::new(*hours),
                compensation: Some(Compensation::Money),
            });
        }
    }
    let summarized = summarized_rows(env, p, on)?;
    if rows.is_empty() {
        return Ok(summarized);
    }
    let policy = env.policy(p)?;
    // Employee, kind, compensation, salary, norm, document → hours.
    let mut groups: BTreeMap<GroupKey, GroupHours> = BTreeMap::new();
    let mut employees: BTreeMap<Id, (Employee, Timeline)> = BTreeMap::new();
    for r in &rows {
        if let std::collections::btree_map::Entry::Vacant(v) = employees.entry(r.employee) {
            let emp = Employee::load(env.ctx, &r.employee)?;
            let tl = Timeline::load(env.ctx, &env.org, &emp)?;
            v.insert((emp, tl));
        }
        let (emp, tl) = &employees[&r.employee];
        let salary = terms_on(tl, emp, r.date).salary;
        // Takes the system of pay from the terms in force on the day of the work.
        let hourly = tl.dims_on(emp, r.date).into_value().pay_basis.is_hourly();
        let salary = if hourly {
            salary
        } else {
            month_salary(env, emp, tl, r.date, salary)?.amount
        };
        let norm = if hourly {
            None
        } else {
            Some(
                env.schedules(&emp.id)?
                    .month_hours(&env.cal, emp, tl, p, r.date)?,
            )
        };
        // An hourly employee is paid for the hours of the v2 timesheet, the РВ hours included
        // (`posted_hours`): the hours of a day off are then already paid once.
        let in_hours = hourly
            && r.kind == Some(ExtraKind::Weekend)
            && sheets
                .hours
                .get(&(r.employee, p))
                .and_then(|sh| sh.worked_by_date.get(&r.date))
                .is_some_and(|h| *h > Decimal::ZERO);
        let e = groups
            .entry((
                r.employee,
                r.kind,
                r.compensation,
                salary,
                norm,
                in_hours,
                r.doc,
            ))
            .or_insert((Decimal::ZERO, Vec::new(), Some(r.doc), r.date));
        e.0 += r.hours.value();
        if !e.1.contains(&r.number) {
            e.1.push(r.number.clone());
        }
    }
    let mut out = Vec::new();
    for (
        (employee, kind, compensation, salary, norm, in_hours, _),
        (hours, numbers, source, first),
    ) in groups
    {
        let code = match kind {
            Some(ExtraKind::Night) => kind_codes::NIGHT,
            Some(ExtraKind::Weekend) => kind_codes::WEEKEND,
            Some(ExtraKind::Overtime) | None => kind_codes::OVERTIME,
        };
        let k = env.kinds.by_code(code)?;
        let mut c = calc_of(on);
        let order = employees[&employee].1.source_on(first);
        let salary_v = c.amount(
            match norm {
                None => "tariff",
                Some(_) => "salary",
            },
            salary,
            || match order {
                Some(id) => doc_source(env.ctx, &id),
                None => Source::catalog(engine::people::EMPLOYEE, employee, "salary"),
            },
        );
        let hourly_v = match norm {
            None => salary_v,
            Some(norm) => {
                let n = c.operand("normHours", norm, Unit::Hours, || {
                    Source::calendar(p.first_day(), p.last_day())
                });
                let name = &employees[&employee].0.name;
                hourly_of_salary_t(&mut c, &salary_v, &n, name, &p.label_ua())?
            }
        };
        let hourly = hourly_v.decimal();
        let (night, night_src) = policy.night_percent_on(env.ctx, &env.org, p.last_day())?;
        let mults = PayMults::on(env.ctx, first)?;
        let mut percent_v = percent_t(&mut c, kind, compensation, (night, &night_src), &mults);
        // ст. 72, п. 2 ч. 1 ст. 107 КЗпП: an hourly employee's work on a day off is paid «у розмірі
        // подвійної годинної … ставки» in total. If the hours of the day are already paid once by
        // the timesheet hours, the surcharge is the single rate (with a day off as compensation,
        // nothing more: the single pay is already there).
        if in_hours {
            let once = c.operand("paidOnce", dec!(100), Unit::Percent, Source::Constant);
            let v = c.sub(&percent_v, &once);
            let v = non_negative_percent(&mut c, &v);
            percent_v = c.because(v, why::WEEKEND_HOURS_PAID);
        }
        let percent = percent_v.decimal();
        let hours_v = c.operand("hours", hours, Unit::Hours, || match source {
            Some(id) if id != employee => doc_source(env.ctx, &id),
            _ => Source::Input,
        });
        let amount_v = rules::hours_pay_t(&mut c, &hourly_v, &hours_v, &percent_v);
        let amount = amount_v.amount();
        let mut row = AccrualRow::new(Ref::new(employee), k.reference(), p, amount);
        row.hours = Some(Hours::new(hours));
        row.percent = Some(Percent::new(percent));
        row.base = Some(Amount::new(hourly));
        row.source = source.filter(|s| *s != employee);
        row.note = format!(
            "{}: годинна ставка {} / {} год = {}; {} год × {} %{} (документи {})",
            k.name,
            crate::domain::text::fmt_amount(salary),
            // Hourly pay: the tariff of one hour.
            match norm {
                None => Decimal::ONE,
                Some(norm) => norm.normalize(),
            },
            crate::domain::text::fmt_amount(Amount::new(hourly)),
            hours.normalize(),
            percent.normalize(),
            if compensation == Some(Compensation::DayOff) {
                ", компенсація іншим днем відпочинку"
            } else {
                ""
            },
            numbers.join(", ")
        );
        let traces = c
            .finish(rule::EXTRA_WORK, &amount_v)
            .map(|t| vec![("amount", t)])
            // saturate: an optional value that was not entered means none (0 / empty), as
            // the form shows it
            .unwrap_or_default();
        out.push((row, traces));
    }
    out.extend(summarized);
    Ok(out)
}

/// Overtime under summarized accounting of working time (ст. 61, ч. 3 ст. 106 КЗпП), calculated in
/// the last month of the accounting period of the employee's schedule:
/// `overtime = max(0, worked − norm)` over the period, by the posted v2 timesheets (Р, РС, РВ). The
/// norm is either `calendar40` (the five-day calendar × `weeklyHours / 40` without the days of
/// absences that fall on working days of the calendar; методика unverified) or `schedule` (the
/// hours of the schedule without the absence days). Both count from the hire date if the employee
/// was hired within the period (п. 12 рекомендацій № 138). With hourly pay the hours were already
/// paid once in their months, so the extra is `overtime × tariff × (2 − 1)`. With a salary it is
/// `overtime × salary / norm hours of the period / its months × 2` (policy
/// `hr.summarizedRateMonth = PERIOD_AVERAGE`), or uses the norm of the last month (`LAST`).
pub fn summarized_rows(env: &Env<'_>, p: Period, on: bool) -> Result<Vec<(AccrualRow, RowTraces)>> {
    use crate::hr::{NormBasis, days};
    let mut out = Vec::new();
    // The employees with the hours of a posted v2 timesheet of a month of the year.
    let mut ids: Vec<Id> = Vec::new();
    for m in Period::new(p.year(), 1)?.through(Period::new(p.year(), 12)?) {
        ids.extend(env.sheets(m)?.hours.keys().map(|(e, _)| *e));
    }
    ids.sort();
    ids.dedup();
    for id in ids {
        let emp = Employee::load(env.ctx, &id)?;
        let tl = Timeline::load(env.ctx, &env.org, &emp)?;
        let sch = env.schedules(&id)?;
        let absences = env.absences(&id)?;
        let s = sch.of(&emp, &tl, p.last_day());
        if !s.summarized || !s.accounting_period.is_last_month(p) {
            continue;
        }
        let months = s.accounting_period.months_of(p);
        // The norm of an employee hired within the accounting period counts from the hire date
        // (п. 12 рекомендацій № 138): for an employee hired from 16.02 with a quarterly period, it
        // is the norm of February from that day, 72 hours, and the norm of March. With the norm of
        // the whole period, the hours above it would be lost.
        let start = tl
            .employment_start(p.last_day())
            // saturate: calendar arithmetic on a date the program accepts
            // (kernel::MIN_YEAR…MAX_YEAR) cannot fail; the fallback is never taken
            .unwrap_or(months[0].first_day());
        let (from, to) = (months[0].first_day().max(start), p.last_day());
        let absent = |d: NaiveDate| absences.of(&id).any(|a| a.from <= d && d <= a.to);
        let norm = match s.norm_basis {
            NormBasis::Calendar40 => {
                // Takes the five-day week of normal working time (ч. 1 ст. 50 КЗпП, the norm
                // `hr.week_hours_normal` at the start of the period), scaled by
                // `weekly / its week`: the norm of the period (`Schedules::calendar40_hours`) less
                // the days of the absences.
                let day = sch
                    .calendar40_day_hours(Hours::new(s.weekly_hours.value()), from)?
                    .value();
                let absent_hours: Decimal = days(from, to)
                    .filter(|d| env.cal.is_working_day(*d) && absent(*d))
                    .map(|_| day)
                    .sum();
                sch.calendar40_hours(&env.cal, s.weekly_hours.value(), from, to)? - absent_hours
            }
            NormBasis::Schedule => days(from, to)
                .filter(|d| !absent(*d))
                .map(|d| sch.day(&env.cal, &emp, &tl, d).hours.value())
                .sum(),
        };
        let mut worked = Decimal::ZERO;
        for m in &months {
            if let Some(sh) = env.sheets(*m)?.hours.get(&(id, *m)) {
                for h in sh.worked_by_date.values() {
                    worked += *h;
                }
            }
        }
        let overtime = (worked - norm).max(Decimal::ZERO);
        if overtime.is_zero() {
            continue;
        }
        // Hours to pay without their kind (marked for deletion) are the error of the payroll.
        let kind = env.kinds.by_code(kind_codes::OVERTIME_SUMMARIZED)?;
        let tariff = terms_on(&tl, &emp, p.last_day()).salary;
        let mut c = calc_of(on);
        let order = tl.source_on(p.last_day());
        let hourly = tl
            .dims_on(&emp, p.last_day())
            .into_value()
            .pay_basis
            .is_hourly();
        let tariff = if hourly {
            tariff
        } else {
            month_salary(env, &emp, &tl, p.last_day(), tariff)?.amount
        };
        let tariff_v = c.amount(
            if hourly { "tariff" } else { "salary" },
            tariff,
            || match order {
                Some(o) => doc_source(env.ctx, &o),
                None => Source::catalog(engine::people::EMPLOYEE, id, "salary"),
            },
        );
        let (hourly_v, percent_v) = if hourly {
            (tariff_v, single_pay_t(&mut c))
        } else {
            // The rate is the salary / the average monthly norm of the whole accounting period of
            // the schedule, unrounded, also for an employee hired within it (their overtime counts
            // from their own norm above). `LAST` takes the norm of the last month instead, a choice
            // of the enterprise (policy `hr.summarizedRateMonth`).
            let n =
                crate::hr::summarized_rate_norm_t(&mut c, env.ctx, &env.org, &months, p, |m| {
                    sch.month_hours(&env.cal, &emp, &tl, m, m.last_day())
                        .map(Hours::new)
                })?;
            let span = format!(
                "період {}–{}",
                fmt_date(months[0].first_day()),
                fmt_date(to)
            );
            let hourly = hourly_of_salary_t(&mut c, &tariff_v, &n, &emp.name, &span)?;
            // ч. 3 ст. 106 КЗпП: the overtime of the summarized accounting is paid as overtime
            let overtime = PayMults::on(env.ctx, p.last_day())?.overtime;
            (hourly, mult_percent_t(&mut c, &overtime))
        };
        let hourly = hourly_v.decimal();
        let percent = percent_v.decimal();
        let hours_v = c.operand("hours", overtime, Unit::Hours, || {
            Source::calendar(from, to)
        });
        let amount_v = rules::hours_pay_t(&mut c, &hourly_v, &hours_v, &percent_v);
        let amount = amount_v.amount();
        let mut row = AccrualRow::new(Ref::new(id), kind.reference(), p, amount);
        row.hours = Some(Hours::new(overtime));
        row.percent = Some(Percent::new(percent));
        row.base = Some(Amount::new(hourly));
        row.from = Some(from);
        row.to = Some(to);
        row.note = format!(
            "{}: обліковий період {}–{}, відпрацьовано {} год, норма {} год, понад норму {} год × {} × {} %",
            kind.name,
            fmt_date(from),
            fmt_date(to),
            worked.normalize(),
            norm.normalize(),
            overtime.normalize(),
            crate::domain::text::fmt_amount(Amount::new(hourly)),
            percent.normalize()
        );
        let traces = c
            .finish(rule::EXTRA_WORK, &amount_v)
            .map(|t| vec![("amount", t)])
            // saturate: an optional value that was not entered means none (0 / empty), as
            // the form shows it
            .unwrap_or_default();
        out.push((row, traces));
    }
    Ok(out)
}

/// `v`, or 0 % when `v` is negative (a node only when it changes the value).
fn non_negative_percent(c: &mut Calc, v: &Val) -> Val {
    if v.is_negative() {
        let zero = c.operand(
            "zeroPercent",
            Decimal::ZERO,
            Unit::Percent,
            Source::Constant,
        );
        c.max(v, &zero)
    } else {
        v.clone()
    }
}

/// «Робота понад норму».
pub struct ExtraWorkType;

impl DocumentType for ExtraWorkType {
    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::of(EXTRA_WORK_DOC, "Робота понад норму", "Робота понад норму")
            .number_prefix("РПН-")
            .printable()
            .header_of::<ExtraWorkHeader>()
            .tables_of::<ExtraWorkTables>()
    }

    /// The limits of ч. 1 ст. 65 КЗпП add the overtime of the other posted documents of the year:
    /// warnings of the posting, not of the form.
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
        let f = ExtraWorkLine::F;
        let mut rows: Vec<(usize, Id, NaiveDate, Decimal)> = Vec::new();
        for (i, r) in doc.rows(T_ROWS).iter().enumerate() {
            if r.read(f.kind)? != Some(ExtraKind::Overtime) {
                continue;
            }
            // An incomplete row is not judged yet.
            let (Some(emp), Some(date), Some(hours)) =
                (r.read(f.employee)?, r.read(f.date)?, r.read(f.hours)?)
            else {
                continue;
            };
            rows.push((i, emp.id(), date, hours.value()));
        }
        let cal = Calendar::load(ctx)?;
        for (i, emp, date, _) in &rows {
            // ч. 6 ст. 6 Закону № 2136-IX: the limits of ч. 1 ст. 65 КЗпП do not apply while
            // martial law is in force
            if payroll_norms::OVERTIME_LIMITS_SUSPENDED.in_force(ctx, *date)?
                && cal.is_martial(*date)
            {
                continue;
            }
            let two_days_max = payroll_norms::OVERTIME_TWO_DAYS_MAX_HOURS
                .on(ctx, *date)?
                .value();
            let year_max = payroll_norms::OVERTIME_YEAR_MAX_HOURS
                .on(ctx, *date)?
                .value();
            let year_from =
                // saturate: calendar arithmetic on a date the program accepts
                // (kernel::MIN_YEAR…MAX_YEAR) cannot fail; the fallback is never taken
                NaiveDate::from_ymd_opt(chrono::Datelike::year(date), 1, 1).unwrap_or(*date);
            let mut all = posted_rows(
                ctx,
                &doc.org,
                std::slice::from_ref(emp),
                year_from,
                *date,
                Some(AnyDocRef(doc.id)),
            )?
            .into_iter()
            .filter(|r| r.employee == *emp && r.kind == Some(ExtraKind::Overtime))
            .map(|r| (r.date, r.hours))
            .collect::<Vec<_>>();
            all.extend(
                rows.iter()
                    .filter(|r| r.1 == *emp && r.2 <= *date)
                    .map(|r| (r.2, Hours::new(r.3))),
            );
            let year: Decimal = all.iter().map(|x| x.1.value()).sum();
            // ч. 1 ст. 65 КЗпП: overtime may not exceed the hours of the norms in two consecutive
            // days and in a year.
            let two_days: Decimal = all
                .iter()
                .filter(|(d, _)| *d == *date || d.succ_opt() == Some(*date))
                .map(|x| x.1.value())
                .sum();
            if two_days > two_days_max {
                out.notice(Notice::on(N::OvertimeTwoDaysMax, FieldError::new(
                    format!("{T_ROWS}[{i}].hours"),
                    format!(
                        "Години, рядок {}: понад {} години надурочних протягом двох днів підряд (ч. 1 ст. 65 КЗпП)",
                        i + 1,
                        two_days_max.normalize()
                    ),
                )));
            }
            if year > year_max {
                out.notice(Notice::on(N::OvertimeYearMax, FieldError::new(
                    format!("{T_ROWS}[{i}].hours"),
                    format!(
                        "Години, рядок {}: надурочних за рік {} год — понад {} год (ч. 1 ст. 65 КЗпП); робота оплачується",
                        i + 1,
                        year.normalize(),
                        year_max.normalize()
                    ),
                )));
            }
        }
        Ok(())
    }

    fn post(&self, _ctx: &PostingCtx<'_>, _doc: &Document) -> Result<MovementSet> {
        // The hours are paid by the monthly payroll of their month.
        Ok(MovementSet::new())
    }
}

/// Invariants of work beyond the schedule (`engine::typed::DocInvariants`): at least one row; the
/// hours of a day and of a night (ст. 54 КЗпП); a day off by the production calendar; an employee
/// of the organization, employed on the date. The rows are read as a draft: a malformed kind reads
/// as blank, while a malformed employee, date or hours is reported as that field's error and stops
/// the document's own checks.
impl DocInvariants for ExtraWork {
    type Reading = DocDraft<ExtraWork>;

    fn check_reads(
        doc: &Self::Reading,
        ctx: &dyn engine::PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        let f = ExtraWorkLine::F;
        doc.strict_fields(
            &[],
            &[
                ROWS.column(f.hours),
                ROWS.column(f.date),
                ROWS.column(f.employee),
            ],
        )?;
        let cal = Calendar::load(ctx)?;
        // A row holds at most the hours of a day. The night hours of a whole day are the length of
        // the night window in force on the document date (ч. 3 ст. 54 КЗпП, the norms
        // `hr.night_from_hour` / `hr.night_to_hour`).
        // not-a-norm: technical: 24 hours in a day (the bound of the hours of a day)
        let day_hours = dec!(24);
        let (night, night_max) = crate::hr::night_of_day(ctx, doc.doc.date, Hours::new(day_hours))?;
        if doc.tables.rows.is_empty() {
            errors.push(FieldError::new(T_ROWS, "Додайте хоча б один рядок"));
        }
        for (i, r) in doc.tables.rows.iter().enumerate() {
            // saturate: an optional value that was not entered means none (0 / empty), as
            // the form shows it
            let hours = r.hours.map(Hours::value).unwrap_or_default();
            let kind = r.kind;
            if hours <= Decimal::ZERO || hours > day_hours {
                errors.push(ROWS.row_error(i, f.hours, "кількість годин має бути від 0 до 24"));
            }
            // ч. 3 ст. 54 КЗпП: not more night hours a day than the length of the night
            if kind == Some(ExtraKind::Night) && hours > night_max.value() {
                errors.push(ROWS.row_error(
                    i,
                    f.hours,
                    format!(
                        "нічний час — з {} до {} години, не більше {} годин за добу (ст. 54 КЗпП)",
                        night.0.hour(),
                        night.1.hour(),
                        night_max.value().normalize()
                    ),
                ));
            }
            let Some(date) = r.date else {
                continue;
            };
            if kind == Some(ExtraKind::Weekend) && cal.is_working_day(date) {
                errors.push(ROWS.row_error(
                    i,
                    f.date,
                    if cal.is_martial(date) && cal.is_public_holiday(date) {
                        format!("{} — робочий день: під час воєнного стану святкові дні робочі (ст. 6 Закону № 2136-IX)", fmt_date(date))
                    } else {
                        format!("{} — робочий день за виробничим календарем, а не вихідний", fmt_date(date))
                    },
                ));
            }
            if let Some(emp) = r.employee {
                let item = ctx.catalog_item_of(kinds::Employee::CODE, &emp.id())?;
                if item.org != Some(doc.doc.org) {
                    errors.push(ROWS.row_error(
                        i,
                        f.employee,
                        format!("працівник «{}» належить іншій організації", item.name),
                    ));
                    continue;
                }
                let e = Employee::from_item(&item)?;
                let tl = Timeline::load(ctx, &doc.doc.org, &e)?;
                if !tl.is_employed_on(date) {
                    errors.push(ROWS.row_error(
                        i,
                        f.date,
                        format!(
                            "працівник «{}» не працює в організації {}",
                            e.name,
                            fmt_date(date)
                        ),
                    ));
                }
            }
        }
        Ok(())
    }
}

/// Registers the document type and its print forms.
pub fn register(m: &mut ModuleBuilder<'_>) {
    m.document(ExtraWorkType)
        .place("hr", 65)
        .print(print::extra_work_order::ExtraWorkOrder)
        .typed::<ExtraWork>()
        .invariants();
}
