//! Payment schedules: the method of a schedule, its rows and the builder of the rows of a plan:
//! annuity, differentiated, bullet, custom (principal given row by row) and equal lease payments
//! under the constant periodic rate.

use chrono::NaiveDate;
use engine::typed::FieldEnum;
use kernel::{Amount, Exact, Percent, Rounding};

use super::interest::{DayCount, InterestMethod, days, interest_raw, monthly_rate};

/// Method of the schedule (`scheduleMethod`).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScheduleMethod {
    #[value(code = "ANNUITY", label = "Ануїтетний (рівні платежі)")]
    Annuity,
    #[value(
        code = "DIFFERENTIATED",
        label = "Диференційований (рівні частини тіла)"
    )]
    Differentiated,
    #[value(code = "BULLET", label = "Тіло в кінці строку")]
    Bullet,
    #[value(code = "CUSTOM", label = "Довільний")]
    Custom,
}

/// The equal part of a principal over `n` payments, to the kopeck (the last payment takes the
/// rest, [`build`]).
pub fn equal_part(principal: Amount, n: u32) -> Amount {
    Exact::from(principal)
        .checked_div(Exact::from(Amount::from_int(i64::from(n))))
        // saturate: n is a positive count of payments: the division does not fail
        .unwrap_or(Exact::ZERO)
        .round(Rounding::Kopeck)
}

/// A row of a schedule.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub date: NaiveDate,
    /// Days of the interest period (by the day count, in days of its base).
    pub days: i64,
    pub principal: Amount,
    pub interest: Amount,
    pub total: Amount,
    /// Principal left after the payment.
    pub balance: Amount,
}

/// How the principal of each payment is set.
#[derive(Debug, Clone, PartialEq)]
pub enum PrincipalRule {
    /// Equal total payments `A`: principal = A − interest.
    Annuity(Amount),
    /// Equal principal parts.
    Equal(Amount),
    /// Everything at the last date.
    Bullet,
    /// Principal parts given row by row (custom schedule).
    Fixed(Vec<Amount>),
    /// Equal lease payments under the constant periodic rate.
    Lease(Amount),
}

/// Input of [`build`].
#[derive(Debug, Clone)]
pub struct Plan {
    /// Start of interest for the first row (the date of the receipt or of the new schedule).
    pub start: NaiveDate,
    /// Start of the first interest period shown in `days` (the previous payment date when a
    /// new schedule continues a running period).
    pub period_start: NaiveDate,
    pub balance: Amount,
    pub dates: Vec<NaiveDate>,
    pub rule: PrincipalRule,
    /// The rate, % a year.
    pub rate: Percent,
    pub day_count: DayCount,
    pub method: InterestMethod,
    /// Unrounded interest of the running period before `start` (actual balances).
    pub prefix_raw: Exact,
    /// Interest already accrued for the running period.
    pub prefix_accrued: Amount,
    /// Stop when the balance is repaid (a shorter term: reduce_term), even before the last date.
    pub stop_when_repaid: bool,
}

impl Plan {
    pub fn new(
        start: NaiveDate,
        balance: Amount,
        dates: Vec<NaiveDate>,
        rule: PrincipalRule,
    ) -> Self {
        Plan {
            start,
            period_start: start,
            balance,
            dates,
            rule,
            rate: Percent::ZERO,
            day_count: DayCount::ActAct,
            method: InterestMethod::Daily,
            prefix_raw: Exact::ZERO,
            prefix_accrued: Amount::ZERO,
            stop_when_repaid: false,
        }
    }
}

