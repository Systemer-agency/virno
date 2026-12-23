//! A common fraction `num/den`, `0 < num ≤ den` ([`Fraction`]): the share of earnings a court sets
//! for alimony (ст. 183 ч. 1, 2, 5 СК: «однієї чверті», «однієї третини», «половини заробітку»). It
//! is kept exactly because 1/3 has no finite decimal, and a decimal in its place (0,3333) would
//! withhold less every month (6 930,00 × 0,3333 = 2 309,77 instead of 2 310,00).
//!
//! * [`Amount::part_of`]: `round(amount × num / den)`, one rounding and never of the fraction.
//! * Text and JSON: `"1/3"`, reduced. Read from `"1/3"`, `"1 / 3"` and, as the only other input
//!   form, a decimal (`"0.25"`, `"0,25"`, a JSON number), taken exactly as written: `0,25` is 1/4,
//!   `0,3333` is 3333/10000. [`Fraction::approximates`] spots a decimal a few thousandths off a
//!   simple fraction with no finite decimal (1/3, 1/6, 2/3), and the caller warns the accountant
//!   (the deduction document does).
//!
//! ```
//! use kernel::{Amount, Fraction, Rounding};
//! const THIRD: Fraction = Fraction::ratio(1, 3);
//! assert_eq!(Amount::from_int(6930).part_of(THIRD, Rounding::Kopeck), Amount::from_int(2310));
//! assert_eq!("0,25".parse::<Fraction>().unwrap(), Fraction::ratio(1, 4));
//! assert_eq!("0.3333".parse::<Fraction>().unwrap().approximates(), Some(THIRD));
//! assert_eq!(THIRD.to_string(), "1/3");
//! ```
//!
//! ```compile_fail,E0080
//! use kernel::Fraction;
//! const F: Fraction = Fraction::ratio(4, 3); // above the whole
//! ```
//!
//! ```compile_fail,E0451
//! use kernel::Fraction;
//! let _ = Fraction { num: 1, den: 3 }; // only the constructors make one
//! ```

use std::cmp::Ordering;
use std::fmt;
use std::str::FromStr;

