//! A share of a whole, 0–100 % ([`Share`]): the distribution of costs, the share of a participant
//! or an owner, the share of an advance spread over the lines, the share deducted from wages
//! (ст. 183 СК: 1/4, 1/3, 1/2). Never negative or above the whole, and not a markup or an interest
//! rate (that is [`super::Percent`], which has no range).
//!
//! The share is kept as a fraction (`0.25`), exactly as given. Fields store it in three forms, each
//! read and written in that form:
//! * a fraction, the default `serde` (`"0.25"`, written like a decimal in a field; read from a
//!   string, also with a comma, or a number): `deductionOrder.share`;
//! * a percent, `#[serde(with = "kernel::values::share::percent")]` (`"52.94"`, written normalized,
//!   as the engine writes share percents);
//! * a fraction `a/b` as text, [`Share::parse_ratio`] (`realEstate.share`, «1/2»); the field stays
//!   text (`1/3` has no exact decimal to write back).
//!
//! ```
//! use kernel::{Amount, Rounding, Share};
//! const QUARTER: Share = Share::fraction(25, 2);
//! assert_eq!(Amount::from_int(1000).part(QUARTER, Rounding::Kopeck), Amount::from_int(250));
//! assert_eq!(Share::parse_ratio("1/2").unwrap(), Share::fraction(5, 1));
//! assert!(Share::sum([QUARTER, QUARTER, Share::fraction(6, 1)]).is_err()); // 110 %
//! assert_eq!(QUARTER.complement(), Share::percent(75, 0));
//! ```
//!
//! ```compile_fail,E0080
//! use kernel::Share;
//! const S: Share = Share::percent(120, 0);
//! ```
//!
//! ```compile_fail,E0308
//! use kernel::{Percent, Share};
//! let _: Share = Percent::from_int(20); // a percent without a range is not a share
//! ```

use std::fmt;
use std::ops::Mul;
use std::str::FromStr;

