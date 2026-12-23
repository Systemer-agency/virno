//! Rules of the average earnings: the daily average (Порядок № 100 and Порядок № 1266; not rounded
//! to the kopeck before it is multiplied by the days), its cap, the payment by an average, the
//! daily average from the salary, the average monthly earnings and the split of a payment by the
//! days of its months.
//!
//! The general rule: the final money result is rounded mathematically unless a special act sets
//! otherwise. Neither Порядок № 1266 (п. 3) nor Порядок № 100 (п. 7, 8) has a rounding rule, so the
//! daily (and the average monthly) earnings are intermediate figures, and only the payment is
//! rounded.
//!
//! Every rule has one implementation, `<rule>_t(&mut Calc, …)`, which computes the number and, when
//! recording is on, its trace; the plain function calls it with recording off. The calculation
//! rules that explain these numbers are in [`crate::payroll::explain::average`].

use engine::prelude::*;
use kernel::trace::{Calc, Source, Unit, Val};
use kernel::{Days, Exact, PayPercent};
use rust_decimal_macros::dec;

use super::Hundred;
use super::taxes::zero_t;

/// The parameters of the reasons of the benefits, declared once: the texts of the rules name them
/// (`{days} × {daily} = {amount}`, `explain/average.rs`), and the cases read them (`reasonParams`).
pub mod benefit_params {
    /// The days the sum is computed for.
    pub const DAYS: &str = "days";
    /// The unrounded daily payment.
    pub const DAILY: &str = "daily";
    /// The amount the program computes.
    pub const AMOUNT: &str = "amount";
    /// The amount of all the days of a payer, of which the last month takes the rest.
    pub const TOTAL: &str = "total";
    /// The month of the base period (a specialist of a Дія Сіті resident).
    pub const MONTH: &str = "month";
    /// The salary accrued in that month.
    pub const ACCRUED: &str = "accrued";
    /// The surcharge to the minimum wage of that month.
    pub const TOPUP: &str = "topup";
    /// By how much less the Pension Fund would finance.
    pub const LESS: &str = "less";
}

