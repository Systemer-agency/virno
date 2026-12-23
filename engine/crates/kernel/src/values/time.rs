//! Units of working time and days, kept apart: [`Days`] (calendar days), [`WorkingDays`] (working
//! days of the calendar or of a schedule) and [`Hours`]. They do not add up with each other: the
//! daily average of Порядок № 1266 is per calendar day, a monthly salary is per working day of the
//! norm, an hourly rate is per hour of the norm, and each payment multiplies the rate by its own
//! unit.
//!
//! The operations between the types:
//!
//! | Operation | Result | Note |
//! |---|---|---|
//! | `Days ± Days`, `WorkingDays ± WorkingDays`, `Hours ± Hours` | the same type | |
//! | `a.ratio(b)` of one type | `Option<Exact>` | a share: worked days over the norm |
//! | `WorkingDays × Hours` | [`Hours`] | the norm hours: days × hours per day |
//! | `Hours / WorkingDays` | `Option<Hours>` | hours per day: 40 h / 5 days |
//! | `Amount / U`, `Exact / U` (`U` is one of the three) | `Option<Per<U>>` | a rate per day or per hour, unrounded |
//! | `Per<U> × U` | [`Exact`] | the payment before rounding |
//! | [`Exact::share_of`]`(part, whole)` of one unit | `Option<Exact>` | `value × part / whole`, multiplying first, as payroll's `salary × rate × worked / norm` |
//!
//! A rate per unit ([`Per`]) keeps all its digits (the daily average is not rounded before
//! multiplying); [`Per::round`] names the rule for showing the rate itself.
//!
//! In JSON, days are integers (`14`), as `Fields::get_i64` reads them (a number or an integer
//! string); hours are decimals written like a decimal in a field (`"7.5"`), read from a string
//! (also with a comma) or a number.
//!
//! ```
//! use kernel::{Amount, Days, Hours, PerDay, Rounding, WorkingDays};
//! // the daily average 240 000 / 365 days × 14 days of the vacation
//! let daily: PerDay = (Amount::from_int(240_000) / Days::new(365)).unwrap();
//! assert_eq!((daily * Days::new(14)).round(Rounding::Kopeck), Amount::new("9205.48".parse().unwrap()));
//! // the norm hours of a month: 22 working days × 8 hours
//! let norm: Hours = WorkingDays::new(22) * Hours::from_int(8);
//! assert_eq!(norm, Hours::from_int(176));
//! ```
//!
//! What does not compile:
//!
//! ```compile_fail,E0308
//! use kernel::{Days, WorkingDays};
//! let _ = Days::new(1) + WorkingDays::new(1);
//! ```
//!
//! ```compile_fail,E0308
//! use kernel::{Amount, Days, WorkingDays};
//! // a rate per calendar day times working days
//! let daily = (Amount::from_int(1000) / Days::new(30)).unwrap();
//! let _ = daily * WorkingDays::new(5);
//! ```
//!
//! ```compile_fail,E0308
//! use kernel::{Days, Hours};
//! let _ = Hours::from_int(8) + Days::new(1);
//! ```
//!
//! ```compile_fail,E0308
//! use kernel::{Amount, Hours, PerHour};
//! let rate: PerHour = (Amount::from_int(100) / Hours::from_int(8)).unwrap();
//! let _: Amount = rate * Hours::from_int(2); // the payment is rounded by a rule
//! ```

use std::fmt;
use std::iter::Sum;
use std::marker::PhantomData;
use std::ops::{Add, AddAssign, Div, Mul, Neg, Sub, SubAssign};
use std::str::FromStr;