/// Builds the rows of a schedule.
pub fn build(plan: &Plan) -> Vec<Row> {
    let mut rows = Vec::with_capacity(plan.dates.len());
    let mut balance = plan.balance;
    let mut from = plan.start;
    let n = plan.dates.len();
    for (k, date) in plan.dates.iter().copied().enumerate() {
        if balance.is_zero() && plan.stop_when_repaid {
            break;
        }
        let last = k + 1 == n;
        let period_from = if k == 0 { plan.period_start } else { from };
        let shown_days = days(plan.day_count, period_from, date);
        let interest = match plan.method {
            InterestMethod::Daily => {
                let mut raw = interest_raw(balance, plan.rate, plan.day_count, from, date);
                let mut already = Amount::ZERO;
                if k == 0 {
                    raw += plan.prefix_raw;
                    already = plan.prefix_accrued;
                }
                raw.round(Rounding::Kopeck) - already
            }
            InterestMethod::Periodic => {
                (Exact::from(balance) * monthly_rate(plan.rate)).round(Rounding::Kopeck)
            }
        };
        let (principal, interest) = match &plan.rule {
            PrincipalRule::Annuity(a) => {
                let p = (*a - interest).max_of(Amount::ZERO).min_of(balance);
                if last || p >= balance {
                    (balance, interest)
                } else {
                    (p, interest)
                }
            }
            PrincipalRule::Equal(part) => {
                if last || *part >= balance {
                    (balance, interest)
                } else {
                    (*part, interest)
                }
            }
            PrincipalRule::Bullet => {
                if last {
                    (balance, interest)
                } else {
                    (Amount::ZERO, interest)
                }
            }
            PrincipalRule::Fixed(parts) => {
                // saturate: a payment beyond the parts of the plan pays no principal
                let p = parts.get(k).copied().unwrap_or(Amount::ZERO);
                (p, interest)
            }
            PrincipalRule::Lease(payment) => {
                if last {
                    // The last period takes «payment − rest», so the finance cost totals exactly
                    // «minimum payments − recognised amount».
                    (balance, *payment - balance)
                } else {
                    (*payment - interest, interest)
                }
            }
        };
        balance -= principal;
        rows.push(Row {
            date,
            days: shown_days,
            principal,
            interest,
            total: principal + interest,
            balance,
        });
        from = date;
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::annuity::annuity_payment;
    use crate::domain::dates::{PayDay, monthly_dates};
    use crate::domain::test_util::{a, d};
    use proptest::prelude::*;

    fn pct(n: i64) -> Percent {
        Percent::from_int(n)
    }

    #[test]
    fn annuity_schedule_of_a_two_year_loan_of_240_000() {
        let dates = monthly_dates(d("2026-02-01"), PayDay::Day(1), 24);
        let mut plan = Plan::new(
            d("2026-01-02"),
            a("240000"),
            dates,
            PrincipalRule::Annuity(a("11981.78")),
        );
        plan.rate = pct(18);
        plan.day_count = DayCount::Act365;
        let rows = build(&plan);
        assert_eq!(rows.len(), 24);
        assert_eq!(rows[0].interest, a("3550.68"));
        assert_eq!(rows[0].principal, a("8431.10"));
        assert_eq!(rows[0].days, 30);
        assert_eq!(rows[1].interest, a("3197.55"));
        assert_eq!(rows[23].principal, a("11504.96"));
        assert_eq!(rows[23].interest, a("175.88"));
        let interest: Amount = rows.iter().map(|r| r.interest).sum();
        assert_eq!(interest, a("47261.78"));
    }

    #[test]
    fn lease_schedule_of_the_case_fin_ls1() {
        let dates = monthly_dates(d("2026-01-31"), PayDay::Last, 36);
        let mut plan = Plan::new(
            d("2026-01-02"),
            a("301075.05"),
            dates,
            PrincipalRule::Lease(a("10000")),
        );
        plan.rate = pct(12);
        plan.method = InterestMethod::Periodic;
        let rows = build(&plan);
        assert_eq!(rows[0].interest, a("3010.75"));
        assert_eq!(rows[0].principal, a("6989.25"));
        assert_eq!(rows[35].interest, a("98.98"));
        assert_eq!(rows[35].principal, a("9901.02"));
        let interest: Amount = rows.iter().map(|r| r.interest).sum();
        assert_eq!(interest, a("58924.95"));
        assert_eq!(rows[1].date, d("2026-02-28"));
    }

    /// 3 000,00 at 12 % факт/365 from 01.01.2026, equal parts of 1 000,00 on the 1st:
    /// 3 000 × 12 % × 31 / 365 = 30,575… → 30,58; 2 000 × 12 % × 28 / 365 = 18,410… → 18,41;
    /// 1 000 × 12 % × 31 / 365 = 10,191… → 10,19.
    #[test]
    fn differentiated_schedule_by_hand() {
        let dates = monthly_dates(d("2026-02-01"), PayDay::Day(1), 3);
        let mut plan = Plan::new(
            d("2026-01-01"),
            a("3000"),
            dates,
            PrincipalRule::Equal(a("1000")),
        );
        plan.rate = pct(12);
        plan.day_count = DayCount::Act365;
        let rows = build(&plan);
        let got: Vec<(i64, Amount, Amount, Amount)> = rows
            .iter()
            .map(|r| (r.days, r.principal, r.interest, r.balance))
            .collect();
        assert_eq!(
            got,
            vec![
                (31, a("1000"), a("30.58"), a("2000")),
                (28, a("1000"), a("18.41"), a("1000")),
                (31, a("1000"), a("10.19"), Amount::ZERO),
            ]
        );
        assert_eq!(rows[0].total, a("1030.58"));
    }

    /// 10 000,00 at 24 % факт/360 from 15.01.2026, the principal at the end: interest
    /// 10 000 × 24 % × 31 / 360 = 206,666… → 206,67 and × 28 / 360 = 186,666… → 186,67.
    #[test]
    fn bullet_schedule_by_hand() {
        let dates = monthly_dates(d("2026-02-15"), PayDay::Day(15), 2);
        let mut plan = Plan::new(d("2026-01-15"), a("10000"), dates, PrincipalRule::Bullet);
        plan.rate = pct(24);
        plan.day_count = DayCount::Act360;
        let rows = build(&plan);
        assert_eq!(rows[0].principal, Amount::ZERO);
        assert_eq!(rows[0].interest, a("206.67"));
        assert_eq!(rows[0].balance, a("10000"));
        assert_eq!(rows[1].principal, a("10000"));
        assert_eq!(rows[1].interest, a("186.67"));
        assert_eq!(rows[1].total, a("10186.67"));
        assert_eq!(rows[1].balance, Amount::ZERO);
    }

    proptest! {
        /// The principal parts of every generated schedule add up to the principal.
        #[test]
        fn principal_adds_up(p in 1_000i64..10_000_000, rate in 0u32..40, n in 1u32..60, kind in 0u8..3) {
            let principal = Amount::from_scaled(p * 100);
            let dates = monthly_dates(d("2026-02-01"), PayDay::Day(1), n);
            let rule = match kind {
                0 => PrincipalRule::Annuity(annuity_payment(principal, pct(i64::from(rate)), n)),
                1 => PrincipalRule::Equal(equal_part(principal, n)),
                _ => PrincipalRule::Bullet,
            };
            let mut plan = Plan::new(d("2026-01-02"), principal, dates, rule);
            plan.rate = pct(i64::from(rate));
            plan.day_count = DayCount::Act365;
            let rows = build(&plan);
            let total: Amount = rows.iter().map(|r| r.principal).sum();
            prop_assert_eq!(total, principal);
            prop_assert!(rows.last().unwrap().balance.is_zero());
            prop_assert!(rows.iter().all(|r| !r.principal.is_negative()));
        }
    }
}