/// The codes of the reasons of the averages and of the payments by them (declared by the rules of
/// [`crate::payroll::explain::average`]).
pub mod avg_reasons {
    /// The average is computed from the salary because the base period has no earnings (Порядок
    /// № 100, п. 4, п. 8 абз. 2; Порядок № 1266, п. 28, п. 5).
    pub const AVG_BY_SALARY: &str = "AVG_BY_SALARY";
    /// The salary is below the minimum wage: the minimum wage is taken (Порядок № 100, п. 4).
    pub const AVG_SALARY_BELOW_MIN_WAGE: &str = "AVG_SALARY_BELOW_MIN_WAGE";
    /// The daily average is capped by the maximum ESV base / 30,44 (Порядок № 1266, п. 4).
    pub const AVG_CAP_MAX_BASE: &str = "AVG_CAP_MAX_BASE";
    /// A tenure under 6 months: capped by the minimum wage / 30,44 (п. 1 ч. 4 ст. 12 Закону
    /// № 1105-XIV).
    pub const AVG_CAP_SHORT_TENURE: &str = "AVG_CAP_SHORT_TENURE";
    /// A tenure under 6 months, the maternity benefit: 2 minimum wages / 30,44 (п. 2 ч. 4 ст. 12).
    pub const AVG_CAP_SHORT_TENURE_MATERNITY: &str = "AVG_CAP_SHORT_TENURE_MATERNITY";
    /// The maternity benefit: not less than the minimum wage / 30,44 (ч. 2 ст. 19).
    pub const AVG_FLOOR_MIN_WAGE: &str = "AVG_FLOOR_MIN_WAGE";
    /// The payment uses the unrounded daily average (Порядок № 1266, Порядок № 100: only the final
    /// result is rounded).
    pub const AVG_NOT_ROUNDED: &str = "AVG_NOT_ROUNDED";
    /// Months of the base period before the start of accounting that have no earnings in the
    /// program.
    pub const AVG_MISSING_MONTHS: &str = "AVG_MISSING_MONTHS";
    /// A column of the month table does not add up to the total of the calculation.
    pub const AVG_MONTHS_NOT_ADDITIVE: &str = "AVG_MONTHS_NOT_ADDITIVE";
    /// Bonuses for a period are counted in part (Порядок № 100, п. 3 абз. 3; table `bonuses`).
    pub const AVG_BONUS_SHARES: &str = "AVG_BONUS_SHARES";
    /// Порядок № 100, 2 months: the previous two months of work (п. 2 абз. 4–5).
    pub const AVG_EARLIER_MONTHS: &str = "AVG_EARLIER_MONTHS";
    /// Months of the base period that were worked but not accrued yet are left out of both the
    /// earnings and the days, so the average is preliminary (a business trip; Порядок № 100, 12
    /// months).
    pub const AVG_MONTH_NOT_ACCRUED: &str = "AVG_MONTH_NOT_ACCRUED";
    /// Days excluded from the base period (the column `excludedWhy` of the table `months`):
    /// a sick leave.
    pub const AVG_EXCLUDED_SICK: &str = "AVG_EXCLUDED_SICK";
    /// … a maternity leave.
    pub const AVG_EXCLUDED_MATERNITY: &str = "AVG_EXCLUDED_MATERNITY";
    /// … a child care leave.
    pub const AVG_EXCLUDED_CHILD_CARE: &str = "AVG_EXCLUDED_CHILD_CARE";
    /// … a leave without pay.
    pub const AVG_EXCLUDED_UNPAID: &str = "AVG_EXCLUDED_UNPAID";
    /// … a suspension of the employment contract.
    pub const AVG_EXCLUDED_SUSPENSION: &str = "AVG_EXCLUDED_SUSPENSION";
    /// … a mobilization.
    pub const AVG_EXCLUDED_MOBILIZATION: &str = "AVG_EXCLUDED_MOBILIZATION";
    /// … another absence the method excludes.
    pub const AVG_EXCLUDED_OTHER: &str = "AVG_EXCLUDED_OTHER";
    /// … the initial data of the average (days of sickness, without pay).
    pub const AVG_EXCLUDED_INITIAL_DATA: &str = "AVG_EXCLUDED_INITIAL_DATA";
    /// … the whole month: all its working days missed for good reasons (Порядок № 1266, п. 3
    /// абз. 2).
    pub const AVG_EXCLUDED_WHOLE_MONTH: &str = "AVG_EXCLUDED_WHOLE_MONTH";
    /// For a specialist of a Дія Сіті resident, the earnings of a month of the minimum contribution
    /// are the salary the ESV was paid from (ст. 17 ч. 1 п. 6 Закону № 1105-XIV).
    pub const AVG_DIIA_ESV_PAID: &str = "AVG_DIIA_ESV_PAID";
    /// For a specialist of a Дія Сіті resident, the benefit of a month is not above the salary the
    /// ESV was paid from in the last month of the base period / 30,44 × the days (ст. 17 ч. 3,
    /// ст. 19 ч. 1 Закону № 1105-XIV; Порядок № 1266, п. 2 абз. 4). The sick pay multiplies the
    /// daily share only by the days at the expense of the Pension Fund.
    pub const SICK_DIIA_CAP: &str = "SICK_DIIA_CAP";
    /// A warning next to [`SICK_DIIA_CAP`]: the letter of the Pension Fund of 07.08.2025
    /// № 2800-030401-8/52666 rounds the daily share to the kopeck before multiplying it by the
    /// days, but the program does not, so the amounts differ.
    pub const SICK_DIIA_CAP_SHARE_ROUNDED: &str = "SICK_DIIA_CAP_SHARE_ROUNDED";
    /// The first days of a sick leave are paid by the employer (ч. 2 ст. 15 Закону № 1105-XIV).
    pub const SICK_EMPLOYER_DAYS: &str = "SICK_EMPLOYER_DAYS";
    /// The other days of a sick leave are paid at the expense of the Pension Fund.
    pub const SICK_FUND_DAYS: &str = "SICK_FUND_DAYS";
    /// The Pension Fund pays from the first day (the cause is not an illness, an injury or a
    /// self-isolation; ч. 3–5 ст. 15).
    pub const SICK_FUND_FROM_FIRST_DAY: &str = "SICK_FUND_FROM_FIRST_DAY";
    /// For a sick leave over several months, the last month of a payer takes the rest of the amount
    /// of all the payer's days, which is computed as one product and rounded once.
    pub const SICK_LAST_PART_REST: &str = "SICK_LAST_PART_REST";
    /// A warning next to a benefit the Pension Fund finances (the sick pay at the expense of the
    /// Fund and the maternity benefit): the examples of the Pension Fund round the daily payment to
    /// the kopeck before multiplying it by the days, but the program does not, so the amounts
    /// differ ([`crate::payroll::calc::average::pfu_daily_rounded`]).
    pub const BENEFIT_PFU_DAILY_ROUNDED: &str = "BENEFIT_PFU_DAILY_ROUNDED";
    /// A warning next to the Pension Fund sum of a specialist of a Дія Сіті resident: in the months
    /// when the accrued salary was below the minimum wage, the average and the cap are computed
    /// from the minimum wage the contribution was paid from, while the Pension Fund sees the
    /// accrued salary and the top-up separately.
    pub const SICK_DIIA_MIN_WAGE_BASE: &str = "SICK_DIIA_MIN_WAGE_BASE";
    /// Care of a sick child or a family member is paid for at most the days set by law (ч. 3, 4
    /// ст. 15 Закону № 1105-XIV); the days after them are not paid.
    pub const SICK_CARE_DAYS_LIMIT: &str = "SICK_CARE_DAYS_LIMIT";
    /// The last month of the maternity benefit takes the rest of the total.
    pub const MATERNITY_LAST_PART_REST: &str = "MATERNITY_LAST_PART_REST";
    /// The benefit for a calendar month does not exceed the maximum ESV base of the last month of
    /// the base period (ч. 3 ст. 17, ч. 2 ст. 19 Закону № 1105-XIV: «у розрахунку на місяць»).
    pub const BENEFIT_MONTH_CAP: &str = "BENEFIT_MONTH_CAP";
    /// For a vacation over several months, the last month takes the rest of the vacation pay for
    /// all its days (Порядок № 100, п. 7).
    pub const AVG_LAST_PART_REST: &str = "AVG_LAST_PART_REST";
    /// A prolongation of the maternity leave keeps the daily average of the first document.
    pub const MATERNITY_FIRST_DOCUMENT: &str = "MATERNITY_FIRST_DOCUMENT";
    /// A business trip: the pay by the terms of the contract is higher than by the average (ч. 5
    /// ст. 121 КЗпП).
    pub const TRIP_CONTRACT_HIGHER: &str = "TRIP_CONTRACT_HIGHER";
    /// A business trip: the average is not lower than the pay by the terms of the contract.
    pub const TRIP_AVERAGE_NOT_LOWER: &str = "TRIP_AVERAGE_NOT_LOWER";
}

