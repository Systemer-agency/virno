//! The idle time the timesheet brought after the payroll of its month.
//!
//! The salary of the idle days is accrued — and may be paid — in full, while two thirds of it are
//! due (КЗпП ч. 1 ст. 113). The next payroll takes nothing back by itself: ст. 127 КЗпП allows a
//! deduction only in the cases of the law, and a late timesheet is not a counting mistake. The
//! program shows the calculation ([`IdleOverpayment`]: the notice of the payroll and of the step
//! «Перевірка зарплати») and waits for the decision of the accountant in the row of the timesheet
//! («Переплата за дні простою»):
//!
//! * none — the payroll of a later month changes nothing for the month of the idle time;
//! * «Утримується за згодою працівника» — the salary of the idle days is reversed by the
//!   recalculation of the past month ([`super::retro::retro_rows`]) and the pay for the idle time
//!   is accrued, both with the month of action of the idle time;
//! * «Залишено працівникові» — the salary of the idle days becomes the pay for the idle time in the
//!   same amount, the regular allowances of those days stay as they are: the income and the taxes
//!   stay (how to show an overpayment that is left is
//!   unverified).

use engine::prelude::*;
use engine::typed::AnyDocRef;
use kernel::Hours;
use kernel::trace::Source;

use crate::hr::OverpaymentDecision;
use crate::hr::{Employee, SheetHours, Timeline};
use crate::payroll::calc::allowances::Allowances;
use crate::payroll::calc::late::Late;
use crate::payroll::calc::rows::idle_rows;
use crate::payroll::calc::salary::{RowTraces, calc_of, month_due};
use crate::payroll::calc::{AccrualRow, Env, PayrollDocs};
use crate::payroll::domain::rules;
use crate::payroll::domain::rules::pay_reasons as why;
use crate::payroll::explain::salary as rule;
use crate::payroll::model::catalogs::accrual_kind::kind_codes;
use crate::payroll::model::rates::Rates;
use crate::payroll::registers::payroll_accruals::{ACCRUALS, AccrualFact, employee_accrual_facts};

/// The idle days of the timesheet that are working days of the schedule of the employee, with their
/// hours by the schedule.
fn idle_days(
    env: &Env<'_>,
    emp: &Employee,
    tl: &Timeline,
    p: Period,
) -> Result<Vec<(Date, Hours)>> {
    let dates = env.sheets(p)?.timesheets.idle(&emp.id, p);
    if dates.is_empty() {
        return Ok(Vec::new());
    }
    let sch = env.schedules(&emp.id)?;
    let mut out = Vec::new();
    for (from, to, terms) in tl.clip(p.first_day(), p.last_day()) {
        for d in dates.iter().copied().filter(|d| from <= *d && *d <= to) {
            let plan = sch.day(&env.cal, emp, tl, d);
            if plan.is_working() {
                out.push((d, Hours::new(plan.hours.value() * terms.rate.value())));
            }
        }
    }
    Ok(out)
}

/// The worked days of the timesheet the salary by days takes: with the idle days while they are
/// counted as worked ([`Env::with_idle_as_worked`]).
pub(crate) fn salary_days(
    env: &Env<'_>,
    emp: &Employee,
    tl: &Timeline,
    p: Period,
) -> Result<Option<u32>> {
    let Some(worked) = env.sheets(p)?.timesheets.worked(&emp.id, p) else {
        return Ok(None);
    };
    if !env.is_idle_as_worked(&emp.id, p) {
        return Ok(Some(worked));
    }
    let idle = u32::try_from(idle_days(env, emp, tl, p)?.len())
        .map_err(|e| Error::internal(format!("дні простою: {e}")))?;
    Ok(Some(worked + idle))
}

/// The hours of the timesheet the salary by hours takes, as [`salary_days`].
pub(crate) fn salary_hours(
    env: &Env<'_>,
    emp: &Employee,
    tl: &Timeline,
    p: Period,
) -> Result<Option<SheetHours>> {
    let mut hours = env.sheet_hours(&emp.id, p)?;
    if let Some(h) = &mut hours
        && env.is_idle_as_worked(&emp.id, p)
    {
        for (d, plan) in idle_days(env, emp, tl, p)? {
            *h.worked_by_date.entry(d).or_default() += plan.value();
        }
    }
    Ok(hours)
}

/// The accruals of the employee and the payrolls they come from, as the recalculation of past months
/// takes them ([`super::retro::retro_rows`]), with what the payrolls accrued by documents.
pub(crate) type Accrued<'a> = (&'a Late, &'a [AccrualFact], &'a PayrollDocs);

/// The idle time of a past month against the salary accrued for its days.
struct IdleMonth {
    /// The salary accrued for the idle days: what the timesheet takes off it, within what was in
    /// fact accrued above the due (a payroll that knew the days were not worked accrued nothing).
    accrued: Amount,
    /// The regular allowances accrued for the idle days ([`Allowances::idle_excess`]).
    allowances: Amount,
    /// The pay for the idle time by the law and the policy.
    rows: Vec<(AccrualRow, RowTraces)>,
    decision: Option<OverpaymentDecision>,
}

