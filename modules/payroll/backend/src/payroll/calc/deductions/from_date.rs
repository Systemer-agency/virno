//! An employee's earnings for the time from a deduction order's «Утримувати з» date
//! ([`rows_from`]), and the bases of a deduction in a share or a percentage of them
//! ([`FromBases`]).
//!
//! The field means that a deduction in a share or a percentage of the earnings is computed from the
//! earnings for the time from this date. Alimony is awarded «від дня пред'явлення позову» (СК
//! ст. 191 ч. 1), and its arrears are computed from the earnings «який платник аліментів одержував
//! за час» (СК ст. 195 ч. 1). The writ withholds nothing from the earnings for the time before the
//! date (КЗпП ст. 127 ч. 1: deductions only in the cases of the law). When the writ covers the
//! whole month, the accountant sets the first day of the month.
//!
//! The part of each accrual earned from the date:
//! * the salary: what is left of the row after the salary of its days before the date
//!   ([`salary_in_range`] of those days: the working days of the calendar less the absences), so a
//!   timesheet that cut days off the end of the month cuts them off the part from the date; the
//!   offset of the first half of the month: the same, for the salary of the first half;
//! * an accrual with its own period (a vacation, a sick leave, a recalculation of a month): in
//!   proportion to its days from the date, counted as the row counts them (working days, calendar
//!   days without the holidays or calendar days); a period bonus by its calendar days;
//! * the indexation and the top-up to the minimum wage of the month of the date: like the salary of
//!   that month (they follow the time worked);
//! * a one-off accrual without a period: by the date it is accrued on. In a month of action before
//!   the month of the date, nothing; after it, all; in the month of the date, all when its document
//!   is dated on or after the date, otherwise nothing.
//!
//! A fixed sum (alimony in a fixed sum, the monthly part of a debt) and the guaranteed minimum of
//! the children are monthly amounts, so this module does not split them (the open question of the
//! report of 27.11.2026).

use chrono::NaiveDate;

use super::*;
use crate::hr::{Calendar, Timeline, calendar_days};
use crate::payroll::calc::salary::salary_in_range;
use crate::payroll::model::catalogs::accrual_kind::{Method, kind_codes};

/// The accrual rows of a payment and the date of its document: a one-off accrual without its own
/// period is earned on that date.
pub(super) type RowsOn<'r> = (&'r [AccrualRow], NaiveDate);

/// Whether an order takes a share or a percentage of the earnings (so its base depends on the
/// «Утримувати з» date): alimony as a share, a writ in a share or a percentage, the trade union
/// dues.
pub(super) fn of_earnings(o: &DeductionOrder) -> bool {
    matches!(
        o.kind,
        DeductionKind::AlimonyShare | DeductionKind::UnionDues
    ) || matches!(o.method, DeductionMethod::Share | DeductionMethod::Percent)
}

