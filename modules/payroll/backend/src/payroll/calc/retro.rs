//! Step 2 of the month: the retroactive recalculation of the previous 12 months that already have a
//! posted payroll. The difference between what is due under the current personnel data and what was
//! accrued is accrued now, with the period of action in the past.
//! [`super::indexation::retro_indexation_rows_t`] recalculates the indexation of those months.

use engine::prelude::*;
use kernel::trace::{DocRef, Source, Value};

use crate::domain::text::fmt_amount;
use crate::hr::Employee;
use crate::hr::Timeline;
use crate::payroll::calc::salary::{MonthDue, RowTraces, calc_of, month_due_t};
use crate::payroll::calc::{AccrualRow, Env, PayrollDocs};
use crate::payroll::model::catalogs::accrual_kind::{Method, kind_codes};
use crate::payroll::registers::payroll_accruals::AccrualFact;

/// What the document being filled adds to the wage of a past month that is compared with the minimum
/// wage.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Added {
    /// All its rows: those of the accountant, the regular allowances, the extra pays.
    pub total: Amount,
    /// The rows the accountant entered (the difference for a lower-paid work).
    pub by_hand: Amount,
}

/// The rows of the recalculation of past months with, when `on`, the trace of each amount
/// (`payroll.retro_recalc`: `salary + topup − accrued`). `pending` is what the rows of this
/// document for a past month add to the wage compared with the minimum wage (the difference for a
/// lower-paid work lowers the top-up of its month).
///
/// The difference of a month is split by its cause, each part a separate row. Each absence document
/// posted after the payroll of the month (a vacation, a sick leave … entered late) gives a row
/// whose source is that document (`payroll.retro_recalc_absence`: the due with the absence less the
/// due without it). The rest (a back-dated salary order, a corrected error) is the row without a
/// source. Annex Д1 shows a decrease by its cause ([`crate::payroll::regforms::tax_calc`]): a
/// negative row only for the time of a vacation, a sickness or a maternity leave (Порядок № 4, Д1),
/// otherwise КТН 3.
pub(crate) fn retro_rows(
    env: &Env<'_>,
    emp: &Employee,
    tl: &Timeline,
    p: Period,
    (facts, docs): (&[AccrualFact], &PayrollDocs),
    pending: &dyn Fn(Period) -> Added,
    on: bool,
) -> Result<Vec<(AccrualRow, RowTraces)>> {
    let recalc_kind = env.kinds.by_code(kind_codes::RECALC)?;
    let depth = env.policy(p)?.retro_months()?;
    let mut out = Vec::new();
    for a in p.add_months(-depth).through(p.prev()) {
        if !docs.by_period.contains_key(&a) {
            continue;
        }
        let m = month_due_t(env, emp, tl, a, (facts, docs), pending(a).total, on)?;
        if !m.has_salary && m.accrued.is_zero() {
            continue;
        }
        if m.due() == m.accrued {
            continue;
        }
        let (base, steps) = causes(env, emp, tl, a, (facts, docs), pending(a).total, on, &m)?;
        let new_row = |amount: Amount| {
            let mut row = AccrualRow::new(emp.reference(), recalc_kind.reference(), a, amount);
            row.from = Some(a.first_day());
            row.to = Some(a.last_day());
            row.days = i64::from(m.worked);
            row.norm_days = Some(m.norm);
            row.base = Some(m.last_salary);
            row
        };
        // The part of the personnel data: the due without the late absences less the accrued.
        let mut c = calc_of(on);
        let salary = c.child(
            "salary",
            base.salary_trace.clone(),
            Value::money(base.salary),
        );
        let due_v = if base.topup.is_zero() {
            salary
        } else {
            let topup = c.child("topup", base.topup_trace.clone(), Value::money(base.topup));
            c.add(&salary, &topup)
        };
        let accrued = c.amount("accrued", m.accrued, || {
            let docs = m.accrued_by.iter().filter_map(|id| {
                env.ctx
                    .document(id)
                    // saturate: the source of a trace (an explanation, not a value): what cannot be read names no source
                    .ok()
                    .map(|d| DocRef::new(d.id, d.doc_type, d.number, d.date).version(d.version))
            });
            Source::register(crate::payroll::registers::payroll_accruals::ACCRUALS)
                .filter("employee", emp.id)
                .filter("actionPeriod", a)
                .documents(docs)
        });
        let diff_v = c.sub(&due_v, &accrued);
        let due = due_v.amount();
        debug_assert_eq!(due, base.due());
        let diff = diff_v.amount();
        if !diff.is_zero() {
            let mut row = new_row(diff);
            row.note = if base.topup.is_zero() {
                format!(
                    "Перерахунок за {}: належить {}, нараховано {}",
                    a.label_ua(),
                    fmt_amount(due),
                    fmt_amount(m.accrued)
                )
            } else {
                format!(
                    "Перерахунок за {}: належить {} (оклад {} + доплата до мінімальної зарплати {}), нараховано {}",
                    a.label_ua(),
                    fmt_amount(due),
                    fmt_amount(base.salary),
                    fmt_amount(base.topup),
                    fmt_amount(m.accrued)
                )
            };
            if !steps.is_empty() {
                row.note = format!(
                    "{}; без відсутностей, внесених після розрахунку зарплати за цей місяць (їх перерахунок — окремими рядками)",
                    row.note
                );
            }
            let added = pending(a);
            if added.total.is_positive() {
                // Why the top-up of the month falls.
                row.note = format!(
                    "{}; до заробітної плати для порівняння з мінімальною зарплатою додано {} цього документа (ст. 3-1 Закону «Про оплату праці»)",
                    row.note,
                    fmt_amount(added.total)
                );
                // Even with what was added the month stays below the minimum wage, so the top-up
                // absorbs it. A difference for a lower-paid work entered net of the top-up would
                // leave the worker below the previous average earnings that ст. 114 КЗпП
                // guarantees, so the note says so.
                if added.by_hand.is_positive() && base.topup.is_positive() {
                    row.note = format!(
                        "{}. Увага: і з цією сумою заробітна плата за {} нижча за мінімальну — доплата до мінімальної зарплати лишається {}. Різницю за нижчеоплачувану роботу (ст. 114 КЗпП) вводять повністю — попередній середній заробіток мінус фактичний, без доплати до мінімальної зарплати: її програма перераховує сама",
                        row.note,
                        a.label_ua(),
                        fmt_amount(base.topup)
                    );
                }
            }
            let traces = c
                .finish(crate::payroll::explain::salary::RETRO_RECALC, &diff_v)
                .into_iter()
                .map(|t| ("amount", t))
                .collect();
            out.push((row, traces));
        }
        // A row by each late absence: the due with it less the due before it.
        let mut before = &base;
        for (doc, with) in &steps {
            let mut c = calc_of(on);
            let salary = c.child(
                "salary",
                with.salary_trace.clone(),
                Value::money(with.salary),
            );
            let due_v = if with.topup.is_zero() {
                salary
            } else {
                let topup = c.child("topup", with.topup_trace.clone(), Value::money(with.topup));
                c.add(&salary, &topup)
            };
            let salary_b = c.child(
                "salaryBefore",
                before.salary_trace.clone(),
                Value::money(before.salary),
            );
            let before_v = if before.topup.is_zero() {
                salary_b
            } else {
                let topup_b = c.child(
                    "topupBefore",
                    before.topup_trace.clone(),
                    Value::money(before.topup),
                );
                c.add(&salary_b, &topup_b)
            };
            let diff_v = c.sub(&due_v, &before_v);
            let diff = diff_v.amount();
            before = with;
            if diff.is_zero() {
                continue;
            }
            let mut row = new_row(diff);
            row.source = Some(*doc);
            let title = env
                .ctx
                .document_title(doc)?
                // saturate: a text: an absent title or note shows empty
                .unwrap_or_else(|| "документ відсутності".to_string());
            row.note = format!(
                "Перерахунок за {} через «{title}», проведений після розрахунку зарплати за цей місяць: належить {} замість {}",
                a.label_ua(),
                fmt_amount(due_v.amount()),
                fmt_amount(before_v.amount())
            );
            let traces = c
                .finish(
                    crate::payroll::explain::salary::RETRO_RECALC_ABSENCE,
                    &diff_v,
                )
                .into_iter()
                .map(|t| ("amount", t))
                .collect();
            out.push((row, traces));
        }
    }
    Ok(out)
}