fn input_amount(c: &mut Calc, code: &'static str, a: Amount) -> Val {
    c.amount(code, a, Source::Input)
}

fn input_days(c: &mut Calc, code: &'static str, n: i64) -> Val {
    c.days(code, n, Source::Input)
}

/// The daily average as a document shows it: `earnings / days` to the kopeck; zero without days.
/// A payment is computed from [`daily_average_exact`].
pub fn daily_average(earnings: Amount, days: u32) -> Amount {
    Amount::new(daily_average_exact(earnings, days))
}

/// The unrounded daily average (Порядок № 1266, Порядок № 100: the daily average is an
/// intermediate figure, only the payment is rounded): `earnings / days`.
pub fn daily_average_exact(earnings: Amount, days: u32) -> Decimal {
    let mut c = Calc::off();
    let e = input_amount(&mut c, "earnings", earnings);
    let d = input_days(&mut c, "days", i64::from(days));
    daily_average_exact_t(&mut c, &e, &d).decimal()
}

/// [`daily_average_exact`] with its trace: `earnings / days` (`MONEY_EXACT`); zero without days.
pub fn daily_average_exact_t(c: &mut Calc, earnings: &Val, days: &Val) -> Val {
    match c.div(earnings, days) {
        Some(q) => q,
        None => zero_t(c),
    }
}

