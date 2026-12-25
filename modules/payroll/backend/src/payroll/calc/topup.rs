//! Step 6 of the month: the minimum wage top-up (ст. 3¹ Закону «Про оплату праці»; recomputed on
//! every recalculation of the document, compared with the indexation) and the rounding of
//! the rows.

use engine::explain::{Explain, Subject};
use engine::prelude::*;
use kernel::trace::{Calc, Source, Unit, Val};
use rust_decimal_macros::dec;

use crate::domain::text::fmt_amount;
use crate::payroll::calc::salary::{RowBasis, cell, norm_source, salary_row_t, sum_of};
use crate::payroll::calc::taxes::employees_in_order;
use crate::payroll::calc::{AccrualRow, Env, T_ACCRUALS};
use crate::payroll::documents::payroll_accrual::model::AccrualLine;
use crate::payroll::domain::rules;
use crate::payroll::domain::rules::pay_reasons as why;
use crate::payroll::explain::salary as rule;
use crate::payroll::model::catalogs::accrual_kind::{Method, kind_codes};
use crate::payroll::model::rates;
use engine::typed::{Ref, TypedRow};
use kernel::Percent;

/// The minimum wage top-up of one employee from the rows of the month (the rows of other
/// months and the top-up rows of the month left out by the caller).
struct EmployeeTopup {
    value: Val,
    days: i64,
    norm: Option<u32>,
    base: Amount,
    hours: Option<Decimal>,
    share: Decimal,
    compared: Amount,
}

/// The top-up of employee `emp` (ст. 3¹ Закону «Про оплату праці»): the minimum wage minus the wage
/// compared with it (the rows of the kinds compared with the minimum wage). The minimum wage is the
/// monthly one × the share of the working time `Σ workRate × days / normDays` of the salary rows of
/// the month, or the hourly one × the hours of an hourly employee. `None` when the employee has no
/// salary rows in the month. The operands are the cells of the rows (`rows` holds
/// `(index in the table, row)`).
fn employee_topup_t(
    c: &mut Calc,
    env: &Env<'_>,
    rows: &[(usize, AccrualRow)],
    emp: Id,
    p: Period,
    min_wage: Amount,
) -> Result<Option<EmployeeTopup>> {
    let kinds = &env.kinds;
    let mut shares = Vec::new();
    let mut compared = Vec::new();
    let mut hours = Vec::new();
    let (mut days, mut norm) = (0i64, None);
    for (i, r) in rows.iter().filter(|(_, r)| r.employee == emp) {
        let i = *i;
        let Some(k) = kinds.get(&r.kind) else {
            continue;
        };
        if r.action != p {
            continue;
        }
        if k.method == Method::Salary
            && let Some(n) = r.norm_days.filter(|n| *n > 0)
        {
            let rate = match r.work_rate {
                Some(w) => c.coef("workRate", w.value(), || cell(i, "workRate")),
                None => c.operand("workRate", dec!(1), Unit::Coef, Source::Constant),
            };
            let d = c.days("days", r.days, || cell(i, "days"));
            let d = if r.days < 0 {
                let zero = c.constant("zeroDays", Decimal::ZERO, Unit::Days);
                c.max(&d, &zero)
            } else {
                d
            };
            let nd = c.days("normDays", i64::from(n), || cell(i, "normDays"));
            shares.push(rules::time_share_t(c, &rate, &d, &nd));
            days += r.days;
            norm = Some(n);
            if let Some(h) = r.hours {
                hours.push(c.operand("hours", h.value(), Unit::Hours, || cell(i, "hours")));
            }
        }
        if k.min_wage_compare {
            compared.push(c.amount("compared", r.amount, || cell(i, "amount")));
        }
    }
    let share = c.sum(&shares);
    if share.is_zero() && hours.is_empty() {
        return Ok(None);
    }
    let compared_v = if compared.is_empty() {
        rules::taxes::zero_t(c)
    } else {
        let v = sum_of(c, &compared);
        c.as_unit(v, Unit::Money)
    };
    // Hourly pay: the hourly minimum wage × the hours (ст. 3-1 Закону «Про оплату праці»).
    let (value, base, hours_total) = if hours.is_empty() {
        let mw = c.amount("minWage", min_wage, || {
            norm_source(env.ctx, engine::norms::keys::MIN_WAGE, p.first_day())
        });
        (
            rules::min_wage_topup_t(c, &mw, &share, &compared_v),
            min_wage,
            None,
        )
    } else {
        let hourly = rates::min_wage_hourly(env.ctx, p.first_day())?;
        let mw = c.amount("minWageHourly", hourly, || {
            norm_source(
                env.ctx,
                crate::payroll::model::norms::MIN_WAGE_HOURLY,
                p.first_day(),
            )
        });
        let units = sum_of(c, &hours);
        let v = rules::min_wage_topup_t(c, &mw, &units, &compared_v);
        let v = c.because(v, why::TOPUP_HOURLY);
        (v, hourly, Some(units.decimal()))
    };
    Ok(Some(EmployeeTopup {
        value,
        days,
        norm,
        base,
        hours: hours_total,
        share: share.decimal(),
        compared: compared_v.amount(),
    }))
}