/// Whether an employee's rows may hold earnings for the time before `from`, checked without the
/// calendar: by the first day of the period of a row, otherwise of its month of action or its
/// document.
pub(super) fn starts_before(groups: &[RowsOn<'_>], emp: Id, from: NaiveDate) -> bool {
    groups.iter().any(|(rows, on)| {
        rows.iter().filter(|r| r.employee == emp).any(|r| {
            let first = match (r.from, r.bonus_from) {
                (Some(f), _) | (None, Some(f)) => f,
                (None, None) => r.action.first_day().min(*on),
            };
            first < from
        })
    })
}

/// The employee and the employment of the salary rows cut by the date, read on the first such row.
struct Staff {
    emp: Employee,
    tl: Timeline,
}

/// The salary of the days `range` of month `p` by the calendar and the absences (no timesheet).
fn salary_of_days(
    env: &Env<'_>,
    staff: &Staff,
    kind: Id,
    p: Period,
    range: (NaiveDate, NaiveDate),
) -> Result<Amount> {
    Ok(salary_in_range(env, kind, &staff.emp, &staff.tl, p, range, None, false)?.total)
}

/// The rows of employee `emp` of `groups` with only the amounts earned from `from` (see the module
/// docs), in their order; a row earned wholly before the date gets the amount zero.
pub(super) fn rows_from(
    env: &Env<'_>,
    emp: Id,
    from: NaiveDate,
    groups: &[RowsOn<'_>],
) -> Result<Vec<AccrualRow>> {
    let month = Period::of(from);
    let mut staff: Option<Staff> = None;
    let staff_of = |staff: &mut Option<Staff>| -> Result<()> {
        if staff.is_none() {
            let e = Employee::load(env.ctx, &emp)?;
            let tl = Timeline::load(env.ctx, &env.org, &e)?;
            *staff = Some(Staff { emp: e, tl });
        }
        Ok(())
    };
    // The indexation and the top-up follow the salary of the month of the date, kept here whole and
    // from the date.
    let (mut salary, mut salary_from) = (Amount::ZERO, Amount::ZERO);
    let mut follow: Vec<usize> = Vec::new();
    let mut out: Vec<AccrualRow> = Vec::new();
    for (rows, on) in groups {
        for r in rows.iter().filter(|r| r.employee == emp) {
            let method = env.kinds.get(&r.kind).map(|k| k.method);
            let part = match (method, r.from, r.to) {
                (Some(Method::Salary), Some(f), Some(t)) => {
                    let part = if from <= f {
                        r.amount
                    } else if t < from {
                        Amount::ZERO
                    } else {
                        staff_of(&mut staff)?;
                        let before = match (&staff, from.pred_opt()) {
                            (Some(s), Some(last)) => {
                                salary_of_days(env, s, r.kind, r.action, (f, last))?
                            }
                            _ => Amount::ZERO,
                        };
                        (r.amount - before).max_of(Amount::ZERO).min_of(r.amount)
                    };
                    if r.action == month {
                        salary += r.amount;
                        salary_from += part;
                    }
                    part
                }
                (Some(Method::AdvanceOffset), _, _) => {
                    // The salary of the first half of the month is accrued by its own document;
                    // this takes the part of it earned from the date.
                    let (first, last) = (r.action.first_day(), r.action.last_day());
                    let part = if from <= first {
                        r.amount
                    } else if last < from {
                        Amount::ZERO
                    } else {
                        staff_of(&mut staff)?;
                        let kind = env.kinds.by_code(kind_codes::SALARY)?.id;
                        let before = match (&staff, from.pred_opt()) {
                            (Some(s), Some(day)) => {
                                salary_of_days(env, s, kind, r.action, (first, day))?
                            }
                            _ => Amount::ZERO,
                        };
                        // The offset is negative: minus what of the first half is left after the
                        // days before the date.
                        -((-r.amount) - before).max_of(Amount::ZERO)
                    };
                    if r.action == month {
                        salary += r.amount;
                        salary_from += part;
                    }
                    part
                }
                (_, Some(f), Some(t)) => period_part(&env.cal, r, f, t, from),
                (Some(Method::Indexation | Method::Topup), None, None)
                    if r.bonus_from.is_none() && r.action == month =>
                {
                    follow.push(out.len());
                    r.amount
                }
                _ => match (r.bonus_from, r.bonus_to) {
                    (Some(f), Some(t)) => calendar_part(r.amount, f, t, from),
                    _ if r.action < month => Amount::ZERO,
                    _ if r.action > month => r.amount,
                    // A one-off accrual in the month of the date is judged by the date of its
                    // document.
                    _ if *on >= from => r.amount,
                    _ => Amount::ZERO,
                },
            };
            out.push(with_amount(r, part));
        }
    }
    for i in follow {
        let r = &out[i];
        let part = if salary.is_positive() {
            Amount::new(r.amount.decimal() * salary_from.decimal() / salary.decimal())
        } else {
            calendar_part(r.amount, month.first_day(), month.last_day(), from)
        };
        out[i] = with_amount(&out[i], part);
    }
    Ok(out)
}

/// The row with its amount set to `part`, and its exempt part in the same proportion.
fn with_amount(r: &AccrualRow, part: Amount) -> AccrualRow {
    let mut row = r.clone();
    if part != r.amount {
        row.exempt = if r.amount.is_zero() {
            Amount::ZERO
        } else {
            Amount::new(r.exempt.decimal() * part.decimal() / r.amount.decimal())
        };
        row.amount = part;
    }
    row
}

/// `amount × part / whole` rounded to the kopeck (the product by a whole number of days is exact,
/// one rounding); `amount` for a zero whole.
fn in_proportion(amount: Amount, part: u32, whole: u32) -> Amount {
    amount
        .mul_dec(part.into())
        .div_dec(whole.into())
        // saturate: `div_dec` is `None` only for a zero divisor — a period of no days has nothing
        // to split, the row is whole; the callers count the days first and never pass a zero
        .unwrap_or(amount)
}

/// The part of `amount` of the calendar days `from_day..=to` of the period `f..=t` from `from`.
fn calendar_part(amount: Amount, f: NaiveDate, t: NaiveDate, from: NaiveDate) -> Amount {
    if from <= f {
        return amount;
    }
    if t < from {
        return Amount::ZERO;
    }
    let whole = calendar_days(f, t);
    if whole == 0 {
        return amount;
    }
    in_proportion(amount, calendar_days(from, t), whole)
}

/// The part of an accrual for the period `f..=t` earned from `from`: in proportion to its days,
/// counted as the row counts them — the working days, the calendar days without the holidays (a
/// vacation, ст. 5 Закону «Про відпустки») or the calendar days.
fn period_part(
    cal: &Calendar,
    r: &AccrualRow,
    f: NaiveDate,
    t: NaiveDate,
    from: NaiveDate,
) -> Amount {
    if from <= f {
        return r.amount;
    }
    if t < from {
        return Amount::ZERO;
    }
    // A row without a positive count of days (none given, or the negative days of a storno) is
    // split by its calendar days.
    let Ok(days @ 1..) = u32::try_from(r.days) else {
        return calendar_part(r.amount, f, t, from);
    };
    let all = calendar_days(f, t);
    let (whole, part) = if days == cal.working_days(f, t) && days != all {
        (days, cal.working_days(from, t))
    } else if days == cal.days_without_holidays(f, t) && days != all {
        (days, cal.days_without_holidays(from, t))
    } else {
        return calendar_part(r.amount, f, t, from);
    };
    in_proportion(r.amount, part, whole)
}

/// The reason of a base from the date «Утримувати з» (`payroll.deduction_base`).
pub(super) fn from_reason(from: NaiveDate) -> impl FnOnce() -> Reason {
    move || Reason::new(r::DEDUCTION_BASE_FROM_START).param("from", from)
}

/// The bases of the orders of one payment to an employee, for the time from the «Утримувати з» date
/// of an order: the alimony base after the taxes attributable to it, the earnings after the taxes
/// and the accrued earnings, with their traces (`payroll.deduction_base`).
pub(super) struct FromBases {
    pub alimony: (Amount, Option<Trace>),
    pub net: (Amount, Option<Trace>),
    pub accrued: (Amount, Option<Trace>),
}

/// The payment's inputs from which the bases from the date are taken: the taxes of the payment as
/// operands, its accrued earnings and taxable income as operands, and the rows of the accruals.
pub(super) struct PaymentInputs<'a> {
    pub ex: Explain<'a>,
    pub emp: Id,
    /// The number of the employee's accrual rows in the payment, and how many of them are in the
    /// alimony base (the sources of the operands).
    pub rows: usize,
    pub alimony_rows: usize,
}

impl PaymentInputs<'_> {
    /// [`FromBases`] for `part` (the sums of [`rows_from`]) for an order from `from`. `taxes` gives
    /// the operands of the taxes of the payment, `accrued` those of its accrued earnings and
    /// `taxable` those of its taxable income (the alimony base takes its share of the taxes,
    /// Перелік № 146).
    pub fn bases(
        &self,
        part: &IncomeSums,
        from: NaiveDate,
        taxes: impl Fn(&mut Calc) -> Vec<Val>,
        accrued: impl Fn(&mut Calc) -> Val,
        taxable: impl Fn(&mut Calc) -> Val,
    ) -> FromBases {
        let (emp, rows, alimony_rows) = (self.emp, self.rows, self.alimony_rows);
        let earnings = move || Source::rows(T_ACCRUALS, rows).filter("employee", emp);
        // Computes the alimony base from the date, after the taxes attributable to it.
        let mut c = self.ex.calc();
        let base = c.amount("alimonyBaseFrom", part.alimony_base, move || {
            Source::rows(T_ACCRUALS, alimony_rows)
                .filter("employee", emp)
                .filter("alimonyBase", "true")
        });
        let parts = taxes(&mut c);
        let taxes_v = rules::taxes_sum_t(&mut c, &parts);
        let taxable_v = taxable(&mut c);
        let v = rules::alimony_net_t(&mut c, &base, &taxes_v, &taxable_v);
        let v = c.because(v, from_reason(from));
        let alimony = (v.amount(), c.finish(rule::DEDUCTION_BASE, &v));
        // The earnings from the date after the taxes in their share of the accrued earnings.
        let mut c = self.ex.calc();
        let part_v = c.amount("accruedFrom", part.accrued, earnings);
        let parts = taxes(&mut c);
        let taxes_v = rules::taxes_sum_t(&mut c, &parts);
        let whole = accrued(&mut c);
        let v = rules::part_after_taxes_t(&mut c, &part_v, &taxes_v, &whole, from_reason(from));
        let net = (v.amount(), c.finish(rule::DEDUCTION_BASE, &v));
        // The accrued earnings from the date (the trade union dues).
        let mut c = self.ex.calc();
        let v = c.amount("accruedFrom", part.accrued, earnings);
        let v = c.because(v, from_reason(from));
        let accrued = (v.amount(), c.finish(rule::DEDUCTION_BASE, &v));
        FromBases {
            alimony,
            net,
            accrued,
        }
    }
}

