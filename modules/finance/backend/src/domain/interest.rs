//! The interest of a period: the day-count conventions, the unrounded interest of one day and of a
//! constant balance over several days, and the monthly rate of the constant periodic rate. The
//! caller rounds the sum of a period once.

use chrono::{Datelike, NaiveDate};
use engine::typed::FieldEnum;
use kernel::{Amount, Exact, Percent};

use super::dates::{is_last_day, is_leap};

/// A whole number as an exact value (the weight of a day, the days of a year).
fn whole(n: i64) -> Exact {
    Exact::from(Amount::from_int(n))
}

/// Day-count convention of a contract (`dayCount`; blank means факт/факт,
/// [`DayCount::or_default`]).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum DayCount {
    /// Факт/факт: the base is 365 or 366, depending on the year of the day.
    #[value(code = "ACT_ACT", label = "Факт/факт")]
    ActAct,
    /// Факт/365.
    #[value(code = "ACT_365", label = "Факт/365")]
    Act365,
    /// Факт/360.
    #[value(code = "ACT_360", label = "Факт/360")]
    Act360,
    /// 30/360: every calendar month has 30 days (the 31st does not count, the end of February is
    /// topped up to 30), and the year has 360.
    #[value(code = "30_360", label = "30/360")]
    Thirty360,
}

impl DayCount {
    /// The convention of a field; blank means факт/факт.
    pub fn or_default(v: Option<DayCount>) -> DayCount {
        // saturate: a blank convention is факт/факт (the doc comment above)
        v.unwrap_or(DayCount::ActAct)
    }

    /// Weight of one calendar day in days of the base (a whole number of days).
    pub fn weight(self, d: NaiveDate) -> i64 {
        match self {
            DayCount::Thirty360 => {
                if d.day() == 31 {
                    0
                } else if d.month() == 2 && is_last_day(d) {
                    // 28 February counts as 3 days (29 February as 2), since the month has 30.
                    i64::from(31 - d.day())
                } else {
                    1
                }
            }
            DayCount::ActAct | DayCount::Act365 | DayCount::Act360 => 1,
        }
    }

    /// The number of days in the base year for day `d`.
    pub fn base(self, d: NaiveDate) -> i64 {
        match self {
            DayCount::ActAct => {
                if is_leap(d.year()) {
                    366
                } else {
                    365
                }
            }
            DayCount::Act365 => 365,
            DayCount::Act360 | DayCount::Thirty360 => 360,
        }
    }
}

/// How the interest of a period is measured (`interestMethod`; blank means daily, except for a
/// finance lease, [`crate::model::terms`]).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum InterestMethod {
    /// Daily on the actual balance.
    #[value(code = "DAILY", label = "Щоденно на фактичний залишок")]
    Daily,
    /// Constant periodic rate `rate / 12` on the balance at the start of the period (finance
    /// lease).
    #[value(code = "PERIODIC", label = "Постійна періодична ставка (ставка / 12)")]
    Periodic,
}

/// Days of an interest period, counted in days of its base, as the «Днів» field of a schedule shows
/// them: a whole number, stored as the field's decimal number (`"31"`) and written that way in the
/// answers of the methods (`finance.schedule.calculate`, `finance.interest.calculate`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(transparent)]
pub struct BaseDays(pub i64);

impl std::fmt::Display for BaseDays {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Display::fmt(&self.0, f)
    }
}

impl std::ops::AddAssign for BaseDays {
    fn add_assign(&mut self, rhs: BaseDays) {
        self.0 += rhs.0;
    }
}

impl serde::Serialize for BaseDays {
    /// A string of the whole number, as the decimal number of the field was written (`"31"`).
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(&self.0)
    }
}

impl schemars::JsonSchema for BaseDays {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "FinanceBaseDays".into()
    }

    fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({
            "type": "string",
            "pattern": "^-?\\d+$",
        })
    }
}

impl engine::typed::FieldValue for BaseDays {
    const KINDS: &'static [engine::meta::FieldKind] = &[engine::meta::FieldKind::Decimal];

    fn field_meta(name: &str, label: &str) -> engine::meta::FieldMeta {
        engine::meta::FieldMeta::decimal(name, label)
    }

    /// A whole number of days; a fraction or a number beyond the days of any term is an error
    /// of the field, not a truncated or zero count.
    fn read_value(key: &str, v: Option<&serde_json::Value>) -> engine::Result<Option<Self>> {
        use rust_decimal::prelude::ToPrimitive;
        let Some(d) = engine::fields::value::opt_decimal(key, v)? else {
            return Ok(None);
        };
        match d.fract().is_zero().then(|| d.to_i64()).flatten() {
            Some(n) => Ok(Some(BaseDays(n))),
            None => Err(engine::Error::field(
                key,
                format!("Кількість днів має бути цілим числом, а не «{d}»"),
            )),
        }
    }

    fn write_value(&self) -> serde_json::Value {
        serde_json::Value::String(self.0.to_string())
    }
}

/// A report column of days («Днів», «Днів у році»): a decimal number.
impl engine::typed::ColumnValue for BaseDays {
    const COL_TYPE: &'static str = "decimal";
}

/// Sum of the day weights of `[from, to)`, in days of the base.
pub fn days(dc: DayCount, from: NaiveDate, to: NaiveDate) -> i64 {
    let mut total = 0;
    let mut d = from;
    while d < to {
        total += dc.weight(d);
        d = kernel::dates::next_day(d);
    }
    total
}