use rust_decimal::Decimal;
use serde::de::{self, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use super::arith::{Exact, Rounding};
use super::{ValueError, ValueKind};
use crate::{Amount, Date};

/// A unit of time a rate is per: [`Days`], [`WorkingDays`] or [`Hours`]. Sealed.
pub trait TimeUnit: Copy + private::Sealed {
    /// The number of units.
    fn decimal(self) -> Decimal;
}

mod private {
    pub trait Sealed {}
}

macro_rules! day_count {
    ($(#[$doc:meta])* $name:ident, $kind:expr, $what:literal) => {
        $(#[$doc])*
        #[must_use]
        #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
        #[repr(transparent)]
        pub struct $name(i64);

        impl $name {
            pub const ZERO: $name = $name(0);

            pub const fn new(days: i64) -> Self {
                $name(days)
            }

            /// The number of days.
            pub fn get(self) -> i64 {
                self.0
            }

            pub fn is_zero(self) -> bool {
                self.0 == 0
            }

            pub fn is_positive(self) -> bool {
                self.0 > 0
            }

            /// `self / whole`, an unrounded share; `None` for a zero `whole`.
            pub fn ratio(self, whole: $name) -> Option<Exact> {
                (whole.0 != 0).then(|| Exact::new(Decimal::from(self.0) / Decimal::from(whole.0)))
            }

            pub fn min_of(self, other: Self) -> Self {
                if other < self { other } else { self }
            }

            pub fn max_of(self, other: Self) -> Self {
                if other > self { other } else { self }
            }

            /// The text for the accountant: «14 дн.».
            pub fn format_ua(self) -> String {
                format!("{} дн.", self.0)
            }

            fn error(input: &str) -> ValueError {
                ValueError::new(
                    $kind,
                    input,
                    format!(concat!("Некоректна кількість ", $what, " «{}»: очікується ціле число"), input),
                )
            }
        }

        impl private::Sealed for $name {}

        impl TimeUnit for $name {
            fn decimal(self) -> Decimal {
                Decimal::from(self.0)
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                fmt::Display::fmt(&self.0, f)
            }
        }

        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, concat!(stringify!($name), "({})"), self.0)
            }
        }

        impl FromStr for $name {
            type Err = ValueError;
            /// An integer, spaces around allowed (`Fields::opt_i64`).
            fn from_str(input: &str) -> Result<Self, ValueError> {
                input.trim().parse::<i64>().map($name).map_err(|_| Self::error(input))
            }
        }

        impl Add for $name {
            type Output = $name;
            fn add(self, rhs: $name) -> $name {
                $name(self.0 + rhs.0)
            }
        }

        impl Sub for $name {
            type Output = $name;
            fn sub(self, rhs: $name) -> $name {
                $name(self.0 - rhs.0)
            }
        }

        impl Neg for $name {
            type Output = $name;
            fn neg(self) -> $name {
                $name(-self.0)
            }
        }

        impl AddAssign for $name {
            fn add_assign(&mut self, rhs: $name) {
                self.0 += rhs.0;
            }
        }

        impl SubAssign for $name {
            fn sub_assign(&mut self, rhs: $name) {
                self.0 -= rhs.0;
            }
        }

        impl Sum for $name {
            fn sum<I: Iterator<Item = $name>>(iter: I) -> $name {
                $name(iter.map(|d| d.0).sum())
            }
        }

        impl<'a> Sum<&'a $name> for $name {
            fn sum<I: Iterator<Item = &'a $name>>(iter: I) -> $name {
                $name(iter.map(|d| d.0).sum())
            }
        }

        impl Serialize for $name {
            fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                serializer.serialize_i64(self.0)
            }
        }

        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                struct V;
                impl Visitor<'_> for V {
                    type Value = $name;
                    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                        f.write_str("ціле число днів")
                    }
                    fn visit_i64<E: de::Error>(self, v: i64) -> Result<$name, E> {
                        Ok($name(v))
                    }
                    fn visit_u64<E: de::Error>(self, v: u64) -> Result<$name, E> {
                        i64::try_from(v).map($name).map_err(|_| E::custom($name::error(&v.to_string())))
                    }
                    fn visit_str<E: de::Error>(self, v: &str) -> Result<$name, E> {
                        v.parse().map_err(E::custom)
                    }
                }
                deserializer.deserialize_any(V)
            }
        }
    };
}

day_count!(
    /// Calendar days (every day of the calendar): the days of a vacation, of a sick leave, of the
    /// base period of Порядок № 1266.
    Days, ValueKind::Days, "календарних днів"
);

day_count!(
    /// Working days of the production calendar or of an employee's schedule: the monthly norm, the
    /// days worked for a salary, the days of Порядок № 100 п. 8 (два місяці).
    WorkingDays, ValueKind::WorkingDays, "робочих днів"
);

impl Days {
    /// The calendar days of `from..=to`; zero when `to` is before `from`.
    pub fn between(from: Date, to: Date) -> Days {
        if to < from {
            Days::ZERO
        } else {
            Days((to - from).num_days() + 1)
        }
    }
}