/// Rebuilds the minimum wage top-up rows of the month (step 6).
pub(crate) fn rebuild_topups(
    env: &Env<'_>,
    doc: &mut Document,
    p: Period,
    min_wage: Amount,
) -> Result<()> {
    let topup_kind = env.kinds.by_code(kind_codes::MIN_WAGE_TOPUP)?.id;
    let kinds = &env.kinds;
    let rows = doc.rows_mut(T_ACCRUALS);
    // The top-up rows of the month the previous recalculation made: updated in place.
    let is_topup = |r: &Row| crate::payroll::calc::fill::is_derived_of(kinds, r, Method::Topup, p);
    let mut typed: Vec<(usize, AccrualRow)> = Vec::new();
    for (i, r) in rows.iter().enumerate() {
        if !is_topup(r)?
            && let Some(a) = AccrualRow::from_row(r, p)?
        {
            typed.push((i, a));
        }
    }
    let mut inserts: Vec<(Id, AccrualRow)> = Vec::new();
    for emp in employees_in_order(&typed.iter().map(|(_, r)| r.clone()).collect::<Vec<_>>()) {
        let mut c = Calc::off();
        let Some(t) = employee_topup_t(&mut c, env, &typed, emp, p, min_wage)? else {
            continue;
        };
        let topup = t.value.amount();
        if topup.is_positive() {
            let mut row = AccrualRow::new(Ref::new(emp), Ref::new(topup_kind), p, topup);
            row.days = t.days;
            row.norm_days = t.norm;
            row.base = Some(t.base);
            row.note = match t.hours {
                Some(h) => format!(
                    "Мінімальна зарплата {} за годину × {} год = {} мінус заробіток {}",
                    fmt_amount(t.base),
                    h.normalize(),
                    fmt_amount(Amount::new(t.base.decimal() * h)),
                    fmt_amount(t.compared)
                ),
                None => format!(
                    "Мінімальна зарплата {} за відпрацьований час {} мінус заробіток {}",
                    fmt_amount(min_wage),
                    fmt_amount(Amount::new(min_wage.decimal() * t.share)),
                    fmt_amount(t.compared)
                ),
            };
            inserts.push((emp, row));
        }
    }
    crate::payroll::calc::fill::place_derived(rows, &is_topup, inserts, TOPUP_RULE)?;
    Ok(())
}

/// The rule of the top-up rows (their origin: derived by the recalculation).
const TOPUP_RULE: &str = "payroll.min_wage_topup";