/// Unrounded interest of one day: `balance × rate % × weight / base`.
pub fn daily(balance: Amount, rate: Percent, dc: DayCount, d: NaiveDate) -> Exact {
    if balance.is_zero() || rate.is_zero() {
        return Exact::ZERO;
    }
    ((Exact::from(balance) * rate) * whole(dc.weight(d)))
        .checked_div(whole(dc.base(d)))
        // saturate: the base of the day count is a positive number of days
        .unwrap_or(Exact::ZERO)
}

/// Unrounded interest of a constant balance over `[from, to)`.
pub fn interest_raw(
    balance: Amount,
    rate: Percent,
    dc: DayCount,
    from: NaiveDate,
    to: NaiveDate,
) -> Exact {
    let mut total = Exact::ZERO;
    let mut d = from;
    while d < to {
        total += daily(balance, rate, dc, d);
        d = kernel::dates::next_day(d);
    }
    total
}

/// Monthly rate `i = rate / 12 / 100` (a fraction).
pub fn monthly_rate(rate: Percent) -> Exact {
    Exact::new(rate.value())
        .checked_div(whole(1200))
        // saturate: the divisor is 1200
        .unwrap_or(Exact::ZERO)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::test_util::{a, d};
    use kernel::Rounding;
    use proptest::prelude::*;

    fn pct(n: i64) -> Percent {
        Percent::from_int(n)
    }

    #[test]
    fn thirty_360_counts_thirty_days_a_month() {
        let dc = DayCount::Thirty360;
        // 16–31 March: 15 days (the 31st does not count)
        assert_eq!(days(dc, d("2026-03-16"), d("2026-04-01")), 15);
        assert_eq!(days(dc, d("2026-04-01"), d("2026-05-01")), 30);
        // February is topped up to 30
        assert_eq!(days(dc, d("2026-02-01"), d("2026-03-01")), 30);
        assert_eq!(days(dc, d("2028-02-01"), d("2028-03-01")), 30);
        assert_eq!(days(DayCount::ActAct, d("2026-02-01"), d("2026-03-01")), 28);
    }

    /// 100 000,00 at 18 % for the ten days 01.03–10.03 (the day of the repayment, 11.03, is not
    /// charged) under every base, rounded once: 100 000 × 18 % × 10 / base.
    #[test]
    fn ten_days_of_interest_by_the_base() {
        let p = a("100000");
        let ten = |dc: DayCount, from: &str, to: &str| {
            interest_raw(p, pct(18), dc, d(from), d(to)).round(Rounding::Kopeck)
        };
        // 18 000 × 10 / 365 = 493,150… → 493,15
        assert_eq!(
            ten(DayCount::ActAct, "2026-03-01", "2026-03-11"),
            a("493.15")
        );
        // A leap year: 18 000 × 10 / 366 = 491,803… → 491,80; факт/365 keeps 365.
        assert_eq!(
            ten(DayCount::ActAct, "2028-03-01", "2028-03-11"),
            a("491.80")
        );
        assert_eq!(
            ten(DayCount::Act365, "2028-03-01", "2028-03-11"),
            a("493.15")
        );
        // 18 000 × 10 / 360 = 500,00
        assert_eq!(
            ten(DayCount::Act360, "2026-03-01", "2026-03-11"),
            a("500.00")
        );
        // 30/360 over 31.01–01.02: the 31st weighs nothing, so one day is 18 000 / 360 = 50,00.
        assert_eq!(
            ten(DayCount::Thirty360, "2026-01-31", "2026-02-02"),
            a("50.00")
        );
    }

    /// Факт/факт takes the base of every day's own year: 31.12.2027 / 365 + 01.01.2028 / 366 =
    /// 49,315 068… + 49,180 327… = 98,495 39… → 98,50 (not two roundings 49,32 + 49,18).
    #[test]
    fn act_act_across_a_new_year_takes_the_base_of_each_day() {
        let raw = interest_raw(
            a("100000"),
            pct(18),
            DayCount::ActAct,
            d("2027-12-31"),
            d("2028-01-02"),
        );
        assert_eq!(raw.round(Rounding::Kopeck), a("98.50"));
        assert_eq!(
            daily(a("100000"), pct(18), DayCount::ActAct, d("2028-01-01")),
            whole(18000).checked_div(whole(366)).unwrap()
        );
        assert_eq!(
            daily(Amount::ZERO, pct(18), DayCount::ActAct, d("2028-01-01")),
            Exact::ZERO
        );
        // The monthly rate of the constant periodic rate: 12 % / 12 = 1 % = 0,01.
        assert_eq!(
            monthly_rate(pct(12)),
            whole(1).checked_div(whole(100)).unwrap()
        );
    }

    proptest! {
        /// Cutting a period at any day does not change its rounded interest (cumulative
        /// rounding).
        #[test]
        fn cut_period_keeps_the_sum(cut in 1i64..30) {
            let (from, to) = (d("2026-04-01"), d("2026-05-01"));
            let mid = from + chrono::Days::new(cut as u64);
            let k = Rounding::Kopeck;
            let raw = |f, t| interest_raw(a("105000"), pct(20), DayCount::Act365, f, t);
            let full = raw(from, to).round(k);
            let part1 = raw(from, mid).round(k);
            let part2 = full - part1;
            let cumulative = (raw(from, mid) + raw(mid, to)).round(k);
            prop_assert_eq!(part1 + part2, cumulative);
        }
    }
}