/// [`sick_daily_cap`] unrounded.
pub fn sick_daily_cap_exact(monthly: Amount, avg_month_days: Decimal) -> Decimal {
    let mut c = Calc::off();
    let m = input_amount(&mut c, "monthly", monthly);
    let d = c.coef("avgMonthDays", avg_month_days, Source::Input);
    sick_daily_cap_exact_t(&mut c, &m, &d).decimal()
}

/// [`sick_daily_cap_exact`] with its trace: `monthly / avgMonthDays`, or the monthly amount itself
/// without a valid month length.
pub fn sick_daily_cap_exact_t(c: &mut Calc, monthly: &Val, avg_month_days: &Val) -> Val {
    if avg_month_days.decimal() <= Decimal::ZERO {
        return monthly.clone();
    }
    match c.div(monthly, avg_month_days) {
        Some(q) => q,
        None => monthly.clone(),
    }
}

/// Order 1266 cap of the daily average: a monthly amount (the maximum ESV base, or the minimum
/// wage for a short insurance tenure) over the average month length (30,44). Without a valid
/// month length the monthly amount itself is the cap.
pub fn sick_daily_cap(monthly: Amount, avg_month_days: Decimal) -> Amount {
    let mut c = Calc::off();
    let m = input_amount(&mut c, "monthly", monthly);
    let d = c.coef("avgMonthDays", avg_month_days, Source::Input);
    let cap = sick_daily_cap_exact_t(&mut c, &m, &d);
    c.money(&cap).amount()
}

/// Payment by an average for `days` paid at `percent` of it (a sick leave by the insurance
/// tenure, Закон № 1105-XIV ст. 24: 50–100 %; never above the whole average):
/// `daily × days × percent / 100`, rounded once.
pub fn average_pay_at(daily: Exact, days: Days, percent: PayPercent) -> Amount {
    average_pay_exact(daily.decimal(), days.get(), percent.value())
}

/// Payment by an average: `daily × days × percent / 100` (the number form;
/// [`average_pay_at`]).
pub fn average_pay(daily: Amount, days: i64, percent: Decimal) -> Amount {
    average_pay_exact(daily.decimal(), days, percent)
}

/// Whether `amount` can be the payment from an unrounded daily average whose kopeck value is
/// `daily`: it differs from `daily × days × percent` by no more than the rounding of the daily
/// average over the days (0,005 × days × percent) and the rounding of the result.
pub fn agrees_with_kopeck_daily(
    amount: Amount,
    daily: Amount,
    days: i64,
    percent: Decimal,
) -> bool {
    let by_kopeck = average_pay(daily, days, percent);
    // not-a-norm: algorithm: the unit of rounding: a tolerance of half a kopiyka a day plus 1
    // kopiyka for the sum by the average
    let tolerance = dec!(0.005) * Decimal::from(days.max(0)) * percent / dec!(100) + dec!(0.01);
    (amount - by_kopeck).decimal().abs() <= tolerance
}

/// The daily share of a payment by an average, to the kopeck: `amount × 100 / (days × percent)`,
/// the inverse of [`average_pay`]. A row that a cap reduced shows it as its base, so that the
/// amount agrees with it ([`agrees_with_kopeck_daily`]). Zero without days or percent.
pub fn daily_share(amount: Amount, days: i64, percent: kernel::Percent) -> Amount {
    match percent.value().checked_mul(days.into()) {
        Some(by) if !by.is_zero() => Amount::new(amount.decimal() * dec!(100) / by),
        Some(_) | None => Amount::ZERO,
    }
}

/// [`average_pay`] of an unrounded daily average, rounded once.
pub fn average_pay_exact(daily: Decimal, days: i64, percent: Decimal) -> Amount {
    let mut c = Calc::off();
    let d = c.operand("average", daily, Unit::MoneyExact, Source::Input);
    let n = input_days(&mut c, "days", days);
    let p = c.percent("percent", percent, Source::Input);
    average_pay_t(&mut c, &d, &n, &p).amount()
}

