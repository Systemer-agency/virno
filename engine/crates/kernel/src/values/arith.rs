//! Arithmetic of amounts with explicit types and explicit rounding.
//!
//! * [`Percent`]: a rate in percent (20 %, 22 %, 1,5 %), not a [`crate::Rate`] (an exchange rate).
//! * [`Exact`]: an intermediate value of a calculation that keeps all its digits (average daily
//!   earnings, a share before rounding). It becomes an [`Amount`] only through a named rule:
//!   [`Exact::round`] with a [`Rounding`].
//! * [`Rounding`]: the rules for rounding to an amount, each with the norm that sets it.
//! * An amount in a currency ([`super::CurAmount`]) and its rate ([`super::FxRate`]) are in
//!   [`super::money`].
//!
//! The operations between the types:
//!
//! | Operation | Result | Rounding |
//! |---|---|---|
//! | [`Amount::percent`]`(Percent, Rounding)` | [`Amount`] | the named rule |
//! | `Exact × Percent`, `Exact × Exact`, `Exact ± Exact` | [`Exact`] | none |
//! | [`Exact::round`]`(Rounding)` | [`Amount`] | the named rule |
//! | `Qty × Price` (`crate::number`) | [`Amount`] | to the kopeck |
//! | `Amount ÷ Qty` | `Option<Price>` (`None` for a zero quantity) | to 4 decimals of a price |
//! | [`Amount::pro_rata`]`(Exact, Rounding)` | [`Amount`] | the named rule |
//!
//! There is no `Amount × Percent` and no `Amount × Exact`: the result would need a rounding that
//! the code did not name. Code that compiles names the rule:
//!
//! ```
//! use kernel::{Amount, Exact, Percent, Rounding};
//! let base = Amount::from_int(10_000);
//! assert_eq!(base.percent(Percent::from_int(22), Rounding::Kopeck), Amount::from_int(2_200));
//! let a: Amount = Exact::from(Amount::from_int(1)).round(Rounding::Kopeck);
//! assert_eq!(a + Amount::from_int(41), Amount::from_int(42));
//! ```
//!
//! The guarantee is what does not compile (the same lines without the rule):
//!
//! ```compile_fail
//! use kernel::{Amount, Percent};
//! let _ = Amount::from_int(100) * Percent::from_int(20);
//! ```
//!
//! ```compile_fail
//! use kernel::{Amount, Exact};
//! let a: Amount = Exact::from(Amount::from_int(1)); // an exact value is rounded by a rule
//! ```
//!
//! ```compile_fail
//! use kernel::{Amount, Decimal};
//! let _ = Amount::from_int(1) * Decimal::ONE; // no rounding named
//! ```

use std::fmt;
use std::iter::Sum;
use std::ops::{Add, AddAssign, Div, Mul, Neg, Sub, SubAssign};
use std::str::FromStr;

use rust_decimal::{Decimal, RoundingStrategy};
use serde::de::{self, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::{Amount, KernelError, Price, Qty, Rate};

/// A rate in percent: `Percent::from_int(20)` is 20 %, and its [`Percent::fraction`] is `0.2`. The
/// value is kept as given (`22`, `1.5`, `18.00`), so it is written back as read; equality is
/// numeric (`20 == 20.00`).
#[must_use]
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
#[repr(transparent)]
pub struct Percent(Decimal);

impl Percent {
    pub const ZERO: Percent = Percent(Decimal::ZERO);
    /// 100 %.
    pub const HUNDRED: Percent = Percent(Decimal::ONE_HUNDRED);

    /// A rate of `percent` percent (`20` → 20 %).
    pub fn new(percent: Decimal) -> Self {
        Percent(percent)
    }

    /// A whole number of percent.
    pub fn from_int(percent: i64) -> Self {
        Percent(Decimal::from(percent))
    }

    /// A rate from a fraction (`0.22` → 22 %), the way legal parameters store most rates
    /// (`esv_rate` = `0.22`). The value is normalized (`22`, not `22.00`).
    pub fn from_fraction(fraction: Decimal) -> Self {
        Percent((fraction * Decimal::ONE_HUNDRED).normalize())
    }

    /// The number of percent (`20` for 20 %).
    #[must_use]
    pub fn value(self) -> Decimal {
        self.0
    }

    /// The rate as a fraction (`0.2` for 20 %).
    #[must_use]
    pub fn fraction(self) -> Decimal {
        self.0 / Decimal::ONE_HUNDRED
    }

    #[must_use]
    pub fn is_zero(self) -> bool {
        self.0.is_zero()
    }

    #[must_use]
    pub fn is_negative(self) -> bool {
        self.0.is_sign_negative() && !self.0.is_zero()
    }

    /// The Ukrainian format for messages and print (`20 %`, `1,5 %`): significant digits, a decimal
    /// comma and a plain space before the sign, matching «20 %» in the engine's texts.
    #[must_use]
    pub fn format_ua(self) -> String {
        format!(
            "{} %",
            crate::format_trimmed_ua(&self.0.normalize().to_string())
        )
    }
}

impl fmt::Display for Percent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.0, f)
    }
}