/// The trace of the amount due of an order in a percentage of the earnings from the date (field
/// `due`, rule `payroll.deduction_limits`): the percentage `pct` of the order applied to the base
/// from the date. The caller reads the field «Відсоток» and decides what an order without it
/// withholds.
pub(super) fn percent_due_t(
    ex: Explain<'_>,
    o: &DeductionOrder,
    pct: kernel::Percent,
    base: &(Amount, Option<Trace>),
) -> (Amount, Option<Trace>) {
    let mut c = ex.calc();
    let net = c.child("net", base.1.clone(), base.0);
    let pct_v = c.percent("percent", pct.value(), || o.source("percent"));
    let v = rules::percent_of_t(&mut c, &net, &pct_v);
    (v.amount(), c.finish(rule::DEDUCTION_LIMITS, &v))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal_macros::dec;

    fn day(m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, m, d).unwrap()
    }

    #[test]
    fn a_period_of_calendar_days_takes_its_days_from_the_date() {
        // Of the 10 days 19–28.10, 9 are from 20.10: 9 000,00 × 9 / 10.
        assert_eq!(
            calendar_part(
                Amount::new(dec!(9000)),
                day(10, 19),
                day(10, 28),
                day(10, 20)
            ),
            Amount::new(dec!(8100))
        );
        // The whole period after the date and before it.
        assert_eq!(
            calendar_part(
                Amount::new(dec!(9000)),
                day(10, 19),
                day(10, 28),
                day(10, 1)
            ),
            Amount::new(dec!(9000))
        );
        assert_eq!(
            calendar_part(
                Amount::new(dec!(9000)),
                day(10, 19),
                day(10, 28),
                day(10, 29)
            ),
            Amount::ZERO
        );
    }

    #[test]
    fn a_period_counted_in_working_days_takes_its_working_days_from_the_date() {
        let cal = Calendar::martial();
        // 12–16.10.2026 (Mon–Fri) are 5 working days of the 7 calendar days 12–18.10; from 15.10 it
        // is 2 of 5.
        let mut r = AccrualRow::new(
            engine::typed::Ref::new(Id::new()),
            engine::typed::Ref::new(Id::new()),
            Period::of(day(10, 1)),
            Amount::new(dec!(5000)),
        );
        r.from = Some(day(10, 12));
        r.to = Some(day(10, 18));
        r.days = 5;
        assert_eq!(
            period_part(&cal, &r, day(10, 12), day(10, 18), day(10, 15)),
            Amount::new(dec!(2000))
        );
        // A row of calendar days: 4 of 7.
        r.days = 7;
        assert_eq!(
            period_part(&cal, &r, day(10, 12), day(10, 18), day(10, 15)),
            Amount::new(dec!(2857.14))
        );
    }

    #[test]
    fn the_exempt_part_follows_the_amount() {
        let mut r = AccrualRow::new(
            engine::typed::Ref::new(Id::new()),
            engine::typed::Ref::new(Id::new()),
            Period::of(day(10, 1)),
            Amount::new(dec!(1000)),
        );
        r.exempt = Amount::new(dec!(400));
        let half = with_amount(&r, Amount::new(dec!(500)));
        assert_eq!(
            (half.amount, half.exempt),
            (Amount::new(dec!(500)), Amount::new(dec!(200)))
        );
    }
}
