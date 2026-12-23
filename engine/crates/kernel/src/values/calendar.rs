//! A year and a month of the year, [`Year`] (`2026`) and [`Month`] (`1..=12`), kept apart from all
//! other numbers: a report's «рік» parameter, the year of a numbering, the month of a period. A
//! month of the year is neither a number of months (`months: u32` of a base period) nor a quarter,
//! and a year is not a count. [`crate::Period`] combines the two.
//!
//! In JSON it is a number (`2026`, `3`), as parameters are written; reading also accepts the number
//! as a string (`"2026"`, `"03"`), like `Fields::opt_i64`.
//!
//! ```
//! use kernel::{Month, Period, Year};
//! let p = Period::from_parts(Year::new(2026).unwrap(), Month::new(3).unwrap());
//! assert_eq!(p.to_string(), "2026-03");
//! assert_eq!(p.month_of().label_ua(), "березень");
//! ```
//!
//! A year and a month cannot be swapped, and neither is a plain number:
//!
//! ```compile_fail,E0308
//! use kernel::{Month, Period, Year};
//! let _ = Period::from_parts(Month::new(3).unwrap(), Year::new(2026).unwrap());
//! ```
//!
//! ```compile_fail,E0369
//! use kernel::Year;
//! let _ = Year::new(2026).unwrap() + 1; // a year is not a number to add to
//! ```

use std::fmt;
use std::str::FromStr;

use chrono::Datelike;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use super::{ValueError, ValueKind, scalar_text};
use crate::{Date, Period};

/// The Ukrainian names of the months, nominative («березень»), as [`Period::label_ua`] writes
/// them.
pub(crate) const MONTHS_UA: [&str; 12] = [
    "січень",
    "лютий",
    "березень",
    "квітень",
    "травень",
    "червень",
    "липень",
    "серпень",
    "вересень",
    "жовтень",
    "листопад",
    "грудень",
];

pub use year::Year;

/// [`Year`] lives in its own module: only its constructors create it, and the rest of the file must
/// use them (the compiler checks this).
mod year {
    use super::*;

    /// A calendar year, `1..=9999` — the years a [`Period`] takes.
    #[must_use]
    #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
    #[repr(transparent)]
    pub struct Year(i32);

    impl Year {
        /// The first and last years a value can hold (the same as in [`Period::new`]).
        pub const MIN: i32 = 1;
        pub const MAX: i32 = 9999;

        fn error(input: &str) -> ValueError {
            ValueError::new(
                ValueKind::Year,
                input,
                format!(
                    "Некоректний рік «{input}»: очікується число від 1 до 9999, наприклад 2026"
                ),
            )
        }

        /// A year in `1..=9999`.
        pub fn new(year: i32) -> Result<Self, ValueError> {
            if (Self::MIN..=Self::MAX).contains(&year) {
                Ok(Year(year))
            } else {
                Err(Self::error(&year.to_string()))
            }
        }

        /// The year of a date (the dates the engine accepts are within the range, `parse_date`).
        pub fn of(date: Date) -> Self {
            Year(date.year().clamp(Self::MIN, Self::MAX))
        }

        /// The number of the year.
        #[must_use]
        pub fn get(self) -> i32 {
            self.0
        }

        #[must_use]
        pub fn first_day(self) -> Date {
            // Years 1..=9999 are within chrono's range, which covers whole years.
            crate::dates::existing(Date::from_ymd_opt(self.0, 1, 1))
        }

        #[must_use]
        pub fn last_day(self) -> Date {
            // Years 1..=9999 are within chrono's range, which covers whole years.
            crate::dates::existing(Date::from_ymd_opt(self.0, 12, 31))
        }

        #[must_use]
        pub fn contains(self, date: Date) -> bool {
            date.year() == self.0
        }

        /// The year before; `None` before the year 1.
        #[must_use]
        pub fn prev(self) -> Option<Self> {
            // saturate: a year outside the range of `Year` gives `None`
            Year::new(self.0 - 1).ok()
        }

        /// The year after; `None` after 9999.
        #[must_use]
        pub fn next(self) -> Option<Self> {
            // saturate: a year outside the range of `Year` gives `None`
            Year::new(self.0 + 1).ok()
        }

        /// January of the year.
        pub fn first_period(self) -> Period {
            Period::from_parts(self, Month::JANUARY)
        }

        /// December of the year.
        pub fn last_period(self) -> Period {
            Period::from_parts(self, Month::DECEMBER)
        }
    }

    impl fmt::Display for Year {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            fmt::Display::fmt(&self.0, f)
        }
    }

    impl fmt::Debug for Year {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            write!(f, "Year({})", self.0)
        }
    }

    impl FromStr for Year {
        type Err = ValueError;
        /// Parses the year's digits; surrounding spaces are allowed (`Fields::opt_i64` trims them).
        fn from_str(input: &str) -> Result<Self, ValueError> {
            let text = input.trim();
            if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) {
                return Err(Self::error(input));
            }
            text.parse::<i32>()
                // saturate: a text that is not a year gives `None`
                .ok()
                // saturate: a number outside the range of `Year` gives `None`
                .and_then(|y| Year::new(y).ok())
                .ok_or_else(|| Self::error(input))
        }
    }

    impl Serialize for Year {
        fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
            serializer.serialize_i32(self.0)
        }
    }

    impl<'de> Deserialize<'de> for Year {
        fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
            let text = scalar_text(deserializer, "рік (число)")?;
            text.parse().map_err(serde::de::Error::custom)
        }
    }
}