use rust_decimal::Decimal;
use serde::de::{self, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use super::arith::{Exact, Percent, Rounding};
use super::ranged::{const_decimal, pow10};
use super::{ValueError, ValueKind};
use crate::Amount;

fn decimal_of(text: &str) -> Option<Decimal> {
    let normalized = crate::number::normalize_input(text);
    if normalized.is_empty() {
        return None;
    }
    // saturate: a text that is not a number gives `None`, which is the caller's error
    Decimal::from_str_exact(&normalized).ok()
}

#[repr(transparent)]
struct Text(&'static str);

impl Visitor<'_> for Text {
    type Value = String;
    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
    fn visit_str<E: de::Error>(self, v: &str) -> Result<String, E> {
        Ok(v.to_string())
    }
    fn visit_i64<E: de::Error>(self, v: i64) -> Result<String, E> {
        Ok(v.to_string())
    }
    fn visit_u64<E: de::Error>(self, v: u64) -> Result<String, E> {
        Ok(v.to_string())
    }
    fn visit_f64<E: de::Error>(self, v: f64) -> Result<String, E> {
        Ok(v.to_string())
    }
}

pub use share_type::Share;

/// [`Share`] lives in its own module: only its constructors create it, and the rest of the file
/// must use them (the compiler checks this).
mod share_type {
    use super::*;

    /// A share of a whole: a fraction 0–1 (0–100 %).
    #[must_use]
    #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
    #[repr(transparent)]
    pub struct Share(Decimal);

    impl Share {
        pub const ZERO: Share = Share(Decimal::ZERO);
        /// The whole, 100 %.
        pub const WHOLE: Share = Share(Decimal::ONE);

        /// A constant fraction `value × 10^-scale` (`fraction(25, 2)` is 0,25); above 1 it does not
        /// compile in a `const`.
        pub const fn fraction(value: u64, scale: u32) -> Self {
            assert!(value <= pow10(scale), "a share is 0–1");
            Share(const_decimal(value, scale))
        }

        /// A constant of `value × 10^-scale` percent (`percent(75, 0)` is 0,75); above 100 % it
        /// does not compile in a `const`.
        pub const fn percent(value: u64, scale: u32) -> Self {
            assert!(value <= 100 * pow10(scale), "a share is 0–100 %");
            Share(const_decimal(value, scale + 2))
        }

        fn out_of_range(input: &str) -> ValueError {
            ValueError::new(
                ValueKind::Share,
                input,
                format!("Частка «{input}» має бути від 0 до 1 (від 0 до 100 %)"),
            )
        }

        pub(super) fn percent_out_of_range(input: &str) -> ValueError {
            ValueError::new(
                ValueKind::Share,
                input,
                format!("Частка «{input}» має бути від 0 до 100 %"),
            )
        }

        /// A share given as a fraction (`0.25`).
        pub fn new(fraction: Decimal) -> Result<Self, ValueError> {
            if fraction < Decimal::ZERO || fraction > Decimal::ONE {
                Err(Self::out_of_range(&fraction.normalize().to_string()))
            } else {
                Ok(Share(fraction))
            }
        }

        /// A share given in percent (`52.94`).
        pub fn from_percent(percent: Decimal) -> Result<Self, ValueError> {
            if percent < Decimal::ZERO || percent > Decimal::ONE_HUNDRED {
                Err(Self::percent_out_of_range(&percent.normalize().to_string()))
            } else {
                Ok(Share(percent / Decimal::ONE_HUNDRED))
            }
        }

        /// The share of `part` in `whole` (`part / whole`); `None` for a zero whole, an error when
        /// the part is negative or above the whole.
        #[must_use]
        pub fn of(part: Exact, whole: Exact) -> Option<Result<Self, ValueError>> {
            part.checked_div(whole).map(|q| Self::new(q.decimal()))
        }

        /// Parses a fraction `a/b` the way the accountant writes a share of property («1/2»,
        /// «1/3»): both parts positive, `a ≤ b`, the rule of `mod-localtax` `parse_share`.
        pub fn parse_ratio(input: &str) -> Result<Self, ValueError> {
            let err = || {
                ValueError::new(
                    ValueKind::Share,
                    input,
                    format!(
                        "Частку вказують дробом a/b не більше 1/1 (наприклад 1/2), а не «{input}»"
                    ),
                )
            };
            let (a, b) = input.trim().split_once('/').ok_or_else(err)?;
            let a: Decimal = a.trim().parse().map_err(|_| err())?;
            let b: Decimal = b.trim().parse().map_err(|_| err())?;
            if !(a > Decimal::ZERO && b > Decimal::ZERO && a <= b) {
                return Err(err());
            }
            Ok(Share(a / b))
        }

        /// The share as a fraction (`0.25`).
        #[must_use]
        pub fn value(self) -> Decimal {
            self.0
        }

        /// The share in percent (`25`).
        #[must_use]
        pub fn percent_value(self) -> Decimal {
            self.0 * Decimal::ONE_HUNDRED
        }

        /// The share as a plain [`Percent`].
        pub fn as_percent(self) -> Percent {
            Percent::from_fraction(self.0)
        }

        #[must_use]
        pub fn is_zero(self) -> bool {
            self.0.is_zero()
        }

        #[must_use]
        pub fn is_whole(self) -> bool {
            self.0 == Decimal::ONE
        }

        /// The rest of the whole: `1 − self`.
        pub fn complement(self) -> Self {
            Share(Decimal::ONE - self.0)
        }

        /// The sum of shares; above the whole it is an error («Сума часток 110 % перевищує 100 %»).
        pub fn sum(shares: impl IntoIterator<Item = Share>) -> Result<Self, ValueError> {
            let total: Decimal = shares.into_iter().map(|s| s.0).sum();
            if total > Decimal::ONE {
                let shown = crate::format_trimmed_ua(
                    &(total * Decimal::ONE_HUNDRED).normalize().to_string(),
                );
                return Err(ValueError::new(
                    ValueKind::Share,
                    &total.to_string(),
                    format!("Сума часток {shown} % перевищує 100 %"),
                ));
            }
            Ok(Share(total))
        }

        /// The text for the accountant: «25 %», «33,333333 %».
        #[must_use]
        pub fn format_ua(self) -> String {
            format!(
                "{} %",
                crate::format_trimmed_ua(
                    &self
                        .percent_value()
                        .normalize()
                        .round_dp_with_strategy(6, crate::ROUNDING)
                        .to_string()
                )
            )
        }
    }

    impl Mul for Share {
        type Output = Share;
        /// A share of a share (a half of a quarter): never above the whole.
        fn mul(self, rhs: Share) -> Share {
            Share(self.0 * rhs.0)
        }
    }

    impl fmt::Display for Share {
        /// The fraction (`0.25`), as the default JSON writes it.
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            fmt::Display::fmt(&self.0, f)
        }
    }

    impl fmt::Debug for Share {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            write!(f, "Share({})", self.0)
        }
    }

    impl FromStr for Share {
        type Err = ValueError;
        /// A fraction as the accountant types it: `0.25`, `0,25`.
        fn from_str(input: &str) -> Result<Self, ValueError> {
            match decimal_of(input) {
                None => Err(ValueError::new(
                    ValueKind::Share,
                    input,
                    format!("Частка «{input}» має бути числом від 0 до 1 (1/4 — 0,25)"),
                )),
                Some(d) if d < Decimal::ZERO || d > Decimal::ONE => Err(Self::out_of_range(input)),
                Some(d) => Ok(Share(d)),
            }
        }
    }

    impl Serialize for Share {
        /// Serialized as the fraction, written like a decimal in a field (`"0.25"`).
        fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
            Serialize::serialize(&self.0, serializer)
        }
    }

    impl<'de> Deserialize<'de> for Share {
        fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
            let text = deserializer.deserialize_any(Text("частка (рядок або число від 0 до 1)"))?;
            text.parse().map_err(de::Error::custom)
        }
    }
}