/// Hours of the timesheet, the monthly norm, overtime or night work. Kept as given (`7.5`, `8`,
/// `176.00`); equality is numeric.
#[must_use]
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
#[repr(transparent)]
pub struct Hours(Decimal);

impl Hours {
    pub const ZERO: Hours = Hours(Decimal::ZERO);

    pub fn new(hours: Decimal) -> Self {
        Hours(hours)
    }

    pub fn from_int(hours: i64) -> Self {
        Hours(Decimal::from(hours))
    }

    /// The number of hours.
    #[must_use]
    pub fn value(self) -> Decimal {
        self.0
    }

    #[must_use]
    pub fn is_zero(self) -> bool {
        self.0.is_zero()
    }

    #[must_use]
    pub fn is_positive(self) -> bool {
        self.0 > Decimal::ZERO
    }

    /// `self / whole`, an unrounded share; `None` for zero `whole`.
    #[must_use]
    pub fn ratio(self, whole: Hours) -> Option<Exact> {
        Exact::new(self.0).checked_div(Exact::new(whole.0))
    }

    pub fn min_of(self, other: Self) -> Self {
        if other < self { other } else { self }
    }

    pub fn max_of(self, other: Self) -> Self {
        if other > self { other } else { self }
    }

    /// The text for the accountant: «7,5 год», «176 год».
    #[must_use]
    pub fn format_ua(self) -> String {
        format!(
            "{} год",
            crate::format_trimmed_ua(&self.0.normalize().to_string())
        )
    }
}

impl private::Sealed for Hours {}

impl TimeUnit for Hours {
    fn decimal(self) -> Decimal {
        self.0
    }
}

impl fmt::Display for Hours {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.0, f)
    }
}

impl fmt::Debug for Hours {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Hours({})", self.0)
    }
}

impl FromStr for Hours {
    type Err = ValueError;
    /// The hours as the accountant types them: `8`, `7,5`, `7.5`.
    fn from_str(input: &str) -> Result<Self, ValueError> {
        let normalized = crate::number::normalize_input(input);
        Decimal::from_str_exact(&normalized)
            .map(Hours)
            .map_err(|_| {
                ValueError::new(
                    ValueKind::Hours,
                    input,
                    format!(
                        "Некоректна кількість годин «{input}»: очікується число, наприклад 7,5"
                    ),
                )
            })
    }
}

impl Add for Hours {
    type Output = Hours;
    fn add(self, rhs: Hours) -> Hours {
        Hours(self.0 + rhs.0)
    }
}

impl Sub for Hours {
    type Output = Hours;
    fn sub(self, rhs: Hours) -> Hours {
        Hours(self.0 - rhs.0)
    }
}

impl Neg for Hours {
    type Output = Hours;
    fn neg(self) -> Hours {
        Hours(-self.0)
    }
}

impl AddAssign for Hours {
    fn add_assign(&mut self, rhs: Hours) {
        self.0 += rhs.0;
    }
}

impl SubAssign for Hours {
    fn sub_assign(&mut self, rhs: Hours) {
        self.0 -= rhs.0;
    }
}

impl Sum for Hours {
    fn sum<I: Iterator<Item = Hours>>(iter: I) -> Hours {
        Hours(iter.map(|h| h.0).sum())
    }
}

impl<'a> Sum<&'a Hours> for Hours {
    fn sum<I: Iterator<Item = &'a Hours>>(iter: I) -> Hours {
        Hours(iter.map(|h| h.0).sum())
    }
}

impl Serialize for Hours {
    /// Serialized like a decimal in a field (`Fields::put`): a string of its digits.
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        Serialize::serialize(&self.0, serializer)
    }
}

impl<'de> Deserialize<'de> for Hours {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct V;
        impl Visitor<'_> for V {
            type Value = Hours;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("кількість годин (рядок або число)")
            }
            fn visit_str<E: de::Error>(self, v: &str) -> Result<Hours, E> {
                v.parse().map_err(E::custom)
            }
            fn visit_i64<E: de::Error>(self, v: i64) -> Result<Hours, E> {
                Ok(Hours::from_int(v))
            }
            fn visit_u64<E: de::Error>(self, v: u64) -> Result<Hours, E> {
                Ok(Hours(Decimal::from(v)))
            }
            fn visit_f64<E: de::Error>(self, v: f64) -> Result<Hours, E> {
                v.to_string().parse().map_err(E::custom)
            }
        }
        deserializer.deserialize_any(V)
    }
}

