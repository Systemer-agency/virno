//! The regular allowances and extra pays of the orders «Призначення / припинення доплати» in the
//! monthly payroll (ст. 97 КЗпП; the terms — [`crate::hr::allowances`]).
//!
//! * A percent of the salary: `round2(salary × rate × days / normDays × percent / 100)` of every part
//!   of the month with its own salary — the days and the norm of the salary row; of an hourly
//!   employee — the percent of the pay for the hours.
//! * A sum for a month: `round2(amount × days / normDays)`; hourly — by the hours.
//! * An incomplete month (the first or the last day of the allowance inside it, an absence, a hire)
//!   — in proportion to the days worked; the whole sum when the order says so and at least a day is
//!   worked (terms changed inside the month share it by the working days they were in force).
//! * An allowance ends with the employment it was set in: a new employment needs a new order.
//!
//! The rows of a month already calculated follow the recalculation of the salary
//! ([`super::retro`]): what is due under the orders and the personnel data now less what was
//! accrued of the kind for the month — an order entered later or cancelled, a new salary from a past
//! date, an absence — with the month of action in the past. The amounts are wages of the additional wage
//! fund (Інструкція № 5 пп. 2.2.1): ПДФО, ВЗ, ЄСВ, the averages (Порядок № 100 п. 3).

use std::collections::BTreeMap;

use engine::prelude::*;
use kernel::Hours;
use kernel::trace::{Calc, Source, Unit, Val, Value};
use rust_decimal_macros::dec;

use crate::domain::text::fmt_amount;
use crate::hr::{AllowanceSize, AllowanceSpan, Employee, Timeline, WorkRate, allowances};
use crate::payroll::calc::late::Late;
use crate::payroll::calc::late_idle::{salary_days, salary_hours};
use crate::payroll::calc::salary::{RowTraces, calc_of, doc_source, salary_in_range};
use crate::payroll::calc::{AccrualRow, Env};
use crate::payroll::explain::salary as rule;
use crate::payroll::model::catalogs::accrual_kind::Method;

/// The regular allowances of an employee: the spans of his orders and the past months whose idle
/// time takes nothing off them.
pub(crate) struct Allowances<'a> {
    env: &'a Env<'a>,
    emp: &'a Employee,
    tl: &'a Timeline,
    spans: Vec<AllowanceSpan>,
    salary_kind: Id,
    on: bool,
}

type Part = (AccrualRow, RowTraces);

fn total(parts: &[Part]) -> Amount {
    parts.iter().map(|(row, _)| row.amount).sum()
}

impl<'a> Allowances<'a> {
    pub(crate) fn load(
        env: &'a Env<'a>,
        (emp, tl): (&'a Employee, &'a Timeline),
        salary_kind: Id,
        on: bool,
    ) -> Result<Self> {
        Ok(Allowances {
            env,
            emp,
            tl,
            spans: allowances(env.ctx, &env.org, emp, tl)?,
            salary_kind,
            on,
        })
    }

    /// The rows of the monthly payroll of `p`: of the month itself and the differences of the past
    /// months with a posted payroll. The other posted payrolls ([`Late`]) are taken into account in
    /// both: the payroll of a month calculated again after a later one paid its difference gives
    /// what is due less that difference. The idle time of the months `kept` takes nothing off the
    /// allowances already accrued ([`super::late_idle`]).
    pub(crate) fn rows(&self, late: &Late, p: Period, kept: &[Period]) -> Result<Vec<Part>> {
        let mut out = Vec::new();
        for &a in late.months().iter().chain(std::iter::once(&p)) {
            for (kind, mut parts) in self.due_by_kind(late, a)? {
                let accrued = late.accrued(self.emp, &kind, a);
                if a == p && accrued.is_zero() {
                    out.append(&mut parts);
                    continue;
                }
                if kept.contains(&a) && total(&parts) < accrued {
                    parts = self.with_idle_as_worked(late, a, &kind)?;
                    if total(&parts) >= accrued {
                        continue;
                    }
                }
                let by = late.document_of(self.emp, &kind, a);
                out.extend(self.difference(a, kind, parts, (accrued, by))?);
            }
        }
        Ok(out)
    }

    /// What the idle time of the past month `a` takes off the allowances already accrued for it.
    pub(crate) fn idle_excess(&self, late: &Late, a: Period) -> Result<Amount> {
        let mut out = Amount::ZERO;
        for (kind, parts) in self.due_by_kind(late, a)? {
            let due = total(&parts);
            let worked = total(&self.with_idle_as_worked(late, a, &kind)?);
            out += (worked - due)
                .min(late.accrued(self.emp, &kind, a) - due)
                .max(Amount::ZERO);
        }
        Ok(out)
    }

