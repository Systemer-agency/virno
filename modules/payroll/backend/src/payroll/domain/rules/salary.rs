//! Rules of time-based pay: the salary for the worked days, the share of the working time, the
//! minimum wage top-up, the hourly rate and the pay for hours at a percentage (overtime, night
//! work, work on a day off).
//!
//! Every rule has one implementation, `<rule>_t(&mut Calc, …)`, that builds the trace of its
//! number; the plain function calls it with recording off.

use engine::prelude::*;
use kernel::trace::{Calc, Source, Unit, Val};
use rust_decimal_macros::dec;

use super::taxes::zero_t;

/// Reason codes of time-based pay (the traces of `payroll.salary_by_days`, `payroll.worked_days`,
/// `payroll.min_wage_topup` and the other rules of `crate::payroll::explain::salary`).
pub mod pay_reasons {
    /// The timesheet of the month gave fewer worked days than the calendar: the days not worked
    /// by the timesheet are taken off the segments from the end of the month.
    pub const TIMESHEET_DAYS: &str = "TIMESHEET_DAYS";
    /// The month's timesheet gave more worked days than the calendar (the schedule): the salary is
    /// paid for the days of the norm. Under summarized accounting of working time, the hours above
    /// the norm are overtime, paid at the end of the accounting period (ст. 61, ч. 3 ст. 106 КЗпП;
    /// п. 10 рекомендацій № 138).
    pub const TIMESHEET_DAYS_ABOVE_SUMMARIZED: &str = "TIMESHEET_DAYS_ABOVE_SUMMARIZED";
    /// The same without summarized accounting: the salary does not pay for a day worked above the
    /// norm; work on a day off is paid by its own row when the timesheet marks it so (ст. 72, 107
    /// КЗпП).
    pub const TIMESHEET_DAYS_ABOVE: &str = "TIMESHEET_DAYS_ABOVE";
    /// The working days and the norm are those of the work schedule of the employee, not of the
    /// five-day 40-hour week of the production calendar.
    pub const BY_SCHEDULE: &str = "BY_SCHEDULE";
    /// The hours of an hourly employee come from the v2 timesheet.
    pub const TIMESHEET_HOURS: &str = "TIMESHEET_HOURS";
    /// The minimum wage top-up of an hourly employee: the hourly minimum wage × the hours.
    pub const TOPUP_HOURLY: &str = "TOPUP_HOURLY";
    /// The idle time pay share of the policy is below 2/3: the law's 2/3 is applied.
    pub const IDLE_TWO_THIRDS: &str = "IDLE_TWO_THIRDS";
    /// The salary accrued for the idle days before the timesheet stays with the employee as the pay
    /// for the idle time.
    pub const IDLE_LEFT_TO_EMPLOYEE: &str = "IDLE_LEFT_TO_EMPLOYEE";
    /// The salary grows in proportion to a normal week above 40 hours (ч. 7 ст. 6 Закону
    /// № 2136-IX).
    pub const LONGER_WEEK: &str = "LONGER_WEEK";
    /// The hours of a day off of an hourly employee are already paid once by the timesheet.
    pub const WEEKEND_HOURS_PAID: &str = "WEEKEND_HOURS_PAID";
}

/// Salary for worked days: `salary × rate × worked / norm`.
pub fn salary_for_days(salary: Amount, rate: Decimal, worked: u32, norm: u32) -> Amount {
    let mut c = Calc::off();
    let salary = c.amount("salary", salary, Source::Input);
    let rate = c.coef("workRate", rate, Source::Input);
    let worked = c.days("days", i64::from(worked), Source::Input);
    let norm = c.days("normDays", i64::from(norm), Source::Input);
    salary_for_days_t(&mut c, &salary, &rate, &worked, &norm).amount()
}