/// The causes of the difference of month `a`, by document: the due of the month without the
/// absences the posted payroll of the month did not know about (the late ones), and the due after
/// adding each of them in turn (in the order of the timeline). An absence is late if the recorded
/// time did not subtract it, whatever the date of the document: an order of 25.09 on a leave of
/// 29–30.09 posted after the payroll of September is late. The absences of the month are tried one
/// by one (those after the payroll in the timeline first, then the latest), and one is late when
/// without it the worked days rise and stay within the recorded ones; the late ones together must
/// give back the recorded days. There is no split (only the due of the month itself and no steps)
/// when the recorded worked time did not change, or when no set of absences gives it back (a
/// timesheet, a hire date). Such a change is not a recalculation «у зв'язку з відпусткою,
/// тимчасовою непрацездатністю, … вагітністю та пологами», which the Порядок allows to be negative.
#[expect(
    clippy::too_many_arguments,
    reason = "the inputs of `month_due_t` and its result for the month"
)]
fn causes(
    env: &Env<'_>,
    emp: &Employee,
    tl: &Timeline,
    a: Period,
    (facts, docs): (&[AccrualFact], &PayrollDocs),
    pending: Amount,
    on: bool,
    m: &MonthDue,
) -> Result<(MonthDue, Vec<(Id, MonthDue)>)> {
    let whole = || Ok((m.clone(), Vec::new()));
    let Some((known, accrued_at)) = recorded_time(env, emp, a, facts, docs)? else {
        return whole();
    };
    if known == m.worked {
        return whole();
    }
    let mut tried: Vec<(bool, Moment, Id)> = Vec::new();
    for x in env
        .absences(&emp.id)?
        .of(&emp.id)
        .filter(|x| x.from <= a.last_day() && a.first_day() <= x.to)
    {
        if tried.iter().any(|(_, _, d)| *d == x.doc) {
            continue;
        }
        let at = env.ctx.document(&x.doc)?.moment();
        tried.push((at > accrued_at, at, x.doc));
    }
    // After the payroll of the month first, then the latest.
    tried.sort_by_key(|x| std::cmp::Reverse((x.0, x.1)));
    let mut late: Vec<(Moment, Id)> = Vec::new();
    let mut worked = m.worked;
    for (_, at, id) in tried {
        let mut without: Vec<Id> = late.iter().map(|(_, d)| *d).collect();
        without.push(id);
        let w = env
            .without_absences(&without, || {
                month_due_t(env, emp, tl, a, (facts, docs), pending, false)
            })?
            .worked;
        if worked < w && w <= known {
            late.push((at, id));
            worked = w;
        }
        if worked == known {
            break;
        }
    }
    if worked != known {
        return whole();
    }
    late.sort();
    let ids: Vec<Id> = late.iter().map(|(_, d)| *d).collect();
    let due_without = |k: usize| {
        env.without_absences(&ids[k..], || {
            month_due_t(env, emp, tl, a, (facts, docs), pending, on)
        })
    };
    let base = due_without(0)?;
    if base.worked != known {
        return whole();
    }
    let mut steps = Vec::new();
    for (k, id) in ids.iter().enumerate() {
        let with = if k + 1 == ids.len() {
            m.clone()
        } else {
            due_without(k + 1)?
        };
        steps.push((*id, with));
    }
    Ok((base, steps))
}