impl fmt::Debug for Percent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Percent({} %)", self.0)
    }
}

impl FromStr for Percent {
    type Err = KernelError;

    /// The number of percent as the accountant types it: `20`, `1,5`, `20 %`, `20%`.
    fn from_str(input: &str) -> Result<Self, KernelError> {
        let invalid = || KernelError::InvalidNumber {
            kind: "Відсоток",
            input: input.to_string(),
        };
        let text = input.trim();
        // saturate: no «%» sign: the number as it is
        let text = text.strip_suffix('%').unwrap_or(text);
        let normalized = crate::number::normalize_input(text);
        if normalized.is_empty() {
            return Err(invalid());
        }
        Decimal::from_str_exact(&normalized)
            .map(Percent)
            .map_err(|_| invalid())
    }
}

impl Serialize for Percent {
    /// Serialized the way a decimal is written into a field: a string of its digits (`"22"`,
    /// `"1.5"`).
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        Serialize::serialize(&self.0, serializer)
    }
}

impl<'de> Deserialize<'de> for Percent {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct V;
        impl Visitor<'_> for V {
            type Value = Percent;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("кількість відсотків (рядок або число)")
            }
            fn visit_str<E: de::Error>(self, v: &str) -> Result<Percent, E> {
                v.parse().map_err(E::custom)
            }
            fn visit_i64<E: de::Error>(self, v: i64) -> Result<Percent, E> {
                Ok(Percent(Decimal::from(v)))
            }
            fn visit_u64<E: de::Error>(self, v: u64) -> Result<Percent, E> {
                Ok(Percent(Decimal::from(v)))
            }
            fn visit_f64<E: de::Error>(self, v: f64) -> Result<Percent, E> {
                v.to_string().parse().map_err(E::custom)
            }
        }
        deserializer.deserialize_any(V)
    }
}

/// A rule for rounding to an [`Amount`]. All rules round half away from zero (`0,5` → `1`, `−0,5` →
/// `−1`), like the whole engine ([`crate::ROUNDING`]); they differ in the unit they round to. A
/// norm that sets a different rule gets its own variant here, with the norm in its comment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Rounding {
    /// To the kopeck, the rule for every amount in the engine (`Amount::new`): accounting documents
    /// and registers keep hryvnias with kopecks. It is chekchek's general rule («за загальними
    /// правилами округлення»), not one set by a single norm.
    Kopeck,
    /// To whole hryvnias, for the VAT return («Показники декларації … зазначаються в гривнях без
    /// копійок … за загальними правилами округлення», п. 4 розд. III Порядку заповнення і подання
    /// податкової звітності з ПДВ, наказ Мінфіну від 28.01.2016 № 21 **(unverified)** пункт і
    /// цитату; `regforms::rounding::round_uah`).
    Hryvnia,
    /// To tens of hryvnias: the income limit for the tax social benefit, which is the subsistence
    /// minimum × 1,4 «округлений до найближчих 10 гривень» (пп. 169.4.1 ПКУ **(unverified)** цитату
    /// й правило половини).
    TenHryvnias,
}

impl Rounding {
    /// Every rule.
    pub const ALL: [Rounding; 3] = [Rounding::Kopeck, Rounding::Hryvnia, Rounding::TenHryvnias];

