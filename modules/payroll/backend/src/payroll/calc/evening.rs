//! The extra pay for the evening hours (code 03 «ВЧ» of the timesheet).
//!
//! The law sets no extra pay for the evening time: ст. 108 КЗпП is about the night only. An
//! agreement or a collective agreement may — ст. 97 КЗпП: the employer sets the conditions of pay,
//! the rates and the amounts of the extra pays — so the percent is the element of the accounting
//! policy «Доплата за вечірні години, %», without a lower limit; blank or 0 — no extra pay.
//!
//! `round2(salary / normHours × hours × percent / 100)`, the hourly rate unrounded, as the night
//! work ([`crate::payroll::documents::extra_work`]). The evening ends at 22:00 at the latest where
//! the night starts (ст. 54 КЗпП), so an hour is paid by one of the two.

use std::collections::BTreeMap;

use engine::prelude::*;
use engine::typed::Ref;
use kernel::Hours;
use kernel::trace::{Source, Unit};

use crate::domain::text::fmt_amount;
use crate::hr::{Employee, Timeline};
use crate::model::policy::PayrollPolicy;
use crate::payroll::calc::salary::{
    RowTraces, calc_of, doc_source, hourly_of_salary_t, month_salary, policy_source,
};
use crate::payroll::calc::{AccrualRow, Env};
use crate::payroll::domain::rules;
use crate::payroll::explain::salary as rule;
use crate::payroll::model::catalogs::accrual_kind::kind_codes;
use crate::print::common::terms_on;

/// The hours of an employee with one salary and one norm of hours.
struct Group {
    hours: Hours,
    /// The first day of the hours: its terms give the salary.
    first: Date,
    /// The timesheet of the hours.
    sheet: Option<Id>,
    number: String,
}

/// The rows of the monthly payroll of month `p`: the evening hours of the posted timesheets of
/// the month × the hourly rate × the percent of the policy in force on the last day of the month.
pub fn month_rows_t(env: &Env<'_>, p: Period, on: bool) -> Result<Vec<(AccrualRow, RowTraces)>> {
    let mut out = Vec::new();
    let percent = match env.policy(p)?.evening_percent {
        Some(v) if !v.is_zero() && !v.is_negative() => v,
        _ => return Ok(out),
    };
    let sheets = env.sheets(p)?;
    // A base created before the kind and not updated yet: the kind comes with the update of the
    // seeds.
    let kind = env.kinds.by_code(kind_codes::EVENING)?;
    for ((employee, period), sheet) in &sheets.hours {
        if *period != p || sheet.evening.is_empty() {
            continue;
        }
        let emp = Employee::load(env.ctx, employee)?;
        let tl = Timeline::load(env.ctx, &env.org, &emp)?;
        // salary, norm → hours
        let mut groups: BTreeMap<(Amount, Option<Hours>), Group> = BTreeMap::new();
        for (date, hours) in &sheet.evening {
            let salary = terms_on(&tl, &emp, *date).salary;
            // The salary of an hourly employee is the tariff of an hour. The salary of a month is
            // the one increased for a week above 40 hours, as for the night hours.
            let (salary, norm) = if tl.dims_on(&emp, *date).into_value().pay_basis.is_hourly() {
                (salary, None)
            } else {
                let norm = env
                    .schedules(employee)?
                    .month_hours(&env.cal, &emp, &tl, p, *date)?;
                (
                    month_salary(env, &emp, &tl, *date, salary)?.amount,
                    Some(Hours::new(norm)),
                )
            };
            groups
                .entry((salary, norm))
                .or_insert_with(|| Group {
                    hours: Hours::ZERO,
                    first: *date,
                    sheet: sheet.doc,
                    number: sheet.number.clone(),
                })
                .hours += *hours;
        }
        for ((salary, norm), g) in groups {
            let mut c = calc_of(on);
            let order = tl.source_on(g.first);
            let salary_v = c.amount(
                match norm {
                    None => "tariff",
                    Some(_) => "salary",
                },
                salary,
                || match order {
                    Some(id) => doc_source(env.ctx, &id),
                    None => Source::catalog(engine::people::EMPLOYEE, *employee, "salary"),
                },
            );
            let hourly_v = match norm {
                None => salary_v,
                Some(norm) => {
                    let n = c.operand("normHours", norm.value(), Unit::Hours, || {
                        Source::calendar(p.first_day(), p.last_day())
                    });
                    hourly_of_salary_t(&mut c, &salary_v, &n, &emp.name, &p.label_ua())?
                }
            };
            let percent_v = c.percent("percent", percent.value(), || {
                policy_source(
                    env.ctx,
                    &env.org,
                    p.last_day(),
                    PayrollPolicy::F.evening_percent.name(),
                )
            });
            let hours_v = c.operand("hours", g.hours.value(), Unit::Hours, || match g.sheet {
                Some(id) => doc_source(env.ctx, &id),
                None => Source::Input,
            });
            let amount_v = rules::hours_pay_t(&mut c, &hourly_v, &hours_v, &percent_v);
            let mut row =
                AccrualRow::new(Ref::new(*employee), kind.reference(), p, amount_v.amount());
            row.hours = Some(g.hours);
            row.percent = Some(percent);
            row.base = Some(Amount::new(hourly_v.decimal()));
            row.source = g.sheet;
            row.note = format!(
                "{}: годинна ставка {}{}; {} год × {} % за обліковою політикою (табель {})",
                kind.name,
                fmt_amount(Amount::new(hourly_v.decimal())),
                match norm {
                    None => String::new(),
                    Some(norm) => {
                        format!(
                            " = {} / {} год",
                            fmt_amount(salary),
                            norm.value().normalize()
                        )
                    }
                },
                g.hours.value().normalize(),
                percent.value().normalize(),
                g.number
            );
            let traces = c
                .finish(rule::EXTRA_WORK, &amount_v)
                .map(|t| vec![("amount", t)])
                // saturate: an optional value not entered: none (0 / empty) is its meaning, as the form shows it
                .unwrap_or_default();
            out.push((row, traces));
        }
    }
    Ok(out)
}
