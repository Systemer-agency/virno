use std::fmt;
use std::str::FromStr;

use chrono::{Datelike, NaiveDate};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::{KernelError, Month, Year};

/// Calendar month (`"YYYY-MM"`), the unit of closing and reporting.
///
/// The year is within chrono's range (the years of [`NaiveDate::MIN`]..=[`NaiveDate::MAX`]), so the
/// first and last day of every period exist. [`Period::new`] and parsing accept the years
/// `1..=9999`, [`Period::of`] takes the year of a date, and the steps ([`Period::next`],
/// [`Period::add_months`] …) saturate at the ends of chrono's range, more than 260 000 years away
/// from the dates the engine accepts (`kernel::dates`).
#[must_use]
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Period {
    year: i32,
    month: Month,
}

impl Period {
    /// Creates a period; the month must be in `1..=12` and the year in `1..=9999`.
    pub fn new(year: i32, month: u32) -> Result<Self, KernelError> {
        let invalid = || KernelError::InvalidPeriod {
            input: format!("{year:04}-{month:02}"),
        };
        let year = Year::new(year).map_err(|_| invalid())?;
        let month = Month::new(month).map_err(|_| invalid())?;
        Ok(Period::from_parts(year, month))
    }

    /// A period in a `const`, for the macro [`crate::period!`]: the month in `1..=12`, the year
    /// in `1..=9999` (as [`Period::new`]); `None` otherwise.
    #[doc(hidden)]
    pub const fn checked(year: i32, month: u32) -> Option<Period> {
        if year < 1 || year > 9999 {
            return None;
        }
        match Month::checked(month) {
            Some(month) => Some(Period { year, month }),
            None => None,
        }
    }

    /// The period of a year and a month: the two cannot be swapped, and both are valid.
    pub fn from_parts(year: Year, month: Month) -> Period {
        Period {
            year: year.get(),
            month,
        }
    }

    /// The period containing `date`.
    pub fn of(date: NaiveDate) -> Self {
        Period {
            year: date.year(),
            month: Month::of(date),
        }
    }

    #[must_use]
    pub fn year(self) -> i32 {
        self.year
    }

    #[must_use]
    pub fn month(self) -> u32 {
        self.month.get()
    }

    /// The month of the period as a [`Month`].
    pub fn month_of(self) -> Month {
        self.month
    }

    /// Quarter number `1..=4`.
    #[must_use]
    pub fn quarter(self) -> u32 {
        self.month.quarter()
    }

    #[must_use]
    pub fn first_day(self) -> NaiveDate {
        // The year is within chrono's range (an invariant of the type), and that range is made of
        // whole years.
        crate::dates::existing(NaiveDate::from_ymd_opt(self.year, self.month(), 1))
    }

    #[must_use]
    pub fn last_day(self) -> NaiveDate {
        let first = self.first_day();
        // Day 28 exists in every month; the last day is the latest of 28..=31 that exists.
        crate::dates::existing((28..=31).rev().find_map(|day| first.with_day(day)))
    }

    /// Number of calendar days in the month.
    #[must_use]
    pub fn days(self) -> u32 {
        self.last_day().day()
    }

    pub fn next(self) -> Self {
        self.add_months(1)
    }

    pub fn prev(self) -> Self {
        self.add_months(-1)
    }

    /// Adds (or subtracts) a number of months, saturating at the ends of chrono's range.
    pub fn add_months(self, months: i32) -> Self {
        Period::of(crate::dates::add_months(self.first_day(), months))
    }

    /// Number of months from `self` to `other` (`other - self`).
    #[must_use]
    pub fn months_until(self, other: Period) -> i32 {
        let month = |p: Period| i32::from(p.month.index0());
        (other.year - self.year) * 12 + month(other) - month(self)
    }

    #[must_use]
    pub fn is_quarter_end(self) -> bool {
        self.month().is_multiple_of(3)
    }

    #[must_use]
    pub fn is_year_end(self) -> bool {
        self.month == Month::DECEMBER
    }

    /// January of the same year.
    pub fn year_start(self) -> Self {
        Period {
            year: self.year,
            month: Month::JANUARY,
        }
    }

    /// First month of the quarter.
    pub fn quarter_start(self) -> Self {
        Period {
            year: self.year,
            month: self.month.quarter_start(),
        }
    }

    /// Last month of the quarter (March, June, September, December).
    pub fn quarter_end(self) -> Self {
        self.quarter_start().add_months(2)
    }

    /// First month of the next quarter (the month after [`Period::quarter_end`]).
    pub fn next_quarter_start(self) -> Self {
        self.quarter_start().add_months(3)
    }

    /// The same month of the previous quarter (three months back: June → March).
    pub fn prev_quarter(self) -> Self {
        self.add_months(-3)
    }

    /// December of the same year.
    pub fn year_end(self) -> Self {
        Period {
            year: self.year,
            month: Month::DECEMBER,
        }
    }

    #[must_use]
    pub fn contains(self, date: NaiveDate) -> bool {
        date.year() == self.year && date.month() == self.month()
    }

