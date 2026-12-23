//! The calendar of payments: the payment day of the month (`paymentDay`: 1–31 or the last day,
//! clamped to a shorter month), monthly payment dates and the dates of a bullet loan up to its
//! maturity.

use chrono::{Datelike, NaiveDate};
use engine::fields::value as json_value;
use engine::meta::{FieldKind, FieldMeta};
use engine::typed::FieldValue;
use kernel::Period;
use serde_json::Value;

/// Payment day of the month (`paymentDay`): 1–31 or the last day.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PayDay {
    Day(u32),
    Last,
}

impl PayDay {
    /// `1`–`31` or `last`; empty gives `None`.
    pub fn parse(value: &str) -> Option<Self> {
        let v = value.trim();
        if v == LAST {
            return Some(PayDay::Last);
        }
        match v.parse::<u32>() {
            Ok(d) if (1..=31).contains(&d) => Some(PayDay::Day(d)),
            _ => None,
        }
    }

    /// The day of this payment day in a month (clamped to the last day of a shorter month).
    pub fn in_month(self, month: Period) -> NaiveDate {
        let last = month.last_day();
        match self {
            PayDay::Last => last,
            // saturate: the day of the month is cut to its last day: it exists
            PayDay::Day(d) => last.with_day(d.min(last.day())).unwrap_or(last),
        }
    }

    pub fn of(date: NaiveDate) -> Self {
        if is_last_day(date) && date.day() < 31 && date.day() != 30 {
            // 28/29 February as the first payment date means «the last day»
            PayDay::Last
        } else {
            PayDay::Day(date.day())
        }
    }
}

/// The values of `paymentDay` besides the days 1–31.
#[derive(Debug, Clone, Copy, PartialEq, Eq, engine::CodeEnum)]
#[code_enum(closed)]
pub enum PayDayMark {
    #[value(code = "LAST", label = "Останній день місяця")]
    Last,
}

/// The code of «the last day of the month» (`paymentDay`).
const LAST: &str = PayDayMark::Last.code();

/// The values of `paymentDay`: 1–31 and «last».
fn payment_days() -> Vec<(String, String)> {
    let mut v: Vec<(String, String)> = (1..=31).map(|d| (d.to_string(), d.to_string())).collect();
    v.push((LAST.into(), PayDayMark::Last.label().into()));
    v
}

/// The payment day as a field of the contract card: the values 1–31 and «last» (a number is read as
/// its text); a malformed value is rejected with the message of the card.
impl FieldValue for PayDay {
    const KINDS: &'static [FieldKind] = &[FieldKind::Enum];

    fn field_meta(name: &str, label: &str) -> FieldMeta {
        let days = payment_days();
        let values: Vec<(&str, &str)> =
            days.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
        FieldMeta::enumeration(name, label, &values)
    }

    fn read_value(key: &str, v: Option<&Value>) -> engine::Result<Option<Self>> {
        match json_value::text(key, key, v)? {
            None => Ok(None),
            Some(s) if s.trim().is_empty() => Ok(None),
            Some(s) => PayDay::parse(&s).map(Some).ok_or_else(|| {
                engine::Error::field(
                    key,
                    "День платежу — число від 1 до 31 або «останній день місяця»",
                )
            }),
        }
    }

    fn write_value(&self) -> Value {
        match self {
            PayDay::Day(d) => Value::String(d.to_string()),
            PayDay::Last => Value::String(LAST.into()),
        }
    }
}

pub fn is_leap(year: i32) -> bool {
    kernel::dates::is_leap_year(year)
}

pub fn is_last_day(d: NaiveDate) -> bool {
    d.succ_opt().is_none_or(|n| n.month() != d.month())
}

/// Payment dates: `count` monthly dates from `first` on the payment day `day`.
pub fn monthly_dates(first: NaiveDate, day: PayDay, count: u32) -> Vec<NaiveDate> {
    let mut out = Vec::new();
    let mut d = first;
    for i in 0..count {
        if i > 0 {
            d = next_month_date(d, day);
        }
        out.push(d);
    }
    out
}