impl Mul<Hours> for WorkingDays {
    type Output = Hours;
    /// The hours of the days at `per_day` hours a day (the norm hours of a month).
    fn mul(self, per_day: Hours) -> Hours {
        Hours(Decimal::from(self.0) * per_day.0)
    }
}

impl Div<WorkingDays> for Hours {
    type Output = Option<Hours>;
    /// The hours of one working day (`40 h / 5 days = 8 h`); `None` for zero days.
    fn div(self, days: WorkingDays) -> Option<Hours> {
        (days.0 != 0).then(|| Hours(self.0 / Decimal::from(days.0)))
    }
}

/// An unrounded amount per unit of time: per calendar day ([`PerDay`]), per working day
/// ([`PerWorkingDay`]) or per hour ([`PerHour`]). It is multiplied only by units of the same kind.
#[must_use]
#[repr(transparent)]
pub struct Per<U: TimeUnit> {
    value: Exact,
    unit: PhantomData<U>,
}

/// An amount per calendar day: the daily average of Порядок № 1266, of a vacation.
pub type PerDay = Per<Days>;
/// An amount per working day: a salary over the working days of the norm.
pub type PerWorkingDay = Per<WorkingDays>;
/// An amount per hour: the hourly rate.
pub type PerHour = Per<Hours>;

impl<U: TimeUnit> Per<U> {
    /// `value / units`; `None` for zero units.
    pub fn of(value: Exact, units: U) -> Option<Self> {
        value
            .checked_div(Exact::new(units.decimal()))
            .map(|value| Per {
                value,
                unit: PhantomData,
            })
    }

    /// The rate as an exact value.
    pub fn exact(self) -> Exact {
        self.value
    }

    /// The rate rounded by a rule, for display (`657,53` грн на день).
    pub fn round(self, rule: Rounding) -> Amount {
        self.value.round(rule)
    }

    /// The unrounded rate for the accountant ([`Exact::format_ua`]).
    #[must_use]
    pub fn format_ua(self) -> String {
        self.value.format_ua()
    }
}

impl<U: TimeUnit> Clone for Per<U> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<U: TimeUnit> Copy for Per<U> {}

impl<U: TimeUnit> PartialEq for Per<U> {
    fn eq(&self, other: &Self) -> bool {
        self.value == other.value
    }
}

impl<U: TimeUnit> fmt::Debug for Per<U> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Per({})", self.value.decimal())
    }
}

impl<U: TimeUnit> Mul<U> for Per<U> {
    type Output = Exact;
    /// The rate times the units: the payment before rounding.
    fn mul(self, units: U) -> Exact {
        self.value * Exact::new(units.decimal())
    }
}

impl<U: TimeUnit> Div<U> for Amount {
    type Output = Option<Per<U>>;
    /// The amount per one unit: the earnings over the days, the salary over the norm hours.
    fn div(self, units: U) -> Option<Per<U>> {
        Per::of(Exact::from(self), units)
    }
}

impl<U: TimeUnit> Div<U> for Exact {
    type Output = Option<Per<U>>;
    fn div(self, units: U) -> Option<Per<U>> {
        Per::of(self, units)
    }
}

impl Exact {
    /// `self × part / whole`, with `part` and `whole` in one unit. It multiplies before dividing,
    /// as payroll computes a salary for the days worked (`salary × rate × worked / norm`); `None`
    /// for a zero `whole`. A [`Per`] rate divides first (`earnings / days × days of the payment`),
    /// and the two orders may differ in the last of the 28 digits.
    pub fn share_of<U: TimeUnit>(self, part: U, whole: U) -> Option<Exact> {
        (self * Exact::new(part.decimal())).checked_div(Exact::new(whole.decimal()))
    }
}

#[cfg(feature = "schema")]
mod schema {
    use super::*;