impl IdleMonth {
    /// `None`: a month without idle days on the working days of the schedule.
    fn of(
        env: &Env<'_>,
        emp: &Employee,
        tl: &Timeline,
        a: Period,
        (late, facts, docs): Accrued<'_>,
        on: bool,
    ) -> Result<Option<Self>> {
        if idle_days(env, emp, tl, a)?.is_empty() {
            return Ok(None);
        }
        let due = month_due(env, emp, tl, a, facts, docs)?;
        let as_worked =
            env.with_idle_as_worked(&emp.id, &[a], || month_due(env, emp, tl, a, facts, docs))?;
        let accrued = (as_worked.due() - due.due())
            .min(due.accrued - due.due())
            .max(Amount::ZERO);
        let salary = env.kinds.by_code(kind_codes::SALARY)?.id;
        Ok(Some(IdleMonth {
            accrued,
            allowances: Allowances::load(env, (emp, tl), salary, false)?.idle_excess(late, a)?,
            // A month of idle days alone has the norm only of the salary with them.
            rows: idle_rows(env, emp, tl, a, as_worked.norm, on)?,
            decision: env.sheets(a)?.timesheets.idle_overpayment(&emp.id, a),
        }))
    }

    fn due(&self) -> Amount {
        self.rows.iter().map(|(r, _)| r.amount).sum()
    }

    /// Accrued more than is due, and the accountant has not decided what becomes of it.
    fn waits(&self) -> bool {
        self.decision.is_none() && self.accrued + self.allowances > self.due()
    }
}

/// The past months of the payroll whose idle time waits for the decision of the accountant: the
/// recalculation leaves their salary as it was accrued.
pub(crate) fn waiting_months(
    env: &Env<'_>,
    emp: &Employee,
    tl: &Timeline,
    accrued: Accrued<'_>,
) -> Result<Vec<Period>> {
    let mut out = Vec::new();
    let late = accrued.0;
    for &a in late.months() {
        // The kind is asked for only where there is idle time to pay.
        if IdleMonth::of(env, emp, tl, a, accrued, false)?.is_some_and(|m| m.waits())
            && !late.has_kind(emp, a, env.kinds.by_code(kind_codes::IDLE)?)
        {
            out.push(a);
        }
    }
    Ok(out)
}

/// The past months of the payroll whose overpayment for the idle time the accountant left to the
/// employee: the regular allowances of those days stay too.
pub(crate) fn left_months(
    env: &Env<'_>,
    late: &Late,
    emp: &Employee,
    tl: &Timeline,
) -> Result<Vec<Period>> {
    let mut out = Vec::new();
    for &a in late.months() {
        if env.sheets(a)?.timesheets.idle_overpayment(&emp.id, a)
            == Some(OverpaymentDecision::LeftToEmployee)
            && !idle_days(env, emp, tl, a)?.is_empty()
        {
            out.push(a);
        }
    }
    Ok(out)
}

/// The pay for the idle time of the past month `a`: none while it waits for the decision.
pub(crate) fn late_rows(
    env: &Env<'_>,
    emp: &Employee,
    tl: &Timeline,
    a: Period,
    accrued: Accrued<'_>,
    on: bool,
) -> Result<Vec<(AccrualRow, RowTraces)>> {
    let Some(m) = IdleMonth::of(env, emp, tl, a, accrued, on)? else {
        return Ok(Vec::new());
    };
    if m.waits() {
        return Ok(Vec::new());
    }
    let due = m.due();
    let mut rows = m.rows;
    match m.decision {
        Some(OverpaymentDecision::LeftToEmployee) if m.accrued > due => {
            let weights: Vec<Amount> = rows.iter().map(|(r, _)| r.amount).collect();
            for ((row, traces), amount) in rows
                .iter_mut()
                .zip(rules::split_by_weights(m.accrued, &weights))
            {
                // The amount is not the share of the salary any more: it is the salary accrued.
                *traces = left_traces(amount, on);
                row.note = format!(
                    "Простій не з вини працівника (ст. 113 КЗпП): оклад {} грн, уже нарахований за ці дні, лишається оплатою простою — переплату залишено працівникові (рішення в табелі)",
                    kernel::format_amount_ua(amount)
                );
                row.amount = amount;
            }
        }
        Some(OverpaymentDecision::LeftToEmployee | OverpaymentDecision::WithheldByConsent)
        | None => {}
    }
    Ok(rows)
}

/// The explanation of the pay for the idle time that is the salary accrued for its days.
fn left_traces(amount: Amount, on: bool) -> RowTraces {
    let mut c = calc_of(on);
    let v = c.amount("accruedSalary", amount, || Source::register(ACCRUALS));
    let v = c.because(v, why::IDLE_LEFT_TO_EMPLOYEE);
    c.finish(rule::IDLE_PAY, &v)
        .map(|t| vec![("amount", t)])
        // saturate: the calculation without its explanation (off) gives the row no traces
        .unwrap_or_default()
}