/// [`salary_for_days`] with its trace: `round2(salary × workRate × days / normDays)`; zero
/// when the norm or the worked days are zero.
pub fn salary_for_days_t(c: &mut Calc, salary: &Val, rate: &Val, worked: &Val, norm: &Val) -> Val {
    if norm.is_zero() || worked.is_zero() {
        return zero_t(c);
    }
    let a = c.mul(salary, rate);
    let a = c.mul(&a, worked);
    let Some(a) = c.div(&a, norm) else {
        return zero_t(c);
    };
    c.money(&a)
}

/// The pay of an hourly employee: `round2(tariff × hours)`.
pub fn hourly_pay_t(c: &mut Calc, tariff: &Val, hours: &Val) -> Val {
    let a = c.mul(tariff, hours);
    c.money(&a)
}

/// The share of the monthly working time for one salary row: `rate × worked / norm` (unrounded).
/// The worked time and the norm are in days, as the trace takes them.
pub fn time_share(rate: Decimal, worked: i64, norm: i64) -> Decimal {
    let mut c = Calc::off();
    let rate = c.coef("workRate", rate, Source::Input);
    let worked = c.days("days", worked, Source::Input);
    let norm = c.days("normDays", norm, Source::Input);
    time_share_t(&mut c, &rate, &worked, &norm).decimal()
}

/// [`time_share`] with its trace: `workRate × days / normDays`, zero for a zero norm.
pub fn time_share_t(c: &mut Calc, rate: &Val, worked: &Val, norm: &Val) -> Val {
    let a = c.mul(rate, worked);
    match c.div(&a, norm) {
        Some(v) => v,
        None => c.constant("zeroShare", Decimal::ZERO, Unit::Coef),
    }
}

/// Minimum wage top-up (Закон «Про оплату праці», ст. 3¹): the minimum wage proportional to the
/// worked time minus the wage that is compared with it; never negative.
pub fn min_wage_topup(min_wage: Amount, time_share: Decimal, compared: Amount) -> Amount {
    let mut c = Calc::off();
    let min_wage = c.amount("minWage", min_wage, Source::Input);
    let share = c.coef("timeShare", time_share, Source::Input);
    let compared = c.amount("compared", compared, Source::Input);
    min_wage_topup_t(&mut c, &min_wage, &share, &compared).amount()
}

/// [`min_wage_topup`] with its trace: `round2(minWage × share) − compared`, or zero when the wage
/// is not below the minimum.
pub fn min_wage_topup_t(c: &mut Calc, min_wage: &Val, share: &Val, compared: &Val) -> Val {
    let required = c.mul(min_wage, share);
    let required = c.money(&required);
    let topup = c.sub(&required, compared);
    if topup.is_positive() {
        c.as_unit(topup, Unit::Money)
    } else {
        zero_t(c)
    }
}

/// Hourly rate of a salaried employee: `salary × rate / norm hours of the month` (unrounded;
/// only the final amount of a row is rounded).
pub fn hourly_rate(salary: Amount, rate: Decimal, norm_hours: Decimal) -> Decimal {
    if norm_hours <= Decimal::ZERO {
        return Decimal::ZERO;
    }
    salary.decimal() * rate / norm_hours
}

/// [`hourly_rate`] for a full rate, with its trace: `salary / normHours` (the rate 1 is left out,
/// since multiplying by 1 gives the same number); `None` if there are no norm hours.
pub fn hourly_rate_t(c: &mut Calc, salary: &Val, norm_hours: &Val) -> Option<Val> {
    if !norm_hours.is_positive() {
        return None;
    }
    c.div(salary, norm_hours)
}

/// Pay for hours at `percent` of the hourly rate: 200 % for overtime (ст. 106 КЗпП), ≥ 20 % for
/// night work (ст. 108), 200 % for a day off paid in money (ст. 72) and 100 % with a day off in
/// return.
pub fn hours_pay(hourly: Decimal, hours: Decimal, percent: Decimal) -> Amount {
    let mut c = Calc::off();
    let hourly = c.operand("hourly", hourly, Unit::MoneyExact, Source::Input);
    let hours = c.operand("hours", hours, Unit::Hours, Source::Input);
    let percent = c.percent("percent", percent, Source::Input);
    hours_pay_t(&mut c, &hourly, &hours, &percent).amount()
}