    /// The parts due for month `a`, by kind: the kinds of the orders in force and the kinds the
    /// posted payrolls accrued by an order that is no more (an order cancelled, its kind corrected).
    fn due_by_kind(&self, late: &Late, a: Period) -> Result<BTreeMap<Id, Vec<Part>>> {
        let mut out: BTreeMap<Id, Vec<Part>> =
            self.spans.iter().map(|s| (s.kind, Vec::new())).collect();
        for kind in late.kinds_of(self.emp, a) {
            if self.env.kinds.require(&kind)?.method == Method::Allowance {
                out.entry(kind).or_default();
            }
        }
        for part in month_rows(self, a)? {
            out.entry(part.0.kind).or_default().push(part);
        }
        Ok(out)
    }

    fn with_idle_as_worked(&self, late: &Late, a: Period, kind: &Id) -> Result<Vec<Part>> {
        Ok(self
            .env
            .with_idle_as_worked(&self.emp.id, &[a], || self.due_by_kind(late, a))?
            .remove(kind)
            // saturate: a kind of no order has nothing due
            .unwrap_or_default())
    }

    /// The row of what is due for month `a` by `parts` less what the other payrolls `accrued`, and
    /// the order they accrued it by: a row without its order would not count as accrued, and the
    /// next payroll would take the same difference again.
    fn difference(
        &self,
        a: Period,
        kind: Id,
        parts: Vec<Part>,
        (accrued, by): (Amount, Option<Id>),
    ) -> Result<Option<Part>> {
        let due = total(&parts);
        if due == accrued {
            return Ok(None);
        }
        let k = self.env.kinds.require(&kind)?;
        let mut c = calc_of(self.on);
        // How each part of the month was made.
        let mut last = None;
        let mut dues = Vec::new();
        // The other cells of the row are those of the last part.
        let mut cells = Vec::new();
        for (row, mut traces) in parts {
            let amount = traces.iter().position(|(cell, _)| *cell == "amount");
            let trace = amount.map(|i| traces.remove(i).1);
            dues.push(c.child("due", trace, Value::money(row.amount)));
            cells = traces;
            last = Some(row);
        }
        let due_v = match dues.len() {
            0 => c.amount("due", due, || Source::Input),
            1 => dues.remove(0),
            _ => c.sum(&dues),
        };
        let accrued_v = c.amount("accrued", accrued, || {
            Source::register(crate::payroll::registers::payroll_accruals::ACCRUALS)
                .filter("employee", self.emp.id)
                .filter("actionPeriod", a)
        });
        let diff = c.sub(&due_v, &accrued_v);
        let mut row = match last {
            Some(r) => r,
            None => AccrualRow::new(self.emp.reference(), k.reference(), a, Amount::ZERO),
        };
        row.source = row.source.or(by);
        row.amount = diff.amount();
        row.note = format!(
            "{} за {}: належить {}, нараховано {}",
            k.name,
            a.label_ua(),
            fmt_amount(due),
            fmt_amount(accrued)
        );
        let traces = c
            .finish(rule::ALLOWANCE_RECALC, &diff)
            .into_iter()
            .map(|t| ("amount", t))
            .chain(cells)
            .collect();
        Ok(Some((row, traces)))
    }
}

/// The days of the span in month `p` (`None`: not in force in it).
fn days_in(s: &AllowanceSpan, p: Period) -> Option<(Date, Date)> {
    let from = s.from.max(p.first_day());
    // saturate: an order without an end lasts to the end of the month and further
    let to = s.to.map_or(p.last_day(), |t| t.min(p.last_day()));
    (from <= to).then_some((from, to))
}

/// The part of the month's whole sum a span of the terms «the whole sum for an incomplete month»
/// gives: the working days of the schedule in the span and in all the spans of its kind in the
/// month. The terms changed inside the month share the month between them, they do not each give the
/// whole sum. `None`: the only span of its kind, the whole sum.
///
/// (unverified: ч. 2 ст. 97 КЗпП leaves the terms to the employer, and no norm says how the whole
/// sum is taken when it changes inside a month.)
fn share_of_month(
    a: &Allowances<'_>,
    p: Period,
    span: &AllowanceSpan,
) -> Result<Option<(u32, u32)>> {
    let schedules = a.env.schedules(&a.emp.id)?;
    let working = |s: &AllowanceSpan| -> u32 {
        let Some((from, to)) = days_in(s, p) else {
            return 0;
        };
        let days = from
            .iter_days()
            .take_while(|d| *d <= to)
            .filter(|d| schedules.day(&a.env.cal, a.emp, a.tl, *d).is_working());
        days.fold(0, |n, _| n + 1)
    };
    let own = working(span);
    let all: u32 = a
        .spans
        .iter()
        .filter(|s| s.kind == span.kind)
        .map(working)
        .sum();
    Ok((own < all).then_some((own, all)))
}