pub use month::Month;

/// [`Month`] lives in its own module: only its constructors create it, and the rest of the file
/// must use them (the compiler checks this).
mod month {
    use super::*;

    /// A month of the year, `1..=12` (січень — 1).
    #[must_use]
    #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
    #[repr(transparent)]
    pub struct Month(u8);

    impl Month {
        pub const JANUARY: Month = Month(1);
        pub const MARCH: Month = Month(3);
        pub const JUNE: Month = Month(6);
        pub const SEPTEMBER: Month = Month(9);
        pub const DECEMBER: Month = Month(12);

        /// The months in their order: `ALL[i]` is the month `i + 1`.
        const ALL: [Month; 12] = [
            Month(1),
            Month(2),
            Month(3),
            Month(4),
            Month(5),
            Month(6),
            Month(7),
            Month(8),
            Month(9),
            Month(10),
            Month(11),
            Month(12),
        ];

        fn error(input: &str) -> ValueError {
            ValueError::new(
                ValueKind::Month,
                input,
                format!("Некоректний місяць «{input}»: очікується число від 1 до 12"),
            )
        }

        /// A month `1..=12`.
        pub fn new(month: u32) -> Result<Self, ValueError> {
            match u8::try_from(month) {
                Ok(m @ 1..=12) => Ok(Month(m)),
                _ => Err(Self::error(&month.to_string())),
            }
        }

        /// A month `1..=12` in a `const` (the macro [`crate::period!`]); `None` out of the range.
        pub(crate) const fn checked(month: u32) -> Option<Month> {
            match month {
                1 => Some(Month(1)),
                2 => Some(Month(2)),
                3 => Some(Month(3)),
                4 => Some(Month(4)),
                5 => Some(Month(5)),
                6 => Some(Month(6)),
                7 => Some(Month(7)),
                8 => Some(Month(8)),
                9 => Some(Month(9)),
                10 => Some(Month(10)),
                11 => Some(Month(11)),
                12 => Some(Month(12)),
                _ => None,
            }
        }

        /// The month of a date.
        #[expect(clippy::expect_used, reason = "chrono's month of a date is 1..=12")]
        pub fn of(date: Date) -> Self {
            Month::new(date.month()).expect("chrono's month of a date is 1..=12")
        }

        /// Every month, January to December.
        pub fn all() -> impl Iterator<Item = Month> {
            Month::ALL.into_iter()
        }

        /// The number of the month, `1..=12`.
        #[must_use]
        pub fn get(self) -> u32 {
            u32::from(self.0)
        }

        /// The zero-based month number, `0..=11` (January is 0).
        #[must_use]
        pub fn index0(self) -> u8 {
            self.0 - 1
        }

        /// The quarter of the month, `1..=4`.
        #[must_use]
        pub fn quarter(self) -> u32 {
            (self.get() - 1) / 3 + 1
        }

        /// The first month of this month's quarter (January, April, July, October).
        pub fn quarter_start(self) -> Month {
            Month(self.index0() / 3 * 3 + 1)
        }

        /// The month name in the nominative, in lower case («березень»).
        #[must_use]
        pub fn label_ua(self) -> &'static str {
            MONTHS_UA[usize::from(self.index0())]
        }
    }

    impl fmt::Display for Month {
        /// The month number (`3`), as written to JSON.
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            fmt::Display::fmt(&self.0, f)
        }
    }

    impl fmt::Debug for Month {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            write!(f, "Month({})", self.0)
        }
    }

    impl FromStr for Month {
        type Err = ValueError;
        /// The number of the month with or without a leading zero (`3`, `03`), spaces around
        /// allowed.
        fn from_str(input: &str) -> Result<Self, ValueError> {
            let text = input.trim();
            if text.is_empty() || text.len() > 2 || !text.bytes().all(|b| b.is_ascii_digit()) {
                return Err(Self::error(input));
            }
            text.parse::<u32>()
                // saturate: a text that is not a month gives `None`
                .ok()
                // saturate: a number out of 1–12 is no month (`None` of the API)
                .and_then(|m| Month::new(m).ok())
                .ok_or_else(|| Self::error(input))
        }
    }

    impl Serialize for Month {
        fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
            serializer.serialize_u8(self.0)
        }
    }

    impl<'de> Deserialize<'de> for Month {
        fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
            let text = scalar_text(deserializer, "місяць (число від 1 до 12)")?;
            text.parse().map_err(serde::de::Error::custom)
        }
    }
}

impl Period {
    /// The period's year as a [`Year`]. A period outside `1..=9999` (a date past the years the
    /// engine accepts, a step saturated at chrono's range) takes the nearest year in the range, as
    /// [`Year::of`] does, and never yields a `Year` outside its range.
    pub fn year_of(self) -> Year {
        Year::of(self.first_day())
    }
}