    /// The mode of a `ROUND` node of a trace ([`crate::trace::Rounding`]) for this rule.
    #[must_use]
    pub fn mode(self) -> crate::trace::Rounding {
        match self {
            Rounding::Kopeck | Rounding::Hryvnia | Rounding::TenHryvnias => {
                crate::trace::Rounding::HalfUp
            }
        }
    }

    /// Rounds a decimal by the rule; the result has the scale of an amount.
    #[must_use]
    pub fn apply(self, value: Decimal) -> Decimal {
        let half_up = RoundingStrategy::MidpointAwayFromZero;
        match self {
            Rounding::Kopeck => value.round_dp_with_strategy(2, half_up),
            Rounding::Hryvnia => value.round_dp_with_strategy(0, half_up),
            Rounding::TenHryvnias => {
                let ten = Decimal::TEN;
                (value / ten).round_dp_with_strategy(0, half_up) * ten
            }
        }
    }

    /// An exact value rounded to an amount by the rule.
    pub fn round(self, value: Exact) -> Amount {
        Amount::new(self.apply(value.0))
    }

    /// The even-digit rounding of labour statistics, to `dp` decimals: «Якщо остання значуща цифра
    /// "5", то … збільшується на одиницю, якщо вона непарна, а парна залишається без змін»
    /// (Інструкція зі статистики кількості працівників № 286, додаток, п. 3; 2,5 → 2, 3,5 → 4). It
    /// applies to headcount averages and figures of the labour forms, not to book amounts (those
    /// round half away from zero, see the variants of [`Rounding`]). This is the only place that
    /// implements the rule. **(unverified)**: чи правило п. 3 Інструкції № 286 стосується й сум у
    /// тисячах гривень форм (1-ПВ, `mod-payroll` `stat::thousands`), а не лише чисельності.
    #[must_use]
    pub fn even_digit(value: Decimal, dp: u32) -> Decimal {
        value.round_dp_with_strategy(dp, RoundingStrategy::MidpointNearestEven)
    }
}

/// An intermediate value of a calculation that keeps all its digits: the average daily earnings a
/// payment is multiplied from, a share before rounding, an amount times a percent. It is not an
/// amount and becomes one only by a named rule ([`Exact::round`]).
#[must_use]
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
#[repr(transparent)]
pub struct Exact(Decimal);

impl Exact {
    pub const ZERO: Exact = Exact(Decimal::ZERO);

    pub fn new(value: Decimal) -> Self {
        Exact(value)
    }

    /// The underlying decimal.
    #[must_use]
    pub fn decimal(self) -> Decimal {
        self.0
    }

    #[must_use]
    pub fn is_zero(self) -> bool {
        self.0.is_zero()
    }

    pub fn abs(self) -> Self {
        Exact(self.0.abs())
    }

    /// `self / divisor`; `None` for a zero divisor or an overflow.
    pub fn checked_div(self, divisor: Exact) -> Option<Exact> {
        if divisor.0.is_zero() {
            None
        } else {
            self.0.checked_div(divisor.0).map(Exact)
        }
    }

    /// `self × factor`; `None` for an overflow.
    pub fn checked_mul(self, factor: Exact) -> Option<Exact> {
        self.0.checked_mul(factor.0).map(Exact)
    }

    /// Rounded to an amount by `rule`.
    pub fn round(self, rule: Rounding) -> Amount {
        rule.round(self)
    }

    /// Rounds to a price: the 4 decimals of [`Price`], half away from zero.
    pub fn to_price(self) -> Price {
        Price::new(self.0)
    }

    /// Rounds to a quantity: the 3 decimals of [`Qty`], half away from zero.
    pub fn to_qty(self) -> Qty {
        Qty::new(self.0)
    }

    /// The Ukrainian form of an unrounded amount ([`crate::format_amount_exact_ua`]): six
    /// decimals cut and «…» when it has more (`657,534246…`).
    #[must_use]
    pub fn format_ua(self) -> String {
        crate::format_amount_exact_ua(self.0)
    }

    pub fn min_of(self, other: Self) -> Self {
        if other < self { other } else { self }
    }

    pub fn max_of(self, other: Self) -> Self {
        if other > self { other } else { self }
    }
}

impl fmt::Display for Exact {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.0, f)
    }
}

impl fmt::Debug for Exact {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Exact({})", self.0)
    }
}

impl Serialize for Exact {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        Serialize::serialize(&self.0, serializer)
    }
}