/// What is due for month `p` by the spans of the orders: a row for each part of the month with its
/// own salary (of the whole sum — one row by the last of them, but for the percent of the pay for
/// the hours: its parts are the pay itself).
fn month_rows(a: &Allowances<'_>, p: Period) -> Result<Vec<Part>> {
    let (env, emp, tl, on) = (a.env, a.emp, a.tl, a.on);
    let mut out = Vec::new();
    for s in &a.spans {
        let Some((from, to)) = days_in(s, p) else {
            continue;
        };
        let kind = env.kinds.require(&s.kind)?;
        let parts = salary_in_range(
            env,
            a.salary_kind,
            emp,
            tl,
            p,
            (from, to),
            worked_days(env, emp, tl, p, (from, to))?,
            false,
        )?
        .rows;
        let share = if s.full_month {
            share_of_month(a, p, s)?
        } else {
            None
        };
        for (i, part) in parts.iter().enumerate() {
            let whole = s.full_month && !of_hours(s, part);
            if whole && i + 1 < parts.len() {
                continue;
            }
            let mut c = calc_of(on);
            let (v, note) = part_t(env, &mut c, emp, tl, p, (s, share), part)?;
            let amount = v.amount();
            if amount.is_zero() {
                continue;
            }
            let mut row = AccrualRow::new(emp.reference(), kind.reference(), p, amount);
            row.from = if whole { Some(from) } else { part.from };
            row.to = part.to;
            row.days = part.days;
            row.norm_days = part.norm_days;
            row.hours = part.hours;
            if let AllowanceSize::Percent(percent) = s.size {
                row.percent = Some(percent);
                row.base = part.base;
            }
            row.source = Some(s.order);
            row.note = format!("{}: {note}", kind.name);
            let mut traces: RowTraces = c
                .finish(rule::ALLOWANCE, &v)
                .into_iter()
                .map(|t| ("amount", t))
                .collect();
            traces.extend(cells(a, p, s, &row));
            out.push((row, traces));
        }
    }
    Ok(out)
}

/// The explanations of the cells of the row besides its amount: where each number is from.
fn cells(a: &Allowances<'_>, p: Period, s: &AllowanceSpan, row: &AccrualRow) -> RowTraces {
    let ctx = a.env.ctx;
    let calendar = || Source::calendar(p.first_day(), p.last_day());
    let terms = || {
        row.from
            .and_then(|d| a.tl.source_on(d))
            // saturate: the source of a trace (an explanation, not a value): what cannot be read names no source
            .map_or(Source::Input, |id| doc_source(ctx, &id))
    };
    let mut out = RowTraces::new();
    let mut cell = |name: &'static str, make: &dyn Fn(&mut Calc) -> Val| {
        let mut c = calc_of(a.on);
        let v = make(&mut c);
        out.extend(c.finish(rule::ALLOWANCE, &v).map(|t| (name, t)));
    };
    if let Some(base) = row.base {
        let id = if row.hours.is_some() {
            "tariff"
        } else {
            "salary"
        };
        cell("base", &|c| c.amount(id, base, terms));
    }
    if let Some(percent) = row.percent {
        cell("percent", &|c| {
            c.percent("percent", percent.value(), || doc_source(ctx, &s.order))
        });
    }
    if let Some(hours) = row.hours {
        cell("hours", &|c| {
            c.operand("hours", hours.value(), Unit::Hours, || Source::Input)
        });
    }
    cell("days", &|c| c.days("days", row.days, || Source::Input));
    if let Some(norm) = row.norm_days {
        cell("normDays", &|c| {
            c.days("normDays", i64::from(norm), calendar)
        });
    }
    out
}

/// The days worked in the span by the posted timesheet of the month (`None` — no timesheet: the
/// days of the schedule): of the whole month — its days, of a part — the days with hours.
fn worked_days(
    env: &Env<'_>,
    emp: &Employee,
    tl: &Timeline,
    p: Period,
    (from, to): (Date, Date),
) -> Result<Option<u32>> {
    if (from, to) == (p.first_day(), p.last_day()) {
        return salary_days(env, emp, tl, p);
    }
    let Some(sheet) = salary_hours(env, emp, tl, p)? else {
        return Ok(None);
    };
    let days = sheet
        .worked_by_date
        .range(from..=to)
        .filter(|(_, h)| Hours::new(**h).is_positive())
        .count();
    u32::try_from(days)
        .map(Some)
        .map_err(|e| Error::internal(format!("дні доплати: {e}")))
}