    macro_rules! int_schema {
        ($name:ident, $title:literal) => {
            impl schemars::JsonSchema for $name {
                fn schema_name() -> std::borrow::Cow<'static, str> {
                    stringify!($name).into()
                }
                fn schema_id() -> std::borrow::Cow<'static, str> {
                    concat!("kernel::", stringify!($name)).into()
                }
                fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
                    schemars::json_schema!({ "type": "integer", "title": $title, "examples": [14] })
                }
            }
        };
    }

    int_schema!(Days, "Календарні дні");
    int_schema!(WorkingDays, "Робочі дні");

    impl schemars::JsonSchema for Hours {
        fn schema_name() -> std::borrow::Cow<'static, str> {
            "Hours".into()
        }
        fn schema_id() -> std::borrow::Cow<'static, str> {
            "kernel::Hours".into()
        }
        fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
            schemars::json_schema!({
                "type": "string",
                "title": "Години",
                "description": "Кількість годин десятковим числом рядком із крапкою; сервер приймає й число та кому",
                "pattern": "^-?\\d+(\\.\\d+)?$",
                "examples": ["8", "7.5"],
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use rust_decimal_macros::dec;
    use serde_json::json;

    fn a(s: &str) -> Amount {
        s.parse().unwrap()
    }

    #[test]
    fn days_do_not_mix_and_add_up() {
        let d = Days::new(14) + Days::new(3) - Days::new(1);
        assert_eq!(d, Days::new(16));
        assert_eq!(
            [WorkingDays::new(5), WorkingDays::new(4)]
                .iter()
                .sum::<WorkingDays>(),
            WorkingDays::new(9)
        );
        assert_eq!(
            WorkingDays::new(18)
                .ratio(WorkingDays::new(22))
                .unwrap()
                .decimal(),
            dec!(18) / dec!(22)
        );
        assert_eq!(Days::new(1).ratio(Days::ZERO), None);
        assert_eq!(Days::new(14).format_ua(), "14 дн.");
        let from = Date::from_ymd_opt(2026, 2, 1).unwrap();
        let to = Date::from_ymd_opt(2026, 2, 28).unwrap();
        assert_eq!(Days::between(from, to), Days::new(28));
        assert_eq!(Days::between(to, from), Days::ZERO);
        assert_eq!(Days::between(from, from), Days::new(1));
        assert_eq!(Days::new(3).min_of(Days::new(2)), Days::new(2));
    }

    #[test]
    fn days_text_and_json() {
        assert_eq!(" 14 ".parse::<Days>().unwrap(), Days::new(14));
        assert_eq!("-2".parse::<WorkingDays>().unwrap(), WorkingDays::new(-2));
        let err = "1.5".parse::<Days>().unwrap_err();
        assert_eq!(err.kind(), ValueKind::Days);
        assert_eq!(
            err.to_string(),
            "Некоректна кількість календарних днів «1.5»: очікується ціле число"
        );
        assert_eq!(
            "x".parse::<WorkingDays>().unwrap_err().to_string(),
            "Некоректна кількість робочих днів «x»: очікується ціле число"
        );
        assert_eq!(serde_json::to_value(Days::new(14)).unwrap(), json!(14));
        assert_eq!(
            serde_json::from_value::<Days>(json!(14)).unwrap(),
            Days::new(14)
        );
        assert_eq!(
            serde_json::from_value::<Days>(json!("14")).unwrap(),
            Days::new(14)
        );
        // `Fields::opt_i64`: a JSON number that is not an integer is not days
        assert!(serde_json::from_value::<Days>(json!(14.5)).is_err());
        assert!(serde_json::from_value::<Days>(json!(true)).is_err());
    }

    #[test]
    fn hours() {
        let h: Hours = "7,5".parse().unwrap();
        assert_eq!(h, Hours::new(dec!(7.5)));
        assert_eq!(h.format_ua(), "7,5 год");
        assert_eq!(Hours::new(dec!(176.00)).format_ua(), "176 год");
        assert_eq!(Hours::new(dec!(8.00)), Hours::from_int(8));
        assert_eq!(
            "x".parse::<Hours>().unwrap_err().to_string(),
            "Некоректна кількість годин «x»: очікується число, наприклад 7,5"
        );
        assert!("".parse::<Hours>().is_err());
        assert_eq!(
            serde_json::to_value(h).unwrap(),
            serde_json::to_value(dec!(7.5)).unwrap()
        );
        for v in [json!("7.5"), json!("7,5"), json!(7.5)] {
            assert_eq!(serde_json::from_value::<Hours>(v).unwrap(), h);
        }
        assert_eq!(
            serde_json::from_value::<Hours>(json!(8)).unwrap(),
            Hours::from_int(8)
        );
        assert_eq!(
            WorkingDays::new(22) * Hours::from_int(8),
            Hours::from_int(176)
        );
        assert_eq!(
            Hours::from_int(40) / WorkingDays::new(5),
            Some(Hours::from_int(8))
        );
        assert_eq!(Hours::from_int(40) / WorkingDays::ZERO, None);
        assert_eq!(
            Hours::from_int(4)
                .ratio(Hours::from_int(8))
                .unwrap()
                .decimal(),
            dec!(0.5)
        );
        assert_eq!(Hours::from_int(4).ratio(Hours::ZERO), None);
    }

    #[test]
    fn rates_per_unit() {
        // Порядок № 1266: 240 000 / 365 × 14, the average not rounded first
        let daily: PerDay = (a("240000") / Days::new(365)).unwrap();
        assert_eq!(daily.format_ua(), "657,534246…");
        assert_eq!(daily.round(Rounding::Kopeck), a("657.53"));
        assert_eq!(
            (daily * Days::new(14)).round(Rounding::Kopeck),
            a("9205.48")
        );
        // The salary for 18 of 22 working days: 20 000 / 22 × 18 = 16 363,64.
        let per: PerWorkingDay = (a("20000") / WorkingDays::new(22)).unwrap();
        assert_eq!(
            (per * WorkingDays::new(18)).round(Rounding::Kopeck),
            a("16363.64")
        );
        // Here the same calculation multiplies first, as `salary_for_days` does: 12 345,67 × 0,75 ×
        // 7 / 23.
        let base = Exact::from(a("12345.67")) * Exact::new(dec!(0.75));
        let pay = base
            .share_of(WorkingDays::new(7), WorkingDays::new(23))
            .unwrap();
        assert_eq!(pay.round(Rounding::Kopeck), a("2818.03"));
        assert_eq!(base.share_of(Days::new(1), Days::ZERO), None);
        // The hourly rate 20 000 / 176 h, 3 h of overtime at 200 %: 681,82.
        let hourly: PerHour = (a("20000") / Hours::from_int(176)).unwrap();
        let pay = hourly * Hours::from_int(3) * super::super::Percent::from_int(200);
        assert_eq!(pay.round(Rounding::Kopeck), a("681.82"));
        assert_eq!(a("1") / Days::ZERO, None::<PerDay>);
        assert_eq!(
            Exact::from(a("100")) / Hours::from_int(8),
            Per::of(Exact::from(a("100")), Hours::from_int(8))
        );
    }

    proptest! {
        #[test]
        fn days_round_trip(n in -100_000i64..100_000) {
            let d = Days::new(n);
            prop_assert_eq!(d.to_string().parse::<Days>().unwrap(), d);
            let json = serde_json::to_value(d).unwrap();
            prop_assert_eq!(serde_json::from_value::<Days>(json).unwrap(), d);
        }

        #[test]
        fn hours_round_trip(scaled in -10_000_000i64..10_000_000, scale in 0u32..3) {
            let h = Hours::new(Decimal::new(scaled, scale));
            prop_assert_eq!(h.to_string().parse::<Hours>().unwrap(), h);
            let json = serde_json::to_value(h).unwrap();
            prop_assert_eq!(serde_json::from_value::<Hours>(json).unwrap(), h);
            prop_assert_eq!(h.format_ua().trim_end_matches(" год").parse::<Hours>().unwrap(), h);
        }

        /// The rate times its units gives the amount the way payroll multiplies:
        /// `amount × units / whole`, rounded once.
        #[test]
        fn rate_times_units(kopecks in 0i64..10_000_000_000, whole in 1i64..400, part in 0i64..400) {
            let amount = Amount::from_scaled(kopecks);
            let per = (amount / Days::new(whole)).unwrap();
            let now = Amount::new(amount.decimal() * Decimal::from(part) / Decimal::from(whole));
            let typed = (per * Days::new(part)).round(Rounding::Kopeck);
            // The order of the operations may differ by the last digit of 28, never by a kopeck.
            prop_assert!((typed - now).abs() <= Amount::from_scaled(1));
        }
    }
}