/// The payment by an average with its trace: `round2(average × days × percent / 100)`, from the
/// unrounded daily average, the days paid and the percentage, rounded once.
pub fn average_pay_t(c: &mut Calc, daily: &Val, days: &Val, percent: &Val) -> Val {
    let by_days = c.mul(daily, days);
    let by_percent = c.mul(&by_days, percent);
    let hundred = Hundred::new(c, "hundred", Unit::Coef);
    let pay = hundred.divide(c, &by_percent);
    c.money(&pay)
}

/// The daily average from the salary when there is no earnings history (Order 100: the salary of 12
/// months over the calendar days of the base period without holidays, or the salary of 2 months
/// over their working days). Rounded to the kopeck, as a document shows it; a payment takes it
/// unrounded ([`daily_from_salary_t`]).
pub fn daily_from_salary(salary: Amount, rate: Decimal, months: u32, days: u32) -> Amount {
    let mut c = Calc::off();
    let s = input_amount(&mut c, "salary", salary);
    let r = c.coef("rate", rate, Source::Input);
    let m = c.count("months", i64::from(months), Source::Input);
    let d = input_days(&mut c, "days", i64::from(days));
    Amount::new(daily_from_salary_t(&mut c, &s, &r, &m, &d).decimal())
}

/// The unrounded [`daily_from_salary`] with its trace: `salary × rate × months / days`;
/// zero without days.
pub fn daily_from_salary_t(
    c: &mut Calc,
    salary: &Val,
    rate: &Val,
    months: &Val,
    days: &Val,
) -> Val {
    if days.is_zero() {
        return zero_t(c);
    }
    let monthly = c.mul(salary, rate);
    let all = c.mul(&monthly, months);
    match c.div(&all, days) {
        Some(q) => q,
        None => zero_t(c),
    }
}

/// Average monthly earnings for the other cases (Порядок № 100, п. 8): the unrounded daily average
/// × the working days of the months of the base period by the calendar / the number of months.
/// Rounded to the kopeck, as a document shows it; the severance pay takes it unrounded.
pub fn monthly_average(daily: Decimal, norm_days: u32, months: u32) -> Amount {
    let mut c = Calc::off();
    let d = c.operand("average", daily, Unit::MoneyExact, Source::Input);
    let n = input_days(&mut c, "normDays", i64::from(norm_days));
    let m = c.count("months", i64::from(months), Source::Input);
    Amount::new(monthly_average_t(&mut c, &d, &n, &m).decimal())
}

/// The unrounded [`monthly_average`] with its trace: `average × normDays / months`, an intermediate
/// figure (it is the severance pay that is rounded). Zero without months.
pub fn monthly_average_t(c: &mut Calc, daily: &Val, norm_days: &Val, months: &Val) -> Val {
    if months.is_zero() {
        return zero_t(c);
    }
    let all = c.mul(daily, norm_days);
    match c.div(&all, months) {
        Some(q) => q,
        None => zero_t(c),
    }
}