/// The percent of an hourly employee: it is of the pay for the hours worked already.
fn of_hours(s: &AllowanceSpan, part: &AccrualRow) -> bool {
    matches!((s.size, part.hours), (AllowanceSize::Percent(_), Some(_)))
}

/// The amount of a part of the month and how it is made ([module](self)).
fn part_t(
    env: &Env<'_>,
    c: &mut Calc,
    emp: &Employee,
    tl: &Timeline,
    p: Period,
    (s, share): (&AllowanceSpan, Option<(u32, u32)>),
    part: &AccrualRow,
) -> Result<(Val, String)> {
    let order = || doc_source(env.ctx, &s.order);
    let terms = || {
        part.from
            .and_then(|d| tl.source_on(d))
            // saturate: the source of a trace (an explanation, not a value): what cannot be read names no source
            .map_or(Source::Input, |id| doc_source(env.ctx, &id))
    };
    // saturate: a salary row has its salary and rate: the values of the calculation itself
    let salary = part.base.unwrap_or(Amount::ZERO);
    let (monthly, size) = match s.size {
        AllowanceSize::Percent(percent) => {
            let pay = match part.hours {
                // The percent of the pay for the hours: there is no salary of a month.
                Some(hours) => {
                    let tariff = c.amount("tariff", salary, terms);
                    let hours = c.operand("hours", hours.value(), Unit::Hours, || Source::Input);
                    c.mul(&tariff, &hours)
                }
                None => {
                    let salary = c.amount("salary", salary, terms);
                    // saturate: a row without its own work rate is at the full rate (1)
                    let rate = part.work_rate.unwrap_or(WorkRate::FULL).value();
                    let rate = c.coef("workRate", rate, terms);
                    c.mul(&salary, &rate)
                }
            };
            let v = c.percent("percent", percent.value(), order);
            let v = c.mul(&pay, &v);
            let hundred = c.constant("hundred", dec!(100), Unit::Coef);
            (
                // saturate: a step of a calculation trace that has no result (a zero divisor) keeps the value before it
                c.div(&v, &hundred).unwrap_or(v),
                format!(
                    "{} % від {}",
                    percent.value().normalize(),
                    fmt_amount(salary)
                ),
            )
        }
        AllowanceSize::Amount(amount) => (
            c.amount("monthly", amount, order),
            format!("{} на місяць", fmt_amount(amount)),
        ),
    };
    let order = env
        .ctx
        .document_title(&s.order)?
        // saturate: a text: an absent title or note shows empty
        .unwrap_or_default();
    if of_hours(s, part) {
        return Ok((c.money(&monthly), format!("{size} ({order})")));
    }
    if s.full_month {
        let Some((own, all)) = share else {
            return Ok((c.money(&monthly), format!("{size} ({order})")));
        };
        let own_v = c.days("days", i64::from(own), || Source::Input);
        let all_v = c.days("normDays", i64::from(all), || {
            Source::calendar(p.first_day(), p.last_day())
        });
        let v = c.mul(&monthly, &own_v);
        // saturate: a span with days has a month with days
        let v = c.div(&v, &all_v).unwrap_or(v);
        return Ok((
            c.money(&v),
            format!("{size}, умови діяли {own} з {all} роб. дн. місяця ({order})"),
        ));
    }
    let (worked, norm, unit) = match part.hours {
        Some(hours) => {
            // saturate: a row of the salary has its first day: the part of the month it is of
            let day = part.from.unwrap_or(p.first_day());
            let norm = env
                .schedules(&emp.id)?
                .month_hours(&env.cal, emp, tl, p, day)?;
            (
                c.operand("hours", hours.value(), Unit::Hours, || Source::Input),
                c.operand("normHours", norm, Unit::Hours, || {
                    Source::calendar(p.first_day(), p.last_day())
                }),
                "год",
            )
        }
        None => (
            c.days("days", part.days, || Source::Input),
            // saturate: a salary row by days has its norm: without one the part is zero days
            c.days("normDays", i64::from(part.norm_days.unwrap_or(0)), || {
                Source::calendar(p.first_day(), p.last_day())
            }),
            "роб. дн.",
        ),
    };
    let note = format!(
        "{size} × {} / {} {unit} ({order})",
        worked.decimal().normalize(),
        norm.decimal().normalize()
    );
    let v = c.mul(&monthly, &worked);
    let Some(v) = c.div(&v, &norm) else {
        return Ok((c.amount("none", Amount::ZERO, || Source::Constant), note));
    };
    Ok((c.money(&v), note))
}