/// The number of payment dates, the `n` of the annuity and of the equal parts.
#[expect(
    clippy::expect_used,
    reason = "more than u32::MAX dates (4 294 967 295 dates, 16 GB) do not fit the memory of a server; monthly dates of chrono's range are fewer than 6.3 million"
)]
pub fn count(dates: &[NaiveDate]) -> u32 {
    u32::try_from(dates.len()).expect("fewer than u32::MAX payment dates")
}

/// The payment date of the next month after `d`.
pub fn next_month_date(d: NaiveDate, day: PayDay) -> NaiveDate {
    day.in_month(Period::of(d).next())
}

/// Monthly dates from `first` through `until` inclusive; `until` itself is the last date when
/// it is not a payment day (the principal of a bullet loan is due at maturity).
pub fn dates_until(first: NaiveDate, day: PayDay, until: NaiveDate) -> Vec<NaiveDate> {
    let mut out = Vec::new();
    let mut d = first;
    while d < until {
        out.push(d);
        d = next_month_date(d, day);
    }
    out.push(until);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::test_util::d;

    fn p(year: i32, month: u32) -> Period {
        Period::new(year, month).unwrap()
    }

    #[test]
    fn bullet_dates_end_at_maturity() {
        let ds = dates_until(d("2026-04-01"), PayDay::Day(1), d("2026-06-01"));
        assert_eq!(ds, vec![d("2026-04-01"), d("2026-05-01"), d("2026-06-01")]);
        let ds = dates_until(d("2026-04-01"), PayDay::Day(1), d("2026-06-15"));
        assert_eq!(ds.last(), Some(&d("2026-06-15")));
    }

    #[test]
    fn a_payment_day_is_clamped_to_a_shorter_month() {
        // The 31st falls on 28 February 2026 and on 29 February 2028 (a leap year).
        assert_eq!(PayDay::Day(31).in_month(p(2026, 2)), d("2026-02-28"));
        assert_eq!(PayDay::Day(31).in_month(p(2028, 2)), d("2028-02-29"));
        assert_eq!(PayDay::Day(31).in_month(p(2026, 4)), d("2026-04-30"));
        assert_eq!(PayDay::Last.in_month(p(2026, 4)), d("2026-04-30"));
        assert_eq!(PayDay::Day(15).in_month(p(2026, 2)), d("2026-02-15"));
        // 31.01 → 28.02 → 31.03: the clamped date does not shift the following months
        assert_eq!(
            monthly_dates(d("2026-01-31"), PayDay::Day(31), 3),
            vec![d("2026-01-31"), d("2026-02-28"), d("2026-03-31")]
        );
    }

    #[test]
    fn the_payment_day_of_a_date() {
        // The end of February means «the last day»; 30 April and 31 March are plain days.
        assert_eq!(PayDay::of(d("2026-02-28")), PayDay::Last);
        assert_eq!(PayDay::of(d("2028-02-29")), PayDay::Last);
        assert_eq!(PayDay::of(d("2026-04-30")), PayDay::Day(30));
        assert_eq!(PayDay::of(d("2026-03-31")), PayDay::Day(31));
        assert_eq!(PayDay::parse("LAST"), Some(PayDay::Last));
        assert_eq!(PayDay::parse(" 5 "), Some(PayDay::Day(5)));
        assert_eq!(PayDay::parse("32"), None);
        assert_eq!(PayDay::parse(""), None);
    }

    #[test]
    fn leap_years_by_the_gregorian_rule() {
        assert!(is_leap(2028));
        assert!(is_leap(2000));
        assert!(!is_leap(2026));
        assert!(!is_leap(2100));
        assert_eq!(p(2028, 2).last_day(), d("2028-02-29"));
        assert!(is_last_day(d("2026-12-31")));
        assert!(!is_last_day(d("2028-02-28")));
    }
}