/// Splits a payment by the days of its months (the maternity benefit): every part but the last is
/// `round2(daily × days)`, the last one is the rest, so the parts add up to the total. `daily` is
/// the unrounded daily average.
pub fn split_by_days_t(c: &mut Calc, total: &Val, daily: &Val, days: &[Val]) -> Vec<Val> {
    let mut out = Vec::with_capacity(days.len());
    for (i, d) in days.iter().enumerate() {
        if i + 1 == days.len() {
            let used = c.sum(&out);
            let used = c.as_unit(used, Unit::Money);
            out.push(c.sub_nonzero(total, &used));
        } else {
            let part = c.mul(daily, d);
            out.push(c.money(&part));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::payroll::domain::rules::split_by_days;
    use pretty_assertions::assert_eq;

    fn a(s: &str) -> Amount {
        s.parse().unwrap()
    }

    #[test]
    fn averages() {
        // 200 000 / 306 = 653.5947… → 653.59
        assert_eq!(daily_average(a("200000"), 306), a("653.59"));
        assert_eq!(daily_average(a("1000"), 0), Amount::ZERO);
        // The cap is the maximum ESV base of the last month of the base period / 30.44. December
        // 2025: 20 × 8 000 = 160 000 / 30.44 = 5 256.2418… → 5 256.24. From January 2026: 20 ×
        // 8 647 = 172 940 / 30.44 = 5 681.3403… → 5 681.34.
        assert_eq!(sick_daily_cap(a("160000"), dec!(30.44)), a("5256.24"));
        assert_eq!(sick_daily_cap(a("172940"), dec!(30.44)), a("5681.34"));
        // Tenure under 6 months: minimum wage 8 647 / 30.44 = 284.0670… → 284.07.
        assert_eq!(sick_daily_cap(a("8647"), dec!(30.44)), a("284.07"));
        assert_eq!(sick_daily_cap(a("8647"), Decimal::ZERO), a("8647.00"));
        // 653.59 × 14 days × 100% = 9 150.26
        assert_eq!(average_pay(a("653.59"), 14, dec!(100)), a("9150.26"));
        // Порядок № 100: the unrounded 240 000 / 365 = 657.5342… × 14 = 9 205.479… → 9 205.48
        // (rounding first gives 657.53 × 14 = 9 205.42). For a business trip, 44 000 / 43 × 3 =
        // 3 069.767… → 3 069.77 (rounding first gives 1 023.26 × 3 = 3 069.78).
        let vacation = daily_average_exact(a("240000"), 365);
        assert_eq!(average_pay_exact(vacation, 14, dec!(100)), a("9205.48"));
        assert_eq!(average_pay(a("657.53"), 14, dec!(100)), a("9205.42"));
        let trip = daily_average_exact(a("44000"), 43);
        assert_eq!(average_pay_exact(trip, 3, dec!(100)), a("3069.77"));
        assert_eq!(average_pay(a("1023.26"), 3, dec!(100)), a("3069.78"));
        // 657.53 × 7 × 70% = 3 221.897 → 3 221.90
        assert_eq!(average_pay(a("657.53"), 7, dec!(70)), a("3221.90"));
        // The typed form gives the same payment (70 % by the tenure).
        assert_eq!(
            average_pay_at(
                a("657.53").exact(),
                Days::new(7),
                PayPercent::percent(70, 0)
            ),
            a("3221.90")
        );
        // Порядок № 1266: 240 000 / 365 = 657.5342… unrounded × 5 = 3 287.671… →
        // 3 287.67 (rounded first: 657.53 × 5 = 3 287.65)
        let exact = daily_average_exact(a("240000"), 365);
        assert_eq!(average_pay_exact(exact, 5, dec!(100)), a("3287.67"));
        assert_eq!(
            average_pay(daily_average(a("240000"), 365), 5, dec!(100)),
            a("3287.65")
        );
        // The row of 3 287,67 agrees with its shown daily 657,53 × 5; 3 300,00 does not.
        assert!(agrees_with_kopeck_daily(
            a("3287.67"),
            a("657.53"),
            5,
            dec!(100)
        ));
        assert!(!agrees_with_kopeck_daily(
            a("3300.00"),
            a("657.53"),
            5,
            dec!(100)
        ));
        // The cap unrounded: 172 940 / 30.44 × 5 = 28 406.7017… → 28 406.70.
        let cap = sick_daily_cap_exact(a("172940"), dec!(30.44));
        assert_eq!(average_pay_exact(cap, 5, dec!(100)), a("28406.70"));
        // Maternity 126 days: 240 000 / 365 × 126 = 82 849.315… → 82 849.32 (rounded first:
        // 82 848.78); the parts 27/30/31/31/7 and the rest.
        let total = average_pay_exact(exact, 126, dec!(100));
        assert_eq!(total, a("82849.32"));
        assert_eq!(
            split_by_days(total, exact, &[27, 30, 31, 31, 7]),
            vec![
                a("17753.42"),
                a("19726.03"),
                a("20383.56"),
                a("20383.56"),
                a("4602.75")
            ]
        );
        // 20 000 × 12 / 365 = 657.534… → 657.53 is shown; the payment takes it unrounded.
        assert_eq!(daily_from_salary(a("20000"), dec!(1), 12, 365), a("657.53"));
        // 20 000 × 1 / 31 = 645.161… → 645.16
        assert_eq!(daily_from_salary(a("20000"), dec!(1), 1, 31), a("645.16"));
    }
}