/// [`hours_pay`] with its trace: `round2(hourly × hours × percent / 100)`.
pub fn hours_pay_t(c: &mut Calc, hourly: &Val, hours: &Val, percent: &Val) -> Val {
    let a = c.mul(hourly, hours);
    let a = c.mul(&a, percent);
    let hundred = c.constant("hundred", dec!(100), Unit::Coef);
    // saturate: a step of a calculation trace that has no result (a zero divisor) keeps the value before it
    let a = c.div(&a, &hundred).unwrap_or(a);
    c.money(&a)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::payroll::domain::rules::{daily_average, daily_average_exact, monthly_average};
    use pretty_assertions::assert_eq;

    fn a(s: &str) -> Amount {
        s.parse().unwrap()
    }

    #[test]
    fn salary_by_working_days() {
        // 20 000 × 1 × 22/22 = 20 000.00
        assert_eq!(salary_for_days(a("20000"), dec!(1), 22, 22), a("20000.00"));
        // 20 000 × 18/22 = 16 363.636… → 16 363.64
        assert_eq!(salary_for_days(a("20000"), dec!(1), 18, 22), a("16363.64"));
        // part-time: 15 000 × 0.5 × 20/20 = 7 500.00
        assert_eq!(salary_for_days(a("15000"), dec!(0.5), 20, 20), a("7500.00"));
        // 12 345.67 × 0.75 × 7/23 = 2 818.0335… → 2 818.03
        assert_eq!(
            salary_for_days(a("12345.67"), dec!(0.75), 7, 23),
            a("2818.03")
        );
        assert_eq!(salary_for_days(a("20000"), dec!(1), 0, 22), Amount::ZERO);
        assert_eq!(salary_for_days(a("20000"), dec!(1), 5, 0), Amount::ZERO);
    }

    #[test]
    fn minimum_wage_topup() {
        // Full month: 8 647.00 − 7 000.00 = 1 647.00.
        assert_eq!(min_wage_topup(a("8647"), dec!(1), a("7000")), a("1647.00"));
        // 11 of 22 days: 8 647 × 0.5 = 4 323.50; wage 3 500 → 823.50
        let share = time_share(dec!(1), 11, 22);
        assert_eq!(min_wage_topup(a("8647"), share, a("3500")), a("823.50"));
        // Part-time 0.5, full month: 4 323.50 − 4 000 = 323.50.
        assert_eq!(
            min_wage_topup(a("8647"), time_share(dec!(0.5), 22, 22), a("4000")),
            a("323.50")
        );
        // Wage above the minimum → no top-up.
        assert_eq!(min_wage_topup(a("8647"), dec!(1), a("9000")), Amount::ZERO);
        assert_eq!(min_wage_topup(a("8647"), dec!(1), a("8647")), Amount::ZERO);
        // 7 of 22 days: 8 647 × 7 / 22 = 2 751.318… → 2 751.32 − 2 000 = 751.32
        assert_eq!(
            min_wage_topup(a("8647"), time_share(dec!(1), 7, 22), a("2000")),
            a("751.32")
        );
    }

    #[test]
    fn the_traced_rules_give_their_numbers() {
        // 22 000 × 1 × 15 / 22 = 15 000,00
        let mut c = Calc::on();
        let salary = c.amount("salary", a("22000"), Source::field("accruals/0/base"));
        let rate = c.coef("workRate", dec!(1), Source::field("accruals/0/workRate"));
        let days = c.days("days", 15, Source::field("accruals/0/days"));
        let norm = c.days("normDays", 22, Source::field("accruals/0/normDays"));
        let v = salary_for_days_t(&mut c, &salary, &rate, &days, &norm);
        assert_eq!(v.amount(), a("15000.00"));
        let t = c.finish("payroll.salary_by_days", &v).unwrap();
        assert_eq!(
            t.formula_text(),
            "round2(salary × workRate × days / normDays)"
        );
        assert!(t.verify().is_ok());
        // The top-up: round2(8 647 × 12 / 22) − 3 818,18 = 4 716,55 − 3 818,18 = 898,37.
        let mut c = Calc::on();
        let mw = c.amount("minWage", a("8647"), Source::Input);
        let rate = c.coef("workRate", dec!(1), Source::Input);
        let days = c.days("days", 12, Source::Input);
        let norm = c.days("normDays", 22, Source::Input);
        let share = time_share_t(&mut c, &rate, &days, &norm);
        let share = c.sum(&[share]);
        let compared = c.amount("compared", a("3818.18"), Source::Input);
        let v = min_wage_topup_t(&mut c, &mw, &share, &compared);
        assert_eq!(v.amount(), a("898.37"));
        assert_eq!(
            v.amount(),
            min_wage_topup(a("8647"), time_share(dec!(1), 12, 22), a("3818.18"))
        );
        let t = c.finish("payroll.min_wage_topup", &v).unwrap();
        assert_eq!(
            t.formula_text(),
            "round2(minWage × sum(workRate × days / normDays)) − compared"
        );
        assert!(t.verify().is_ok());
        // overtime: 17 600 / 176 = 100 per hour; 6 h × 200 % = 1 200,00
        let mut c = Calc::on();
        let salary = c.amount("salary", a("17600"), Source::Input);
        let norm = c.operand("normHours", dec!(176), Unit::Hours, Source::Input);
        let hourly = hourly_rate_t(&mut c, &salary, &norm).unwrap();
        let hours = c.operand("hours", dec!(6), Unit::Hours, Source::Input);
        let pct = c.percent("percent", dec!(200), Source::Constant);
        let v = hours_pay_t(&mut c, &hourly, &hours, &pct);
        assert_eq!(
            v.amount(),
            hours_pay(
                hourly_rate(a("17600"), dec!(1), dec!(176)),
                dec!(6),
                dec!(200)
            )
        );
        assert_eq!(v.amount(), a("1200.00"));
        // Nothing worked or no norm gives zero.
        assert_eq!(salary_for_days(a("20000"), dec!(1), 0, 22), Amount::ZERO);
        assert_eq!(time_share(dec!(1), 5, 0), Decimal::ZERO);
    }

    #[test]
    fn hours_and_average_month() {
        // G8: 17 600 / 176 h = 100.00 per hour; overtime 6 h × 200 % = 1 200.00
        let h = hourly_rate(a("17600"), dec!(1), dec!(176));
        assert_eq!(h, dec!(100));
        assert_eq!(hours_pay(h, dec!(6), dec!(200)), a("1200.00"));
        // Night 16 h × 20 % = 320.00; day off in money 8 h × 200 % = 1 600.00.
        assert_eq!(hours_pay(h, dec!(16), dec!(20)), a("320.00"));
        assert_eq!(hours_pay(h, dec!(8), dec!(200)), a("1600.00"));
        assert_eq!(
            hourly_rate(a("1000"), dec!(1), Decimal::ZERO),
            Decimal::ZERO
        );
        // G9: 46 000 / 43 = 1 069.767… → 1 069.77 is shown. The monthly average from the unrounded
        // daily one is 46 000 / 43 × 43 / 2 = 23 000.00 (from the rounded one it would be 1 069.77
        // × 43 / 2 = 23 000.055 → 23 000.06).
        let daily = daily_average(a("46000"), 43);
        assert_eq!(daily, a("1069.77"));
        assert_eq!(
            monthly_average(daily_average_exact(a("46000"), 43), 43, 2),
            a("23000.00")
        );
    }
}