impl<'de> Deserialize<'de> for Exact {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        <Decimal as Deserialize>::deserialize(deserializer).map(Exact)
    }
}

macro_rules! exact_from {
    ($($t:ty),*) => {$(
        impl From<$t> for Exact {
            fn from(value: $t) -> Exact {
                Exact(value.decimal())
            }
        }
    )*};
}

exact_from!(Amount, Qty, Price, Rate);

impl From<Percent> for Exact {
    /// The fraction of the rate (`20 %` → `0.2`).
    fn from(p: Percent) -> Exact {
        Exact(p.fraction())
    }
}

impl Add for Exact {
    type Output = Exact;
    fn add(self, rhs: Exact) -> Exact {
        Exact(self.0 + rhs.0)
    }
}

impl Sub for Exact {
    type Output = Exact;
    fn sub(self, rhs: Exact) -> Exact {
        Exact(self.0 - rhs.0)
    }
}

impl Mul for Exact {
    type Output = Exact;
    fn mul(self, rhs: Exact) -> Exact {
        Exact(self.0 * rhs.0)
    }
}

impl Mul<Percent> for Exact {
    type Output = Exact;
    /// `self × rate / 100`, unrounded.
    fn mul(self, rhs: Percent) -> Exact {
        Exact(self.0 * rhs.0 / Decimal::ONE_HUNDRED)
    }
}

impl Neg for Exact {
    type Output = Exact;
    fn neg(self) -> Exact {
        Exact(-self.0)
    }
}

impl AddAssign for Exact {
    fn add_assign(&mut self, rhs: Exact) {
        self.0 += rhs.0;
    }
}

impl SubAssign for Exact {
    fn sub_assign(&mut self, rhs: Exact) {
        self.0 -= rhs.0;
    }
}

impl Sum for Exact {
    fn sum<I: Iterator<Item = Exact>>(iter: I) -> Exact {
        iter.fold(Exact::ZERO, |acc, v| acc + v)
    }
}

impl<'a> Sum<&'a Exact> for Exact {
    fn sum<I: Iterator<Item = &'a Exact>>(iter: I) -> Exact {
        iter.fold(Exact::ZERO, |acc, v| acc + *v)
    }
}

impl Amount {
    /// `self × rate`, rounded by `rule`: the tax on a base at a rate
    /// (`base.percent(ЄСВ, Rounding::Kopeck)`).
    pub fn percent(self, rate: Percent, rule: Rounding) -> Amount {
        (Exact::from(self) * rate).round(rule)
    }

    /// The amount as an exact value, to compute with before a rounding.
    pub fn exact(self) -> Exact {
        Exact::from(self)
    }

    /// `self × share`, rounded by `rule`: the part of an amount by a share
    /// ([`super::CurAmount::ratio`], [`super::Days::ratio`]).
    pub fn pro_rata(self, share: Exact, rule: Rounding) -> Amount {
        (Exact::from(self) * share).round(rule)
    }
}

impl Div<Qty> for Amount {
    type Output = Option<Price>;
    /// The unit price `self / qty` ([`Amount::unit_price`]): 4 decimals, half away from zero;
    /// `None` for a zero quantity.
    fn div(self, qty: Qty) -> Option<Price> {
        self.unit_price(qty)
    }
}