impl Amount {
    /// The share's part of the amount, rounded by `rule`.
    pub fn part(self, share: Share, rule: Rounding) -> Amount {
        (Exact::from(self) * share).round(rule)
    }
}

impl Mul<Share> for Exact {
    type Output = Exact;
    fn mul(self, share: Share) -> Exact {
        self * Exact::new(share.value())
    }
}

/// `#[serde(with = "kernel::values::share::percent")]`: a share kept in percent (`"52.94"`).
pub mod percent {
    use super::*;

    pub fn serialize<S: Serializer>(share: &Share, serializer: S) -> Result<S::Ok, S::Error> {
        // Normalized, as the engine writes the percent of a share (`p.normalize()`).
        Serialize::serialize(&share.percent_value().normalize(), serializer)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Share, D::Error> {
        let text = deserializer.deserialize_any(Text("частка у відсотках (рядок або число)"))?;
        let trimmed = text.trim();
        // saturate: no «%» sign: the number as it is
        let trimmed = trimmed.strip_suffix('%').unwrap_or(trimmed);
        match decimal_of(trimmed) {
            None => Err(de::Error::custom(format!(
                "Частка «{text}» має бути числом від 0 до 100"
            ))),
            Some(d) => Share::from_percent(d)
                .map_err(|_| de::Error::custom(Share::percent_out_of_range(&text))),
        }
    }
}

#[cfg(feature = "schema")]
impl schemars::JsonSchema for Share {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "Share".into()
    }