use rust_decimal::Decimal;
use serde::de::{self, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use super::arith::{Exact, Rounding};
use super::{Share, ValueError, ValueKind};
use crate::Amount;

pub use fraction_type::Fraction;

/// The most digits after the point a decimal input may have: `10^9` still fits the denominator
/// with room for the products of the comparisons.
const MAX_DECIMALS: u32 = 9;

/// The largest denominator of a «simple» fraction that a decimal input may approximate (1/12 is a
/// month): [`Fraction::approximates`].
const SIMPLE_DEN: u64 = 12;

/// How far a decimal may be from a simple fraction to count as its approximation: half a
/// hundredth (0,33 and 0,17 still are, 0,3 is not).
const NEAR: (u64, u64) = (5, 1000);

const fn gcd(mut a: u64, mut b: u64) -> u64 {
    while b != 0 {
        let t = a % b;
        a = b;
        b = t;
    }
    a
}

/// `den` has no prime factor other than 2 and 5: the fraction has a finite decimal.
const fn finite_decimal(mut den: u64) -> bool {
    if den == 0 {
        return false;
    }
    while den.is_multiple_of(2) {
        den /= 2;
    }
    while den.is_multiple_of(5) {
        den /= 5;
    }
    den == 1
}

/// [`Fraction`] lives in its own module: only its constructors create it, so every value is reduced
/// and satisfies `0 < num ≤ den` (the compiler checks the access).
mod fraction_type {
    use super::*;

    /// A fraction of a whole: `num/den`, reduced, with `0 < num ≤ den`.
    #[must_use]
    #[derive(Clone, Copy, PartialEq, Eq, Hash)]
    pub struct Fraction {
        num: u64,
        den: u64,
    }

    impl Fraction {
        /// The whole, 1/1.
        pub const WHOLE: Fraction = Fraction { num: 1, den: 1 };

        /// A constant `num/den`: zero, a zero denominator or above the whole does not compile in a
        /// `const`. Reduced.
        pub const fn ratio(num: u64, den: u64) -> Self {
            assert!(num > 0 && num <= den, "a fraction is 0 < num ≤ den");
            let g = gcd(num, den);
            Fraction {
                num: num / g,
                den: den / g,
            }
        }

        /// Makes `num/den` from run-time values: reduces it and fails outside `0 < num ≤ den`.
        pub fn new(num: u64, den: u64) -> Result<Self, ValueError> {
            if num == 0 || num > den {
                return Err(Self::not_a_fraction(&format!("{num}/{den}")));
            }
            Ok(Self::ratio(num, den))
        }

        /// Takes a decimal exactly as written (`0.25` is 1/4, `0.3333` is 3333/10000); this is the
        /// only conversion from a decimal. [`Fraction::approximates`] tells whether it stands for a
        /// simple fraction.
        pub fn from_decimal(d: Decimal) -> Result<Self, ValueError> {
            let shown = || d.normalize().to_string();
            if d <= Decimal::ZERO || d > Decimal::ONE {
                return Err(Self::not_a_fraction(&shown()));
            }
            let d = d.normalize();
            if d.scale() > MAX_DECIMALS {
                return Err(ValueError::new(
                    ValueKind::Share,
                    &shown(),
                    format!(
                        "Частка «{}» має забагато знаків після коми: вкажіть її дробом, як у рішенні суду (1/3)",
                        shown()
                    ),
                ));
            }
            let den = 10u64.pow(d.scale());
            let num = u64::try_from(d.mantissa()).map_err(|_| Self::not_a_fraction(&shown()))?;
            Self::new(num, den)
        }

        pub(super) fn not_a_fraction(input: &str) -> ValueError {
            ValueError::new(
                ValueKind::Share,
                input,
                format!(
                    "Частку вказують дробом від 0 до 1, як у рішенні суду (1/4, 1/3, 1/2) або десятковим числом (0,25), а не «{input}»"
                ),
            )
        }

        /// The numerator.
        #[must_use]
        pub const fn num(self) -> u64 {
            self.num
        }

        /// The denominator.
        #[must_use]
        pub const fn den(self) -> u64 {
            self.den
        }
    }
}

impl Fraction {
    /// The fraction as a decimal: exact when the denominator has only the factors 2 and 5,
    /// otherwise to 28 digits. It is for a comparison or a text, never for an amount
    /// ([`Amount::part_of`]).
    #[must_use]
    pub fn value(self) -> Decimal {
        Decimal::from(self.num()) / Decimal::from(self.den())
    }

    /// Whether the fraction has a finite decimal (1/4 is 0,25; 1/3 has none).
    #[must_use]
    pub fn is_finite_decimal(self) -> bool {
        finite_decimal(self.den())
    }

    /// The simple fraction (denominator up to 12, no finite decimal: 1/3, 1/6, 2/3, 1/7…) that this
    /// one is a rounded decimal of, within half a hundredth and not equal to it: `0,3333`, `0,333`,
    /// `0,33` → 1/3; `0,17` → 1/6. `None` for a simple fraction itself and for a decimal that is
    /// not near one (0,25, 0,3, 0,6). The deduction document warns that the court sets a share as a
    /// common fraction (ст. 183 СК) and the rounded decimal withholds less.
    #[must_use]
    pub fn approximates(self) -> Option<Fraction> {
        if self.den() <= SIMPLE_DEN {
            return None;
        }
        let (n, d) = (u128::from(self.num()), u128::from(self.den()));
        (2..=SIMPLE_DEN)
            .filter(|q| !finite_decimal(*q))
            .flat_map(|q| (1..q).map(move |p| (p, q)))
            .filter(|(p, q)| gcd(*p, *q) == 1)
            .find(|(p, q)| {
                // |n/d − p/q| < 5/1000 ⇔ |n·q − p·d| · 1000 < 5 · d · q
                let diff = (n * u128::from(*q)).abs_diff(u128::from(*p) * d);
                diff * u128::from(NEAR.1) < u128::from(NEAR.0) * d * u128::from(*q)
            })
            .map(|(p, q)| Fraction::ratio(p, q))
    }

    /// Compared with a decimal share exactly (`num × 10^scale` against `mantissa × den`).
    #[must_use]
    pub fn cmp_share(self, share: Share) -> Ordering {
        let s = share.value();
        let left = u128::from(self.num()) * 10u128.pow(s.scale());
        // A share is never negative: its mantissa is its magnitude.
        let right = s.mantissa().unsigned_abs() * u128::from(self.den());
        left.cmp(&right)
    }

    /// A decimal share as a fraction (`0,5` is 1/2); `None` for a zero share.
    #[must_use]
    pub fn of_share(share: Share) -> Option<Fraction> {
        if share.is_zero() {
            return None;
        }
        // saturate: a share with more than nine decimals has no fraction to show, so the caller
        // shows the share itself
        Fraction::from_decimal(share.value()).ok()
    }

    /// The text for the accountant: `1/3`.
    #[must_use]
    pub fn format_ua(self) -> String {
        self.to_string()
    }
}

impl PartialOrd for Fraction {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Fraction {
    /// By value: `a/b` against `c/d` as `a·d` against `c·b`.
    fn cmp(&self, other: &Self) -> Ordering {
        (u128::from(self.num()) * u128::from(other.den()))
            .cmp(&(u128::from(other.num()) * u128::from(self.den())))
    }
}

impl Amount {
    /// The part of the amount given by a common fraction: `amount × num / den`, rounded once by
    /// `rule`; the fraction itself is never rounded (ст. 183 СК).
    pub fn part_of(self, f: Fraction, rule: Rounding) -> Amount {
        let times = Exact::from(self) * Exact::new(Decimal::from(f.num()));
        match times.checked_div(Exact::new(Decimal::from(f.den()))) {
            Some(q) => q.round(rule),
            // The denominator is never zero.
            None => Amount::ZERO,
        }
    }
}

impl fmt::Display for Fraction {
    /// `1/3`; the whole is `1/1`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.num(), self.den())
    }
}

impl fmt::Debug for Fraction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Fraction({}/{})", self.num(), self.den())
    }
}

