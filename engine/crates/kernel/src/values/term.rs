//! A term in whole months ([`Months`]): a count of months, not a calendar month ([`super::Month`],
//! 1–12). The useful life of an asset (П(С)БО 7 п. 26, ПКУ п. 138.3.3) is stored and computed in
//! months, while the minimum terms of the tax groups are set in years (ПКУ пп. 138.3.3: «мінімально
//! допустимі строки … років»). Length of service in payroll, a probation period and the term of an
//! agreement are counts of months too.
//!
//! Years and months convert only by explicit operations: [`Months::of_years`] (each whole year is
//! twelve months) and [`Months::whole_years`] (the full years of a term, rounded down). Comparing a
//! term in months with a number of years, or using a count of months as a calendar month, does not
//! compile:
//!
//! ```
//! use kernel::Months;
//! let life = Months::new(48);
//! assert!(life < Months::of_years(5));
//! assert_eq!(life.whole_years(), 4);
//! ```
//!
//! ```compile_fail,E0308
//! use kernel::Months;
//! let min_years: u32 = 5;
//! let _ = Months::new(48) < min_years; // years are months only by `Months::of_years`
//! ```
//!
//! ```compile_fail,E0308
//! use kernel::{Month, Months};
//! let _: Month = Months::new(3); // a count of months is not a month of the calendar
//! ```
//!
//! **JSON** is the number (`36`), as the cards store it. Reading is as lenient as
//! `Fields::opt_i64`: a number, or a whole number as a string (`"36"`, surrounding spaces allowed);
//! a negative or fractional count is an error.

use std::fmt;
use std::iter::Sum;
use std::ops::Add;
use std::str::FromStr;

use serde::de::{self, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use super::arith::Exact;
use super::{ValueError, ValueKind};
use crate::Date;

/// A count of whole months: a useful life, the months of depreciation of an asset, a length of
/// service.
#[must_use]
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
#[repr(transparent)]
pub struct Months(u32);

impl Months {
    pub const ZERO: Months = Months(0);

    /// `n` months.
    pub const fn new(n: u32) -> Self {
        Months(n)
    }

    /// The months of `years` whole years (a minimum term of a tax group): twelve each.
    pub const fn of_years(years: u32) -> Self {
        Months(years * 12)
    }

    /// The full years of the term, rounded down (`30` months give `2` years).
    #[must_use]
    pub const fn whole_years(self) -> u32 {
        self.0 / 12
    }

    /// The number of months.
    #[must_use]
    pub const fn get(self) -> u32 {
        self.0
    }

    /// Whether the term is zero (a card without a useful life: МНМА, library funds).
    #[must_use]
    pub const fn is_zero(self) -> bool {
        self.0 == 0
    }

    /// The number of months as an exact value (a factor or a divisor of an amount).
    pub fn exact(self) -> Exact {
        Exact::new(self.0.into())
    }

    /// A count read from a card as a whole number (a negative or too large value is no term:
    /// zero).
    pub fn of_count(n: i64) -> Self {
        // saturate: a negative or too large count is not a term and gives zero, as the function's
        // doc says
        Months(u32::try_from(n).unwrap_or(0))
    }

    /// The date `self` months after `date` (the end of a probation period or of an agreement's
    /// term). The day is clamped to the last day of a shorter month (31.01 + 1 is 28.02); `None`
    /// beyond the calendar.
    #[must_use]
    pub fn after(self, date: Date) -> Option<Date> {
        date.checked_add_months(chrono::Months::new(self.0))
    }

    /// The date `self` months before `date`, with the day clamped the same way.
    #[must_use]
    pub fn before(self, date: Date) -> Option<Date> {
        date.checked_sub_months(chrono::Months::new(self.0))
    }

    /// `self − other`, zero when `other` is longer (the months left of a term).
    pub const fn saturating_sub(self, other: Months) -> Months {
        Months(self.0.saturating_sub(other.0))
    }

    pub fn min_of(self, other: Self) -> Self {
        if other < self { other } else { self }
    }

    pub fn max_of(self, other: Self) -> Self {
        if other > self { other } else { self }
    }

    /// The text for the accountant: «36 міс.».
    #[must_use]
    pub fn format_ua(self) -> String {
        format!("{} міс.", self.0)
    }

    fn error(input: &str) -> ValueError {
        ValueError::new(
            ValueKind::Months,
            input,
            format!("Некоректна кількість місяців «{input}»: очікується ціле невід'ємне число"),
        )
    }
}

impl Add for Months {
    type Output = Months;
    fn add(self, rhs: Months) -> Months {
        Months(self.0 + rhs.0)
    }
}

impl Sum for Months {
    fn sum<I: Iterator<Item = Months>>(iter: I) -> Months {
        Months(iter.map(|m| m.0).sum())
    }
}

impl FromStr for Months {
    type Err = ValueError;
    /// A whole non-negative number, spaces around allowed (`Fields::opt_i64`).
    fn from_str(input: &str) -> Result<Self, ValueError> {
        input
            .trim()
            .parse::<u32>()
            .map(Months)
            .map_err(|_| Self::error(input))
    }
}

/// Serializes a count of months as the number (`36`).
impl Serialize for Months {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_u32(self.0)
    }
}