#[cfg(feature = "schema")]
impl schemars::JsonSchema for Year {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "Year".into()
    }

    fn schema_id() -> std::borrow::Cow<'static, str> {
        "kernel::Year".into()
    }

    fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({
            "type": "integer",
            "title": "Рік",
            "minimum": 1,
            "maximum": 9999,
            "examples": [2026],
        })
    }
}

#[cfg(feature = "schema")]
impl schemars::JsonSchema for Month {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "Month".into()
    }

    fn schema_id() -> std::borrow::Cow<'static, str> {
        "kernel::Month".into()
    }

    fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({
            "type": "integer",
            "title": "Місяць",
            "minimum": 1,
            "maximum": 12,
            "examples": [3],
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use serde_json::json;

    /// A period past 9999 must not give a year outside the range of the type: `Period::year_of` may
    /// not construct a `Year` directly.
    #[test]
    fn the_year_of_a_period_is_within_the_range_of_a_year() {
        let far = Period::of(Date::from_ymd_opt(12_000, 5, 1).unwrap());
        assert_eq!(far.year_of().get(), Year::MAX);
        let early = Period::of(Date::from_ymd_opt(-5, 5, 1).unwrap());
        assert_eq!(early.year_of().get(), Year::MIN);
        assert_eq!("2026-03".parse::<Period>().unwrap().year_of().get(), 2026);
    }

    #[test]
    fn years() {
        let y: Year = "2026".parse().unwrap();
        assert_eq!(y.get(), 2026);
        assert_eq!(" 2026 ".parse::<Year>().unwrap(), y);
        assert_eq!(y.first_day(), Date::from_ymd_opt(2026, 1, 1).unwrap());
        assert_eq!(y.last_day(), Date::from_ymd_opt(2026, 12, 31).unwrap());
        assert!(y.contains(Date::from_ymd_opt(2026, 7, 1).unwrap()));
        assert_eq!(y.prev().unwrap().get(), 2025);
        assert_eq!(Year::new(9999).unwrap().next(), None);
        assert_eq!(y.first_period().to_string(), "2026-01");
        assert_eq!(y.last_period().to_string(), "2026-12");
        assert_eq!(Year::of(Date::from_ymd_opt(2026, 3, 5).unwrap()), y);
        for bad in ["", "20x6", "-1", "0", "10000", "2026.0"] {
            let err = bad.parse::<Year>().unwrap_err();
            assert_eq!(err.kind(), ValueKind::Year, "{bad}");
        }
        assert_eq!(
            "20x6".parse::<Year>().unwrap_err().to_string(),
            "Некоректний рік «20x6»: очікується число від 1 до 9999, наприклад 2026"
        );
        assert_eq!(serde_json::to_value(y).unwrap(), json!(2026));
        assert_eq!(serde_json::from_value::<Year>(json!("2026")).unwrap(), y);
        assert_eq!(serde_json::from_value::<Year>(json!(2026)).unwrap(), y);
        assert!(serde_json::from_value::<Year>(json!(true)).is_err());
    }

    #[test]
    fn months() {
        let m: Month = "03".parse().unwrap();
        assert_eq!(m, Month::new(3).unwrap());
        assert_eq!(m.label_ua(), "березень");
        assert_eq!(m.quarter(), 1);
        assert_eq!(Month::new(12).unwrap().quarter(), 4);
        assert_eq!(Month::all().count(), 12);
        for bad in ["0", "13", "", "003", "1.5", "x"] {
            assert!(bad.parse::<Month>().is_err(), "{bad}");
        }
        assert!(Month::new(0).is_err() && Month::new(256 + 3).is_err());
        assert_eq!(
            "13".parse::<Month>().unwrap_err().to_string(),
            "Некоректний місяць «13»: очікується число від 1 до 12"
        );
        assert_eq!(serde_json::to_value(m).unwrap(), json!(3));
        assert_eq!(serde_json::from_value::<Month>(json!("3")).unwrap(), m);
        assert_eq!(serde_json::from_value::<Month>(json!(3)).unwrap(), m);
    }

    #[test]
    fn periods_of_parts() {
        let p: Period = "2026-11".parse().unwrap();
        assert_eq!(p.year_of().get(), 2026);
        assert_eq!(p.month_of().get(), 11);
        assert_eq!(Period::from_parts(p.year_of(), p.month_of()), p);
        for m in Month::all() {
            let label = Period::from_parts(Year::new(2026).unwrap(), m).label_ua();
            assert_eq!(label, format!("{} 2026", m.label_ua()));
        }
    }

    proptest! {
        #[test]
        fn text_round_trip(y in 1i32..=9999, m in 1u32..=12) {
            let year = Year::new(y).unwrap();
            prop_assert_eq!(year.to_string().parse::<Year>().unwrap(), year);
            let month = Month::new(m).unwrap();
            prop_assert_eq!(month.to_string().parse::<Month>().unwrap(), month);
            let json = serde_json::to_value(month).unwrap();
            prop_assert_eq!(serde_json::from_value::<Month>(json).unwrap(), month);
        }
    }
}