impl FromStr for Fraction {
    type Err = ValueError;
    /// `1/3`, `1 / 3`, or a decimal `0.25`, `0,25`.
    fn from_str(input: &str) -> Result<Self, ValueError> {
        let text = input.trim();
        if let Some((a, b)) = text.split_once('/') {
            // saturate: a part that is not a number falls through to the error for the whole input
            // below
            let part = |s: &str| s.trim().parse::<u64>().ok();
            return match (part(a), part(b)) {
                (Some(a), Some(b)) => {
                    Fraction::new(a, b).map_err(|_| Fraction::not_a_fraction(input))
                }
                _ => Err(Fraction::not_a_fraction(input)),
            };
        }
        let normalized = crate::number::normalize_input(text);
        match Decimal::from_str_exact(&normalized) {
            Ok(d) => Fraction::from_decimal(d).map_err(|e| {
                if d > Decimal::ZERO && d <= Decimal::ONE {
                    e
                } else {
                    Fraction::not_a_fraction(input)
                }
            }),
            Err(_) => Err(Fraction::not_a_fraction(input)),
        }
    }
}

impl Serialize for Fraction {
    /// `"1/3"`.
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

struct Text;

impl Visitor<'_> for Text {
    type Value = String;
    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("частка дробом (рядок «1/3» або число від 0 до 1)")
    }
    fn visit_str<E: de::Error>(self, v: &str) -> Result<String, E> {
        Ok(v.to_string())
    }
    fn visit_u64<E: de::Error>(self, v: u64) -> Result<String, E> {
        Ok(v.to_string())
    }
    fn visit_i64<E: de::Error>(self, v: i64) -> Result<String, E> {
        Ok(v.to_string())
    }
    fn visit_f64<E: de::Error>(self, v: f64) -> Result<String, E> {
        Ok(v.to_string())
    }
}

impl<'de> Deserialize<'de> for Fraction {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = deserializer.deserialize_any(Text)?;
        text.parse().map_err(de::Error::custom)
    }
}