/// What the timesheet posted after the payroll of the month says about the salary of the idle days.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct IdleOverpayment {
    pub employee: Id,
    pub name: String,
    pub month: Period,
    /// The timesheet with the idle days.
    pub sheet: Option<Id>,
    pub days: Vec<Date>,
    /// The salary accrued for the idle days.
    pub accrued: Amount,
    /// The regular allowances accrued for them.
    pub allowances: Amount,
    /// The pay due for them (ч. 1 ст. 113 КЗпП).
    pub due: Amount,
    /// The overpayment without the taxes withheld from it.
    pub net: Amount,
}

impl IdleOverpayment {
    /// The idle time of the months of `late` that waits for the decision, of the employee; the
    /// accruals are those of the posted payrolls without the document `exclude`.
    pub(crate) fn of(
        env: &Env<'_>,
        late: &Late,
        docs: &PayrollDocs,
        emp: &Employee,
        exclude: Option<AnyDocRef>,
    ) -> Result<Vec<Self>> {
        let mut out = Vec::new();
        let sheets = |a: Period| -> Result<bool> {
            Ok(!env.sheets(a)?.timesheets.idle(&emp.id, a).is_empty())
        };
        let mut idle = false;
        for &a in late.months() {
            idle |= sheets(a)?;
        }
        if emp.employment.is_contractor() || !idle {
            return Ok(out);
        }
        let tl = Timeline::load(env.ctx, &env.org, emp)?;
        let facts = employee_accrual_facts(
            env.ctx,
            &env.org,
            emp.reference(),
            MomentBound::end_of_day(kernel::dates::OPEN_END),
            exclude,
        )?;
        for a in waiting_months(env, emp, &tl, (late, &facts, docs))? {
            let Some(m) = IdleMonth::of(env, emp, &tl, a, (late, &facts, docs), false)? else {
                continue;
            };
            let over = m.accrued + m.allowances - m.due();
            let rates = Rates::of_month(env.ctx, &env.org, a)?;
            // saturate: no rate of a Дія Сіті specialist — the general one is the rule (п. 167.1 ПКУ)
            let pdfo = rates.diia_percent_for(emp).unwrap_or(rates.pdfo_rate);
            let net = over
                - over.percent(pdfo, kernel::Rounding::Kopeck)
                - over.percent(rates.military_levy_rate, kernel::Rounding::Kopeck);
            out.push(IdleOverpayment {
                employee: emp.id,
                name: emp.name.clone(),
                month: a,
                sheet: env.sheet_hours(&emp.id, a)?.and_then(|s| s.doc),
                days: idle_days(env, emp, &tl, a)?
                    .into_iter()
                    .map(|(d, _)| d)
                    .collect(),
                accrued: m.accrued,
                allowances: m.allowances,
                due: m.due(),
                net,
            });
        }
        Ok(out)
    }

    /// The text of the notice: the calculation and the decision to enter.
    pub(crate) fn text(&self) -> String {
        let month = self.month.label_ua();
        let n = self.days.len();
        let amount = |a: Amount| kernel::format_amount_ua(a);
        let allowances = if self.allowances.is_zero() {
            String::new()
        } else {
            format!(" і доплати за наказом {}", amount(self.allowances))
        };
        format!(
            "{}: табель за {month} проведено після розрахунку зарплати: {} — простій не з вини працівника, {n} роб. дн. За ці дні нараховано оклад {}{allowances}, належить оплата простою {} (ст. 113 КЗпП); переплата {}, на руки {}. Програма сама її не утримує (ст. 127 КЗпП): запишіть рішення в табелі, графа «Переплата за дні простою»",
            self.name,
            days_text(&self.days),
            amount(self.accrued),
            amount(self.due),
            amount(self.accrued + self.allowances - self.due),
            amount(self.net),
        )
    }
}

/// The days as spans: «28.09–30.09.2026», «14.09.2026, 28.09–30.09.2026».
fn days_text(days: &[Date]) -> String {
    let mut spans: Vec<(Date, Date)> = Vec::new();
    for &d in days {
        match spans.last_mut() {
            // The days off inside an idle time do not break it.
            Some((_, to)) if (d - *to).num_days() <= 3 && !is_gap(*to, d) => *to = d,
            _ => spans.push((d, d)),
        }
    }
    spans
        .iter()
        .map(|(from, to)| {
            if from == to {
                kernel::format_date_ua(*from)
            } else {
                format!("{}–{}", from.format("%d.%m"), kernel::format_date_ua(*to))
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// A working day of the week lies between two idle days.
fn is_gap(from: Date, to: Date) -> bool {
    use chrono::Datelike;
    from.iter_days()
        .skip(1)
        .take_while(|d| *d < to)
        .any(|d| d.weekday().number_from_monday() <= 5)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn idle_days_are_shown_as_spans() {
        let d = |day: u32| Date::from_ymd_opt(2026, 9, day).expect("a date");
        assert_eq!(days_text(&[d(28), d(29), d(30)]), "28.09–30.09.2026");
        // Friday and Monday — one idle time; a working day between — two
        assert_eq!(days_text(&[d(25), d(28)]), "25.09–28.09.2026");
        assert_eq!(days_text(&[d(21), d(23)]), "21.09.2026, 23.09.2026");
    }
}