#[cfg(feature = "schema")]
impl schemars::JsonSchema for Percent {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "Percent".into()
    }

    fn schema_id() -> std::borrow::Cow<'static, str> {
        "kernel::Percent".into()
    }

    fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({
            "type": "string",
            "title": "Відсоток",
            "description": "Кількість відсотків десятковим числом рядком із крапкою (20 — це 20 %); сервер приймає й число та кому",
            "pattern": "^-?\\d+(\\.\\d+)?$",
            "examples": ["20", "1.5"],
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use rust_decimal_macros::dec;

    fn a(s: &str) -> Amount {
        s.parse().unwrap()
    }

    #[test]
    fn percent_of_an_amount() {
        // ЄСВ 22 % of 10 000,00 = 2 200,00; ПДФО 18 % of 333,33 = 59,9994 → 60,00
        assert_eq!(
            a("10000").percent(Percent::from_int(22), Rounding::Kopeck),
            a("2200")
        );
        assert_eq!(
            a("333.33").percent(Percent::from_int(18), Rounding::Kopeck),
            a("60.00")
        );
        // військовий збір 1,5 % of 1 234,57 = 18,51855 → 18,52
        assert_eq!(
            a("1234.57").percent(Percent::new(dec!(1.5)), Rounding::Kopeck),
            a("18.52")
        );
        // Half away from zero, also for negative values (storno).
        assert_eq!(
            a("0.25").percent(Percent::from_int(10), Rounding::Kopeck),
            a("0.03")
        );
        assert_eq!(
            a("-0.25").percent(Percent::from_int(10), Rounding::Kopeck),
            a("-0.03")
        );
        // Gives the same digits as `vat_on_net` and as the fraction form of the parameters.
        assert_eq!(
            a("33.33").percent(Percent::from_fraction(dec!(0.20)), Rounding::Kopeck),
            crate::vat_on_net(a("33.33"), dec!(0.20))
        );
    }

    #[test]
    fn rounding_rules() {
        let e = |d: Decimal| Exact::new(d);
        assert_eq!(e(dec!(100123.45)).round(Rounding::Hryvnia), a("100123"));
        assert_eq!(e(dec!(20024.50)).round(Rounding::Hryvnia), a("20025"));
        assert_eq!(e(dec!(-0.50)).round(Rounding::Hryvnia), a("-1"));
        // The subsistence minimum × 1,4: 3 028 → 4 239,2 → 4 240; 3 328 → 4 659,2 → 4 660; 3 693 →
        // 5 170,2 → 5 170 (the payroll.psp_income_limit parameter for 2024–2027).
        for (pm, limit) in [(3028, "4240"), (3328, "4660"), (3693, "5170")] {
            let v = Exact::from(Amount::from_int(pm)) * Exact::new(dec!(1.4));
            assert_eq!(v.round(Rounding::TenHryvnias), a(limit), "{pm}");
        }
        assert_eq!(e(dec!(4235)).round(Rounding::TenHryvnias), a("4240"));
        assert_eq!(e(dec!(4234.99)).round(Rounding::TenHryvnias), a("4230"));
        assert_eq!(e(dec!(2.675)).round(Rounding::Kopeck), a("2.68"));
        assert_eq!(e(dec!(-1.005)).round(Rounding::Kopeck), a("-1.01"));
        assert!(
            Rounding::ALL
                .iter()
                .all(|r| r.mode() == crate::trace::Rounding::HalfUp)
        );
    }

    #[test]
    fn exact_keeps_the_digits_until_rounded() {
        // The daily average 240 000 / 365 × 14 days: 9 205,48 from the exact value, 9 205,42 from
        // the average rounded first.
        let daily = Exact::from(a("240000"))
            .checked_div(Exact::new(dec!(365)))
            .unwrap();
        assert_eq!(daily.format_ua(), "657,534246…");
        assert_eq!(
            (daily * Exact::new(dec!(14))).round(Rounding::Kopeck),
            a("9205.48")
        );
        assert_eq!(daily.round(Rounding::Kopeck), a("657.53"));
        assert_eq!(Exact::ZERO.checked_div(Exact::ZERO), None);
        let parts = [Exact::new(dec!(0.005)), Exact::new(dec!(0.005))];
        assert_eq!(
            parts.iter().sum::<Exact>().round(Rounding::Kopeck),
            a("0.01")
        );
        assert_eq!(
            Exact::new(dec!(1.23456)).to_price(),
            Price::new(dec!(1.2346))
        );
        assert_eq!(Exact::new(dec!(1.2345)).to_qty(), Qty::new(dec!(1.235)));
        assert_eq!(
            Exact::from(Percent::from_int(20)) * Exact::from(a("100")),
            Exact::new(dec!(20))
        );
    }

    #[test]
    fn unit_price_and_shares() {
        assert_eq!(a("100") / Qty::from_int(3), Some(Price::new(dec!(33.3333))));
        assert_eq!(a("100") / Qty::ZERO, None);
        // A third of 100,00 = 33,33; two thirds of 0,05 = 0,0333… → 0,03.
        let third = Exact::new(dec!(1))
            .checked_div(Exact::new(dec!(3)))
            .unwrap();
        assert_eq!(a("100").pro_rata(third, Rounding::Kopeck), a("33.33"));
        assert_eq!(a("-100").pro_rata(third, Rounding::Kopeck), a("-33.33"));
        assert_eq!(
            a("0.05").pro_rata(third * Exact::new(dec!(2)), Rounding::Kopeck),
            a("0.03")
        );
    }

    #[test]
    fn percent_text_and_json() {
        let p: Percent = "20 %".parse().unwrap();
        assert_eq!(p, Percent::from_int(20));
        assert_eq!("1,5".parse::<Percent>().unwrap().value(), dec!(1.5));
        assert_eq!("18%".parse::<Percent>().unwrap(), Percent::from_int(18));
        assert_eq!(
            "x".parse::<Percent>().unwrap_err().to_string(),
            "Некоректне число «x» для типу Відсоток"
        );
        assert!("".parse::<Percent>().is_err());
        assert_eq!(Percent::new(dec!(1.5)).format_ua(), "1,5 %");
        assert_eq!(Percent::new(dec!(22.00)).format_ua(), "22 %");
        assert_eq!(Percent::from_fraction(dec!(0.22)).to_string(), "22");
        assert_eq!(Percent::from_int(20).fraction(), dec!(0.2));
        // Written the same way a decimal is written into a field (`Fields::put`).
        assert_eq!(
            serde_json::to_value(Percent::from_fraction(dec!(0.22))).unwrap(),
            serde_json::to_value(dec!(22)).unwrap()
        );
        assert_eq!(
            serde_json::to_value(Percent::new(dec!(18.00))).unwrap(),
            serde_json::json!("18.00")
        );
        for json in [
            serde_json::json!("1.5"),
            serde_json::json!("1,5"),
            serde_json::json!(1.5),
        ] {
            assert_eq!(
                serde_json::from_value::<Percent>(json).unwrap(),
                Percent::new(dec!(1.5))
            );
        }
        assert_eq!(
            serde_json::from_value::<Percent>(serde_json::json!(20)).unwrap(),
            Percent::from_int(20)
        );
        assert!(Percent::new(dec!(-1)).is_negative() && !Percent::ZERO.is_negative());
    }

    proptest! {
        /// Rounding to the kopeck is the rounding of `Amount::new`, and a percent of an amount
        /// is the amount times the fraction rounded once.
        #[test]
        fn kopeck_is_the_amount_rounding(
            kopecks in -1_000_000_000_000i64..1_000_000_000_000,
            rate in 0i64..10_000,
        ) {
            let amount = Amount::from_scaled(kopecks);
            let p = Percent::new(Decimal::new(rate, 2));
            let expected = Amount::new(amount.decimal() * p.value() / Decimal::ONE_HUNDRED);
            prop_assert_eq!(amount.percent(p, Rounding::Kopeck), expected);
            let x = Exact::new(Decimal::new(kopecks, 5));
            prop_assert_eq!(x.round(Rounding::Kopeck), Amount::new(x.decimal()));
        }

        /// Every rule gives a whole number of its units, at most half a unit from the input.
        #[test]
        fn rules_round_to_their_unit(scaled in -1_000_000_000_000i64..1_000_000_000_000) {
            let x = Exact::new(Decimal::new(scaled, 4));
            for (rule, unit) in [
                (Rounding::Kopeck, dec!(0.01)),
                (Rounding::Hryvnia, Decimal::ONE),
                (Rounding::TenHryvnias, Decimal::TEN),
            ] {
                let r = x.round(rule).decimal();
                prop_assert!((r % unit).is_zero(), "{rule:?} {x} → {r}");
                prop_assert!((r - x.decimal()).abs() <= unit / Decimal::TWO, "{rule:?} {x} → {r}");
            }
        }

        #[test]
        fn percent_round_trip(scaled in -10_000_000i64..10_000_000, scale in 0u32..4) {
            let p = Percent::new(Decimal::new(scaled, scale));
            let back: Percent = p.to_string().parse().unwrap();
            prop_assert_eq!(back, p);
            prop_assert_eq!(back.to_string(), p.to_string());
            let json = serde_json::to_value(p).unwrap();
            prop_assert_eq!(serde_json::from_value::<Percent>(json).unwrap(), p);
            let ua: Percent = p.format_ua().parse().unwrap();
            prop_assert_eq!(ua, p);
        }
    }
}