#[cfg(feature = "schema")]
impl schemars::JsonSchema for Fraction {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "Fraction".into()
    }

    fn schema_id() -> std::borrow::Cow<'static, str> {
        "kernel::Fraction".into()
    }

    fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({
            "type": "string",
            "title": "Частка дробом",
            "description": "Звичайний дріб від 0 до 1, як у рішенні суду: «1/3» (чисельник/знаменник). Сервер приймає й десяткове число (0.25, 0,25) — точно як записано; записує нескоротний дріб",
            "pattern": "^\\s*\\d+\\s*/\\s*\\d+\\s*$|^(0([.,]\\d+)?|1([.,]0+)?)$",
            "examples": ["1/3", "1/4", "0.25"],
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

    const THIRD: Fraction = Fraction::ratio(1, 3);

    #[test]
    fn parts_without_rounding_the_fraction() {
        // 6 930,00 / 3 = 2 310,00 (0,3333 gave 2 309,77)
        assert_eq!(a("6930").part_of(THIRD, Rounding::Kopeck), a("2310"));
        assert_eq!(a("15400").part_of(THIRD, Rounding::Kopeck), a("5133.33"));
        assert_eq!(a("10000").part_of(THIRD, Rounding::Kopeck), a("3333.33"));
        assert_eq!(
            a("100").part_of(Fraction::ratio(2, 3), Rounding::Kopeck),
            a("66.67")
        );
        assert_eq!(
            a("0.01").part_of(Fraction::WHOLE, Rounding::Kopeck),
            a("0.01")
        );
    }

    #[test]
    fn text_forms() {
        assert_eq!("1/3".parse::<Fraction>().unwrap(), THIRD);
        assert_eq!(" 2 / 6 ".parse::<Fraction>().unwrap(), THIRD);
        assert_eq!("0,25".parse::<Fraction>().unwrap(), Fraction::ratio(1, 4));
        assert_eq!("0.5".parse::<Fraction>().unwrap(), Fraction::ratio(1, 2));
        assert_eq!("1".parse::<Fraction>().unwrap(), Fraction::WHOLE);
        assert_eq!(
            "0.3333".parse::<Fraction>().unwrap(),
            Fraction::ratio(3333, 10000)
        );
        for bad in [
            "0", "0/3", "4/3", "1/0", "1.5", "-1/3", "a/b", "x", "", "1/3/4",
        ] {
            let err = bad.parse::<Fraction>().unwrap_err();
            assert_eq!(err.kind(), ValueKind::Share, "{bad}");
            assert_eq!(
                err.to_string(),
                format!(
                    "Частку вказують дробом від 0 до 1, як у рішенні суду (1/4, 1/3, 1/2) або десятковим числом (0,25), а не «{bad}»"
                )
            );
        }
        assert_eq!(
            "0.3333333333".parse::<Fraction>().unwrap_err().to_string(),
            "Частка «0.3333333333» має забагато знаків після коми: вкажіть її дробом, як у рішенні суду (1/3)"
        );
        assert_eq!(THIRD.to_string(), "1/3");
        assert_eq!(Fraction::WHOLE.format_ua(), "1/1");
    }

    #[test]
    fn json_forms() {
        assert_eq!(serde_json::to_value(THIRD).unwrap(), json!("1/3"));
        for v in [json!("1/3"), json!("2/6")] {
            assert_eq!(serde_json::from_value::<Fraction>(v).unwrap(), THIRD);
        }
        for v in [json!("0.25"), json!("0,25"), json!(0.25)] {
            assert_eq!(
                serde_json::from_value::<Fraction>(v).unwrap(),
                Fraction::ratio(1, 4)
            );
        }
        assert_eq!(
            serde_json::from_value::<Fraction>(json!(1)).unwrap(),
            Fraction::WHOLE
        );
        assert!(serde_json::from_value::<Fraction>(json!(2)).is_err());
        assert!(serde_json::from_value::<Fraction>(json!("0")).is_err());
    }

    #[test]
    fn approximations() {
        for (decimal, simple) in [
            ("0.3333", THIRD),
            ("0.333", THIRD),
            ("0.33", THIRD),
            ("0.17", Fraction::ratio(1, 6)),
            ("0.1667", Fraction::ratio(1, 6)),
            ("0.67", Fraction::ratio(2, 3)),
            ("0.6667", Fraction::ratio(2, 3)),
        ] {
            assert_eq!(
                decimal.parse::<Fraction>().unwrap().approximates(),
                Some(simple),
                "{decimal}"
            );
        }
        for exact in [
            "1/3", "1/4", "0.25", "0.3", "0.5", "0.6", "0.75", "1", "0.1",
        ] {
            assert_eq!(
                exact.parse::<Fraction>().unwrap().approximates(),
                None,
                "{exact}"
            );
        }
    }

    #[test]
    fn comparisons() {
        assert!(Fraction::ratio(1, 2) > THIRD);
        assert!(Fraction::ratio(3333, 10000) < THIRD);
        assert_eq!(THIRD.cmp_share(Share::fraction(5, 1)), Ordering::Less);
        assert_eq!(
            Fraction::ratio(1, 2).cmp_share(Share::fraction(5, 1)),
            Ordering::Equal
        );
        assert_eq!(
            Fraction::ratio(3, 4).cmp_share(Share::fraction(7, 1)),
            Ordering::Greater
        );
        assert_eq!(
            Fraction::of_share(Share::fraction(5, 1)),
            Some(Fraction::ratio(1, 2))
        );
        assert_eq!(Fraction::of_share(Share::ZERO), None);
        assert!(THIRD.value() > dec!(0.3333333333));
        assert!(Fraction::ratio(1, 4).is_finite_decimal() && !THIRD.is_finite_decimal());
    }

    proptest! {
        /// The invariant: the part by a fraction is `amount × num / den` rounded to the kopeck
        /// once, checked against the rational value computed in whole kopecks.
        #[test]
        fn part_is_rounded_once(kopecks in 0i64..10_000_000_000, num in 1u64..50, extra in 0u64..50) {
            let den = num + extra;
            let f = Fraction::new(num, den).unwrap();
            let amount = Amount::from_scaled(kopecks);
            // Round half away from zero of kopecks × num / den, in integers.
            let p = i128::from(kopecks) * i128::from(f.num());
            let d = i128::from(f.den());
            let expected = (2 * p + d) / (2 * d);
            prop_assert_eq!(
                amount.part_of(f, Rounding::Kopeck),
                Amount::from_scaled(i64::try_from(expected).unwrap())
            );
        }

        #[test]
        fn round_trip(num in 1u64..1000, extra in 0u64..1000) {
            let f = Fraction::new(num, num + extra).unwrap();
            let json = serde_json::to_value(f).unwrap();
            prop_assert_eq!(serde_json::from_value::<Fraction>(json).unwrap(), f);
            prop_assert_eq!(f.to_string().parse::<Fraction>().unwrap(), f);
        }
    }
}