/// The traces of the numbers that the recalculation sets in the accruals (only while the platform
/// records, [`Explain::is_on`]), on the final table: the amount of each salary row
/// (`payroll.salary_by_days`, the cells of the row) and of each top-up row of the month
/// (`payroll.min_wage_topup`, the cells of the employee's rows). The same functions give the
/// numbers in [`round_rows`] and [`rebuild_topups`]; here they are computed again on the current
/// rows, and the amount is written from the traced value.
pub(crate) fn put_row_traces(
    ex: Explain<'_>,
    env: &Env<'_>,
    doc: &mut Document,
    p: Period,
    min_wage: Amount,
) -> Result<()> {
    if !ex.is_on() {
        return Ok(());
    }
    let kinds = &env.kinds;
    let mut bases = RowBasis::new(env, p);
    for (i, row) in doc.rows_mut(T_ACCRUALS).iter_mut().enumerate() {
        if !kinds
            .of_row(row)?
            .is_some_and(|k| k.method == Method::Salary)
        {
            continue;
        }
        let basis = bases.of(row)?;
        let mut c = ex.calc();
        if let Some(v) = salary_row_t(&mut c, row, i, basis) {
            row.write(AccrualLine::F.amount, v.amount());
            ex.put(
                || Subject::cell(T_ACCRUALS, i, AccrualLine::F.amount.name()),
                c.finish(rule::SALARY_BY_DAYS, &v),
            );
        }
    }
    let rows = doc.rows(T_ACCRUALS);
    let is_topup = |r: &Row| -> Result<bool> {
        Ok(kinds.of_row(r)?.is_some_and(|k| k.method == Method::Topup)
            // saturate: a row without its own action period acts in the month of its document
            && r.read(AccrualLine::F.action_period)?.unwrap_or(p) == p)
    };
    let mut typed: Vec<(usize, AccrualRow)> = Vec::new();
    let mut topups: Vec<(usize, Id)> = Vec::new();
    for (i, r) in rows.iter().enumerate() {
        if is_topup(r)? {
            // A top-up row without an employee tops up nobody.
            if let Some(e) = r.read(AccrualLine::F.employee)? {
                topups.push((i, e.id()));
            }
        } else if let Some(a) = AccrualRow::from_row(r, p)? {
            typed.push((i, a));
        }
    }
    for (i, emp) in topups {
        let mut c = ex.calc();
        let Some(t) = employee_topup_t(&mut c, env, &typed, emp, p, min_wage)? else {
            continue;
        };
        if !t.value.is_positive() {
            continue;
        }
        let v = t.value.clone();
        doc.rows_mut(T_ACCRUALS)[i].write(AccrualLine::F.amount, v.amount());
        ex.put(
            || Subject::cell(T_ACCRUALS, i, AccrualLine::F.amount.name()),
            c.finish(rule::MIN_WAGE_TOPUP, &v),
        );
    }
    Ok(())
}

pub(crate) fn round_rows(env: &Env<'_>, doc: &mut Document, p: Period) -> Result<()> {
    let f = AccrualLine::F;
    let mut bases = RowBasis::new(env, p);
    // A row without its month of action acts in the month of the document: the readers take it so
    // (`AccrualLine::action_period`), the row keeps what the accountant entered.
    for row in doc.rows_mut(T_ACCRUALS) {
        let Some(kind) = env.kinds.of_row(row)? else {
            continue;
        };
        // A row with blank days has 0 days.
        let days = row.read_or_default(f.days)?;
        match kind.method {
            // An hourly salary row keeps hours × tariff; a salary row gets the salary for the
            // worked days (by the pay system of the terms).
            Method::Salary => {
                let basis = bases.of(row)?;
                if let Some(v) = salary_row_t(&mut Calc::off(), row, 0, basis) {
                    row.write(f.amount, v.amount());
                }
            }
            // Maternity parts are split so that they add up to the total (the last month takes the
            // rest); hours-based rows keep their amount.
            Method::Maternity => {}
            // The methods paid by an average ([`Method::is_average`]) but the maternity benefit.
            Method::Vacation
            | Method::SickEmployer
            | Method::SickPfu
            | Method::Compensation
            | Method::AverageOther => {
                if let Some(base) = row.read(f.base)? {
                    let percent = row
                        .read(f.percent)?
                        // saturate: a row without its own percentage is 100 %
                        .map_or(dec!(100), Percent::value);
                    // A row based on an average is computed from the unrounded daily average of
                    // Порядок № 1266 or № 100 (`base` shows it to the kopeck). It keeps its amount
                    // as long as the amount agrees with `base`, days and percent.
                    let keep =
                        // A blank amount does not agree with the base, so the row is computed
                        // again.
                        row.read(f.amount)?.is_some_and(|a| {
                            rules::agrees_with_kopeck_daily(a, base, days, percent)
                        });
                    if !keep {
                        row.write(f.amount, rules::average_pay(base, days, percent));
                    }
                }
            }
            // The other rows keep the amount they have.
            Method::Topup
            | Method::Retro
            | Method::Benefit
            | Method::AdvanceOffset
            | Method::Indexation
            | Method::Gph
            | Method::Overtime
            | Method::Night
            | Method::Evening
            | Method::Weekend
            | Method::Allowance
            | Method::Severance
            | Method::Idle
            | Method::Manual
            | Method::DelayCompensation
            | Method::ForcedAbsence
            | Method::LowerPaidDifference => {}
        }
    }
    Ok(())
}