impl<'de> Deserialize<'de> for Months {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct V;
        impl Visitor<'_> for V {
            type Value = Months;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("ціле невід'ємне число місяців")
            }
            fn visit_i64<E: de::Error>(self, v: i64) -> Result<Months, E> {
                u32::try_from(v)
                    .map(Months)
                    .map_err(|_| E::custom(Months::error(&v.to_string())))
            }
            fn visit_u64<E: de::Error>(self, v: u64) -> Result<Months, E> {
                u32::try_from(v)
                    .map(Months)
                    .map_err(|_| E::custom(Months::error(&v.to_string())))
            }
            fn visit_str<E: de::Error>(self, v: &str) -> Result<Months, E> {
                v.parse().map_err(E::custom)
            }
        }
        deserializer.deserialize_any(V)
    }
}

impl fmt::Display for Months {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl fmt::Debug for Months {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} міс.", self.0)
    }
}

#[cfg(feature = "schema")]
impl schemars::JsonSchema for Months {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "Months".into()
    }
    fn schema_id() -> std::borrow::Cow<'static, str> {
        "kernel::Months".into()
    }
    fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({
            "type": "integer",
            "minimum": 0,
            "title": "Кількість місяців",
            "examples": [36],
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn years_are_twelve_months() {
        assert_eq!(Months::of_years(5), Months::new(60));
        assert_eq!(Months::of_count(-3), Months::ZERO);
        assert_eq!(Months::of_count(36).get(), 36);
        assert!(Months::new(24) < Months::of_years(3));
        assert_eq!(Months::new(48).to_string(), "48");
        assert_eq!(Months::new(30).whole_years(), 2);
        assert_eq!(Months::of_years(7).whole_years(), 7);
        assert_eq!(Months::new(11).whole_years(), 0);
    }

    #[test]
    fn months_add_and_subtract_without_going_negative() {
        assert_eq!(Months::new(10) + Months::new(2), Months::of_years(1));
        assert_eq!(Months::new(5).saturating_sub(Months::new(7)), Months::ZERO);
        assert_eq!(
            Months::new(60).saturating_sub(Months::new(7)),
            Months::new(53)
        );
        assert_eq!(
            [Months::new(1), Months::new(2)].into_iter().sum::<Months>(),
            Months::new(3)
        );
        assert_eq!(Months::new(3).min_of(Months::new(2)), Months::new(2));
        assert_eq!(Months::new(3).max_of(Months::new(2)), Months::new(3));
        assert_eq!(Months::new(36).exact(), Exact::new(36.into()));
        assert_eq!(Months::new(36).format_ua(), "36 міс.");
        assert_eq!(format!("{:?}", Months::new(36)), "36 міс.");
        assert!(Months::ZERO.is_zero());
    }

    #[test]
    fn months_move_a_date_clamping_the_day() {
        let d = |y, m, day| Date::from_ymd_opt(y, m, day).unwrap();
        assert_eq!(Months::new(1).after(d(2026, 1, 31)), Some(d(2026, 2, 28)));
        assert_eq!(
            Months::of_years(1).after(d(2024, 2, 29)),
            Some(d(2025, 2, 28))
        );
        assert_eq!(Months::new(3).before(d(2026, 5, 31)), Some(d(2026, 2, 28)));
        assert_eq!(Months::ZERO.after(d(2026, 5, 31)), Some(d(2026, 5, 31)));
    }

    #[test]
    fn months_read_leniently_and_write_a_number() {
        assert_eq!(serde_json::to_value(Months::new(36)).unwrap(), json!(36));
        assert_eq!(
            serde_json::from_value::<Months>(json!(36)).unwrap(),
            Months::new(36)
        );
        assert_eq!(
            serde_json::from_value::<Months>(json!(" 36 ")).unwrap(),
            Months::new(36)
        );
        assert!(serde_json::from_value::<Months>(json!(-1)).is_err());
        assert!(serde_json::from_value::<Months>(json!(1.5)).is_err());
        assert!(serde_json::from_value::<Months>(json!(true)).is_err());
        assert_eq!(" 12 ".parse::<Months>().unwrap(), Months::new(12));
        let err = "-3".parse::<Months>().unwrap_err();
        assert_eq!(err.kind(), ValueKind::Months);
        assert_eq!(
            err.to_string(),
            "Некоректна кількість місяців «-3»: очікується ціле невід'ємне число"
        );
    }
}