    fn schema_id() -> std::borrow::Cow<'static, str> {
        "kernel::Share".into()
    }

    fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({
            "type": "string",
            "title": "Частка",
            "description": "Частка від 0 до 1 десятковим числом рядком із крапкою (0.25 — чверть); сервер приймає й число та кому",
            "pattern": "^(0(\\.\\d+)?|1(\\.0+)?)$",
            "examples": ["0.25", "0.5"],
        })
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

    #[derive(Debug, PartialEq, serde::Serialize, serde::Deserialize)]
    struct InPercent {
        #[serde(with = "percent")]
        share: Share,
    }

    #[test]
    fn shares() {
        assert_eq!("0,25".parse::<Share>().unwrap(), Share::fraction(25, 2));
        assert_eq!(Share::percent(5294, 2).value(), dec!(0.5294));
        assert_eq!(
            Share::from_percent(dec!(52.94)).unwrap(),
            Share::percent(5294, 2)
        );
        assert_eq!(Share::new(dec!(1)).unwrap(), Share::WHOLE);
        for (bad, text) in [
            ("1.01", "Частка «1.01» має бути від 0 до 1 (від 0 до 100 %)"),
            ("-0.1", "Частка «-0.1» має бути від 0 до 1 (від 0 до 100 %)"),
            ("x", "Частка «x» має бути числом від 0 до 1 (1/4 — 0,25)"),
        ] {
            let err = bad.parse::<Share>().unwrap_err();
            assert_eq!(err.kind(), ValueKind::Share);
            assert_eq!(err.to_string(), text);
        }
        assert_eq!(
            Share::from_percent(dec!(120)).unwrap_err().to_string(),
            "Частка «120» має бути від 0 до 100 %"
        );
        assert_eq!(Share::fraction(25, 2).format_ua(), "25 %");
        assert_eq!(
            Share::parse_ratio("1/3").unwrap().format_ua(),
            "33,333333 %"
        );
        assert_eq!(Share::fraction(25, 2).as_percent(), Percent::from_int(25));
        assert!(Share::ZERO.is_zero() && Share::WHOLE.is_whole());
    }

    #[test]
    fn ratios_of_the_property() {
        // `mod-localtax` `parse_share`
        assert_eq!(
            Share::parse_ratio(" 1 / 2 ").unwrap(),
            Share::fraction(5, 1)
        );
        assert_eq!(Share::parse_ratio("1/1").unwrap(), Share::WHOLE);
        for bad in ["2/1", "0/2", "1/0", "1", "a/b", "-1/2", ""] {
            assert_eq!(
                Share::parse_ratio(bad).unwrap_err().to_string(),
                format!("Частку вказують дробом a/b не більше 1/1 (наприклад 1/2), а не «{bad}»")
            );
        }
    }

    #[test]
    fn operations() {
        let third = Share::parse_ratio("1/3").unwrap();
        assert_eq!(a("100").part(third, Rounding::Kopeck), a("33.33"));
        assert_eq!(
            a("100").part(third.complement(), Rounding::Kopeck),
            a("66.67")
        );
        assert_eq!(
            Share::sum([Share::fraction(25, 2), Share::fraction(5, 1)]).unwrap(),
            Share::fraction(75, 2)
        );
        assert_eq!(
            Share::sum([Share::fraction(6, 1), Share::fraction(5, 1)])
                .unwrap_err()
                .to_string(),
            "Сума часток 110 % перевищує 100 %"
        );
        assert_eq!(Share::sum([]).unwrap(), Share::ZERO);
        assert_eq!(
            Share::fraction(5, 1) * Share::fraction(5, 1),
            Share::fraction(25, 2)
        );
        assert_eq!(
            Share::of(Exact::new(dec!(1)), Exact::new(dec!(4)))
                .unwrap()
                .unwrap(),
            Share::fraction(25, 2)
        );
        assert!(
            Share::of(Exact::new(dec!(5)), Exact::new(dec!(4)))
                .unwrap()
                .is_err()
        );
        assert!(Share::of(Exact::new(dec!(1)), Exact::ZERO).is_none());
        assert_eq!(
            (Exact::new(dec!(80)) * Share::fraction(25, 2)).decimal(),
            dec!(20)
        );
    }

    #[test]
    fn json_forms() {
        // a fraction (deductionOrder.share)
        assert_eq!(
            serde_json::to_value(Share::fraction(25, 2)).unwrap(),
            json!("0.25")
        );
        for v in [json!("0.25"), json!("0,25"), json!(0.25)] {
            assert_eq!(
                serde_json::from_value::<Share>(v).unwrap(),
                Share::fraction(25, 2)
            );
        }
        assert!(serde_json::from_value::<Share>(json!(2)).is_err());
        // A percent (vat shares, written normalized).
        let p = InPercent {
            share: Share::percent(5294, 2),
        };
        assert_eq!(serde_json::to_value(&p).unwrap(), json!({"share": "52.94"}));
        for v in [
            json!("52.94"),
            json!("52,94"),
            json!(52.94),
            json!("52,94 %"),
        ] {
            assert_eq!(
                serde_json::from_value::<InPercent>(json!({"share": v})).unwrap(),
                p
            );
        }
        assert_eq!(
            serde_json::to_value(InPercent {
                share: Share::percent(30, 0)
            })
            .unwrap(),
            json!({"share": "30"})
        );
        let err = serde_json::from_value::<InPercent>(json!({"share": "101"})).unwrap_err();
        assert!(
            err.to_string()
                .contains("Частка «101» має бути від 0 до 100 %"),
            "{err}"
        );
    }

    proptest! {
        #[test]
        fn range_and_round_trip(n in -2_000i64..2_000, scale in 0u32..4) {
            let d = Decimal::new(n, scale);
            let inside = d >= Decimal::ZERO && d <= Decimal::ONE;
            prop_assert_eq!(d.to_string().parse::<Share>().is_ok(), inside);
            if let Ok(s) = Share::new(d) {
                let json = serde_json::to_value(s).unwrap();
                prop_assert_eq!(serde_json::from_value::<Share>(json).unwrap(), s);
                prop_assert!(s.complement() >= Share::ZERO);
                let p = serde_json::to_value(InPercent { share: s }).unwrap();
                prop_assert_eq!(serde_json::from_value::<InPercent>(p).unwrap().share, s);
            }
        }

        /// Parts of an amount by shares that sum to the whole never exceed the amount by more
        /// than the rounding of each part.
        #[test]
        fn parts_of_an_amount(kopecks in 0i64..1_000_000_000, n in 1u64..100) {
            let amount = Amount::from_scaled(kopecks);
            let s = Share::percent(n, 0);
            let parts = amount.part(s, Rounding::Kopeck) + amount.part(s.complement(), Rounding::Kopeck);
            prop_assert!((parts - amount).abs() <= Amount::from_scaled(1));
        }
    }
}