/// The worked days of month `a` that the posted payroll recorded for the employee, and the moment
/// of the latest document that accrued it. The days come from the recalculation in the latest such
/// document after the payroll of the month (its rows carry the worked days of the month at that
/// time), else from the days of the salary rows of the month. `None` if no salary of the month was
/// accrued.
fn recorded_time(
    env: &Env<'_>,
    emp: &Employee,
    a: Period,
    facts: &[AccrualFact],
    docs: &PayrollDocs,
) -> Result<Option<(u32, Moment)>> {
    let mut salary_days: i64 = 0;
    let mut salary_at: Option<Moment> = None;
    let mut retro: Option<(Moment, i64)> = None;
    let mut moments: std::collections::BTreeMap<Id, Moment> = std::collections::BTreeMap::new();
    for f in facts
        .iter()
        .filter(|f| f.employee == emp.id && f.action == a && docs.ids.contains(&f.recorder))
    {
        let Some(k) = env.kinds.get(&f.kind) else {
            continue;
        };
        let at = match moments.get(&f.recorder) {
            Some(at) => *at,
            None => {
                let at = env.ctx.document(&f.recorder)?.moment();
                moments.insert(f.recorder, at);
                at
            }
        };
        match k.method {
            Method::Salary => {
                salary_days += f.days;
                // Keeps the latest of the salary documents (`None` is less than any moment).
                salary_at = salary_at.max(Some(at));
            }
            Method::Retro if retro.is_none_or(|(r, _)| at > r) => {
                retro = Some((at, f.days));
            }
            Method::Retro
            | Method::Vacation
            | Method::SickEmployer
            | Method::SickPfu
            | Method::Compensation
            | Method::Topup
            | Method::Benefit
            | Method::AdvanceOffset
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
            | Method::LowerPaidDifference => {}
        }
    }
    let (days, at) = match (retro, salary_at) {
        (Some((at, days)), _) => (days, at),
        (None, Some(at)) => (salary_days, at),
        (None, None) => return Ok(None),
    };
    let worked = u32::try_from(days.max(0)).map_err(|e| {
        Error::internal(format!(
            "відпрацьовані дні місяця {} ({days}): {e}",
            a.label_ua()
        ))
    })?;
    Ok(Some((worked, at)))
}