    /// Inclusive iterator over the periods `self..=to`.
    pub fn through(self, to: Period) -> impl Iterator<Item = Period> {
        let mut current = Some(self);
        std::iter::from_fn(move || {
            let p = current.filter(|p| *p <= to)?;
            let next = p.next();
            // The last period of chrono's range has no next one.
            current = (next != p).then_some(next);
            Some(p)
        })
    }

    /// Ukrainian label, e.g. «березень 2026».
    #[must_use]
    pub fn label_ua(self) -> String {
        format!("{} {}", self.month.label_ua(), self.year)
    }
}

impl fmt::Display for Period {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:04}-{:02}", self.year, self.month)
    }
}

impl fmt::Debug for Period {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Period({self})")
    }
}

impl FromStr for Period {
    type Err = KernelError;
    fn from_str(input: &str) -> Result<Self, Self::Err> {
        let err = || KernelError::InvalidPeriod {
            input: input.to_string(),
        };
        let s = input.trim();
        let (y, m) = s.split_once('-').ok_or_else(err)?;
        if y.len() != 4 || m.len() != 2 {
            return Err(err());
        }
        let year: i32 = y.parse().map_err(|_| err())?;
        let month: u32 = m.parse().map_err(|_| err())?;
        Period::new(year, month).map_err(|_| err())
    }
}

impl Serialize for Period {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Period {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = String::deserialize(deserializer)?;
        s.parse().map_err(serde::de::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str) -> Period {
        s.parse().unwrap()
    }

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    #[test]
    fn parse_and_format() {
        assert_eq!(p("2026-03").to_string(), "2026-03");
        assert_eq!(p("2026-03"), Period::new(2026, 3).unwrap());
        for bad in [
            "2026-13", "2026-00", "2026-3", "26-03", "2026/03", "abcd-ef", "",
        ] {
            assert!(bad.parse::<Period>().is_err(), "{bad}");
        }
        assert_eq!(
            "2026-13".parse::<Period>().unwrap_err().to_string(),
            "Некоректний період «2026-13», очікується формат РРРР-ММ"
        );
    }

    #[test]
    fn boundaries() {
        assert_eq!(p("2026-02").first_day(), d(2026, 2, 1));
        assert_eq!(p("2026-02").last_day(), d(2026, 2, 28));
        assert_eq!(p("2028-02").last_day(), d(2028, 2, 29));
        assert_eq!(p("2026-12").last_day(), d(2026, 12, 31));
        assert_eq!(p("2026-04").days(), 30);
        assert_eq!(Period::of(d(2026, 7, 15)), p("2026-07"));
        assert!(p("2026-07").contains(d(2026, 7, 31)));
        assert!(!p("2026-07").contains(d(2026, 8, 1)));
    }

    #[test]
    fn navigation() {
        assert_eq!(p("2026-12").next(), p("2027-01"));
        assert_eq!(p("2026-01").prev(), p("2025-12"));
        assert_eq!(p("2026-01").add_months(-1), p("2025-12"));
        assert_eq!(p("2026-11").add_months(14), p("2028-01"));
        assert_eq!(p("2026-01").months_until(p("2027-03")), 14);
        assert_eq!(p("2026-05").quarter(), 2);
        assert_eq!(p("2026-05").quarter_start(), p("2026-04"));
        assert_eq!(p("2026-05").year_start(), p("2026-01"));
        assert_eq!(p("2026-05").quarter_end(), p("2026-06"));
        assert_eq!(p("2026-12").quarter_end(), p("2026-12"));
        assert_eq!(p("2026-11").next_quarter_start(), p("2027-01"));
        assert_eq!(p("2026-04").next_quarter_start(), p("2026-07"));
        assert_eq!(p("2026-03").prev_quarter(), p("2025-12"));
        assert_eq!(p("2026-09").prev_quarter(), p("2026-06"));
        assert_eq!(p("2026-05").year_end(), p("2026-12"));
        // The named operations are the arithmetic they replace (law-literals).
        for m in p("2025-01").through(p("2027-12")) {
            assert_eq!(m.quarter_end(), m.quarter_start().add_months(2));
            assert_eq!(m.next_quarter_start(), m.quarter_start().add_months(3));
            assert_eq!(m.prev_quarter(), m.add_months(-3));
            assert_eq!(m.year_end(), m.year_start().add_months(11));
        }
        assert!(p("2026-06").is_quarter_end());
        assert!(!p("2026-05").is_quarter_end());
        assert!(p("2026-12").is_year_end());
        let months: Vec<_> = p("2025-11").through(p("2026-02")).collect();
        assert_eq!(
            months,
            vec![p("2025-11"), p("2025-12"), p("2026-01"), p("2026-02")]
        );
        assert_eq!(p("2026-03").through(p("2026-02")).count(), 0);
        assert!(p("2025-12") < p("2026-01"));
    }

    #[test]
    fn labels_and_serde() {
        assert_eq!(p("2026-03").label_ua(), "березень 2026");
        assert_eq!(
            serde_json::to_value(p("2026-03")).unwrap(),
            serde_json::json!("2026-03")
        );
        let back: Period = serde_json::from_value(serde_json::json!("2026-11")).unwrap();
        assert_eq!(back, p("2026-11"));
    }
}
