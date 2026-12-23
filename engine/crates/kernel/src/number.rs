//! Fixed-scale decimal newtypes.

use std::fmt;
use std::iter::Sum;
use std::ops::{Add, AddAssign, Mul, Neg, Sub, SubAssign};
use std::str::FromStr;

use rust_decimal::Decimal;
use rust_decimal::prelude::ToPrimitive;
use serde::de::{self, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::{KernelError, ROUNDING};

/// Normalizes user input: trims, removes thousand separators (spaces, NBSP, apostrophes) and
/// accepts a comma as the decimal separator.
pub(crate) fn normalize_input(input: &str) -> String {
    input
        .trim()
        .chars()
        .filter(|c| !matches!(c, ' ' | '\u{a0}' | '\u{202f}' | '\'' | '_'))
        .map(|c| if c == ',' { '.' } else { c })
        .collect()
}

fn round_to(value: Decimal, scale: u32) -> Decimal {
    let mut d = value.round_dp_with_strategy(scale, ROUNDING);
    if d.is_zero() {
        d = Decimal::ZERO;
    }
    d.rescale(scale);
    d
}

/// Whole number with spaces between thousands: `10000000000000` → `10 000 000 000 000`.
fn group_thousands(value: i64) -> String {
    let digits = value.unsigned_abs().to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(' ');
        }
        out.push(c);
    }
    if value < 0 {
        out.insert(0, '-');
    }
    out
}

/// A fixed-scale decimal in its own private module (`$module`): it can be created only through its
/// constructors, which round to the scale, and the compiler enforces this for the rest of the file.
macro_rules! fixed_decimal {
    (
        $(#[$doc:meta])* $name:ident in $module:ident, $scale:expr, $min_shown:expr, $label:expr,
        $max_units:expr
    ) => {
        pub use $module::$name;

        mod $module {
            use super::*;

            $(#[$doc])*
            #[must_use]
            #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
            #[repr(transparent)]
            pub struct $name(Decimal);

            impl $name {
                /// Number of digits after the decimal point.
                pub const SCALE: u32 = $scale;
                /// Number of decimals always shown; zeros beyond it are dropped from the text form.
                pub const MIN_SHOWN: u32 = $min_shown;
                /// Zero value.
                pub const ZERO: $name = $name(Decimal::ZERO);
                /// Largest absolute value (in whole units) accepted from users and storable in the
                /// database. Parsing and deserialization reject values outside `±MAX_UNITS`, so
                /// arithmetic on accepted values cannot overflow and register sums stay well within
                /// the `i64` range of SQLite.
                pub const MAX_UNITS: i64 = $max_units;

                /// The largest accepted value (`MAX_UNITS`).
                pub fn max_value() -> Self {
                    Self::from_int(Self::MAX_UNITS)
                }

                /// Whether the value is within `±MAX_UNITS`.
                pub fn in_range(self) -> bool {
                    self.0.abs() <= Decimal::from(Self::MAX_UNITS)
                }

                /// Creates a value like [`Self::new`], failing with [`KernelError::OutOfRange`]
                /// outside `±MAX_UNITS`.
                pub fn checked(value: Decimal) -> Result<Self, KernelError> {
                    let v = Self::new(value);
                    if v.in_range() {
                        Ok(v)
                    } else {
                        Err(Self::out_of_range(&value.to_string()))
                    }
                }

                /// The error for a value outside `±MAX_UNITS` (`input` as the user wrote it).
                pub fn out_of_range(input: &str) -> KernelError {
                    KernelError::OutOfRange {
                        kind: $label,
                        input: input.to_string(),
                        limit: group_thousands(Self::MAX_UNITS),
                    }
                }

                /// Creates a value, rounding `value` to the type scale (`MidpointAwayFromZero`).
                pub fn new(value: Decimal) -> Self {
                    $name(round_to(value, Self::SCALE))
                }

                /// Creates a value from an integer number of whole units.
                pub fn from_int(units: i64) -> Self {
                    Self::new(Decimal::from(units))
                }

                /// Creates a value from its scaled integer representation (kopecks for `Amount`,
                /// thousandths for `Qty`).
                pub fn from_scaled(scaled: i64) -> Self {
                    $name(Decimal::new(scaled, Self::SCALE))
                }

                /// Scaled integer representation used for storage.
                pub fn try_to_scaled(self) -> Result<i64, KernelError> {
                    let mut d = self.0;
                    d.rescale(Self::SCALE);
                    i64::try_from(d.mantissa()).map_err(|_| KernelError::Overflow { kind: $label })
                }

                /// Scaled integer representation; saturates at the `i64` range (unreachable for
                /// realistic accounting values).
                pub fn to_scaled(self) -> i64 {
                    // saturate: a value within `±MAX_UNITS` (all the parsing accepts) fits `i64`
                    self.try_to_scaled().unwrap_or(if self.0.is_sign_negative() {
                        i64::MIN
                    } else {
                        i64::MAX
                    })
                }

                /// The underlying decimal value (always with exactly `SCALE` digits).
                pub fn decimal(self) -> Decimal {
                    self.0
                }

                pub fn is_zero(self) -> bool {
                    self.0.is_zero()
                }

                pub fn is_positive(self) -> bool {
                    self.0 > Decimal::ZERO
                }

                pub fn is_negative(self) -> bool {
                    self.0 < Decimal::ZERO
                }

                pub fn abs(self) -> Self {
                    $name(self.0.abs())
                }

                /// Multiplies by an arbitrary decimal and rounds to the type scale.
                pub fn mul_dec(self, factor: Decimal) -> Self {
                    Self::new(self.0 * factor)
                }

                /// Divides by an arbitrary decimal and rounds; `None` for a zero divisor.
                pub fn div_dec(self, divisor: Decimal) -> Option<Self> {
                    if divisor.is_zero() {
                        None
                    } else {
                        self.0.checked_div(divisor).map(Self::new)
                    }
                }

                /// Returns the smaller of two values.
                pub fn min_of(self, other: Self) -> Self {
                    if other < self { other } else { self }
                }

                /// Returns the larger of two values.
                pub fn max_of(self, other: Self) -> Self {
                    if other > self { other } else { self }
                }

                /// Distributes `total` proportionally to `weights` by the largest remainder method
                /// (`trace::arith::allocate`, the same algorithm that explanations use). Every
                /// share is its exact value cut to the type scale; the leftover units go to the
                /// largest cut-off remainders (the first of equal ones). The shares add up to
                /// `total` exactly, each differs from its exact value by less than one unit, and
                /// none is negative when `total` and the weights are not. Fails with
                /// [`KernelError::ZeroWeights`] when the weights sum up to zero (an empty slice is
                /// allowed only for a zero total).
                pub fn allocate(total: Self, weights: &[Decimal]) -> Result<Vec<Self>, KernelError> {
                    use crate::trace::arith::{allocate, ArithError};
                    allocate(total.0, weights, Self::SCALE)
                        .map(|shares| shares.into_iter().map(Self::new).collect())
                        .map_err(|e| match e {
                            ArithError::ZeroWeights => KernelError::ZeroWeights,
                            ArithError::DivisionByZero | ArithError::Overflow | ArithError::Arity => {
                                KernelError::Overflow { kind: $label }
                            }
                        })
                }

                /// Fills a table with given column sums (`parts`) and row sums (`rows`):
                /// `cells[i][j]` is what part `i` takes of row `j` (a share of an expense item
                /// allocated to a base, by the item's balance rows). Part `i` is split between the
                /// rows in proportion to what they still have ([`Self::allocate`]); the last part
                /// takes what is left. Every part keeps its sum and every row gets exactly its own,
                /// whereas splitting every part by the initial rows could leave a unit on a row.
                /// Fails with [`KernelError::TableTotals`] when the parts and the rows do not add
                /// up to the same sum.
                pub fn allocate_table(parts: &[Self], rows: &[Self]) -> Result<Vec<Vec<Self>>, KernelError> {
                    let (of_parts, of_rows): (Self, Self) = (parts.iter().copied().sum(), rows.iter().copied().sum());
                    if of_parts != of_rows || (parts.is_empty() && !rows.iter().all(|r| r.is_zero())) {
                        return Err(KernelError::TableTotals { parts: of_parts.to_string(), rows: of_rows.to_string() });
                    }
                    let mut left: Vec<Self> = rows.to_vec();
                    let mut cells = Vec::with_capacity(parts.len());
                    for (i, part) in parts.iter().enumerate() {
                        let weights: Vec<Decimal> = left.iter().map(|l| l.0).collect();
                        let row = if i + 1 == parts.len() {
                            left.clone()
                        } else if part.is_zero() {
                            vec![Self::ZERO; left.len()]
                        } else if weights.iter().copied().sum::<Decimal>().is_zero() {
                            // The rows' remainders add up to zero but the part does not (parts of
                            // both signs): the first row takes it, and the following parts balance
                            // the rows again.
                            let mut row = vec![Self::ZERO; left.len()];
                            row[0] = *part;
                            row
                        } else {
                            Self::allocate(*part, &weights)?
                        };
                        for (l, c) in left.iter_mut().zip(&row) {
                            *l -= *c;
                        }
                        cells.push(row);
                    }
                    Ok(cells)
                }
            }

            impl fmt::Display for $name {
                fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                    let mut d = self.0;
                    d.rescale(Self::SCALE);
                    if Self::MIN_SHOWN < Self::SCALE {
                        d = d.normalize();
                        if d.scale() < Self::MIN_SHOWN {
                            d.rescale(Self::MIN_SHOWN);
                        }
                    }
                    fmt::Display::fmt(&d, f)
                }
            }

            impl fmt::Debug for $name {
                fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                    write!(f, "{}({})", stringify!($name), self)
                }
            }

            impl FromStr for $name {
                type Err = KernelError;

                fn from_str(input: &str) -> Result<Self, Self::Err> {
                    let normalized = normalize_input(input);
                    if normalized.is_empty() {
                        return Err(KernelError::InvalidNumber { kind: $label, input: input.to_string() });
                    }
                    let value = Decimal::from_str_exact(&normalized)
                        .or_else(|_| Decimal::from_scientific(&normalized))
                        .map_err(|_| {
                            // A syntactically valid number that does not fit a decimal at all.
                            if is_plain_number(&normalized) {
                                Self::out_of_range(input.trim())
                            } else {
                                KernelError::InvalidNumber { kind: $label, input: input.to_string() }
                            }
                        })?;
                    Self::checked(value).map_err(|_| Self::out_of_range(input.trim()))
                }
            }

            impl From<Decimal> for $name {
                fn from(value: Decimal) -> Self {
                    Self::new(value)
                }
            }

            impl From<$name> for Decimal {
                fn from(value: $name) -> Decimal {
                    value.0
                }
            }

            impl Add for $name {
                type Output = $name;
                fn add(self, rhs: $name) -> $name {
                    Self::new(self.0 + rhs.0)
                }
            }

            impl Sub for $name {
                type Output = $name;
                fn sub(self, rhs: $name) -> $name {
                    Self::new(self.0 - rhs.0)
                }
            }

            impl Neg for $name {
                type Output = $name;
                fn neg(self) -> $name {
                    Self::new(-self.0)
                }
            }

            impl AddAssign for $name {
                fn add_assign(&mut self, rhs: $name) {
                    *self = *self + rhs;
                }
            }

            impl SubAssign for $name {
                fn sub_assign(&mut self, rhs: $name) {
                    *self = *self - rhs;
                }
            }

            impl Sum for $name {
                fn sum<I: Iterator<Item = $name>>(iter: I) -> $name {
                    iter.fold($name::ZERO, |acc, v| acc + v)
                }
            }

            impl<'a> Sum<&'a $name> for $name {
                fn sum<I: Iterator<Item = &'a $name>>(iter: I) -> $name {
                    iter.fold($name::ZERO, |acc, v| acc + *v)
                }
            }

            impl Serialize for $name {
                fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                    serializer.collect_str(self)
                }
            }

            impl<'de> Deserialize<'de> for $name {
                fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                    struct V;
                    impl Visitor<'_> for V {
                        type Value = $name;
                        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                            write!(f, "десяткове число (рядок або число)")
                        }
                        fn visit_str<E: de::Error>(self, v: &str) -> Result<$name, E> {
                            v.parse().map_err(E::custom)
                        }
                        fn visit_i64<E: de::Error>(self, v: i64) -> Result<$name, E> {
                            $name::checked(Decimal::from(v)).map_err(E::custom)
                        }
                        fn visit_u64<E: de::Error>(self, v: u64) -> Result<$name, E> {
                            $name::checked(Decimal::from(v)).map_err(E::custom)
                        }
                        fn visit_f64<E: de::Error>(self, v: f64) -> Result<$name, E> {
                            // Shortest round-trip text form, then exact decimal parsing.
                            v.to_string().parse().map_err(E::custom)
                        }
                    }
                    deserializer.deserialize_any(V)
                }
            }
        }
    };
}

/// Whether `s` is an optionally signed decimal or scientific number (digits, one point, an
/// exponent). Tells "too large" from "not a number".
fn is_plain_number(s: &str) -> bool {
    // saturate: no sign: the digits as they are
    let s = s.strip_prefix(['-', '+']).unwrap_or(s);
    let (mantissa, exponent) = match s.split_once(['e', 'E']) {
        Some((m, e)) => (m, Some(e)),
        None => (s, None),
    };
    let mantissa_ok = !mantissa.is_empty()
        && mantissa.chars().filter(|c| *c == '.').count() <= 1
        && mantissa.chars().any(|c| c.is_ascii_digit())
        && mantissa.chars().all(|c| c.is_ascii_digit() || c == '.');
    let exponent_ok = exponent.is_none_or(|e| {
        // saturate: no sign of the exponent: the digits as they are
        let e = e.strip_prefix(['-', '+']).unwrap_or(e);
        !e.is_empty() && e.chars().all(|c| c.is_ascii_digit())
    });
    mantissa_ok && exponent_ok
}

// Domain limits. Amount: ±10 trillion hryvnias (10^15 kopecks), Qty: ±1 billion units,
// Price: ±1 trillion per unit, Rate: up to a million hryvnias per unit of currency. The products
// the engine computes from accepted values (price × qty ≤ 10^21, amount × rate ≤ 10^19) stay
// far below the decimal range (≈ 7.9 × 10^28); a product with too many digits loses only its
// smallest decimals, far beyond the kopeck. Results above the Amount limit are rejected when a
// document is validated or a movement is stored.
fixed_decimal!(
    /// Money amount with 2 decimal places (hryvnias and kopecks). Stored as kopecks.
    Amount in amount, 2, 2, "Сума", 10_000_000_000_000
);
fixed_decimal!(
    /// Quantity with 3 decimal places. Stored as thousandths.
    Qty in qty, 3, 3, "Кількість", 1_000_000_000
);
fixed_decimal!(
    /// Unit price with 4 decimal places. Lives only inside document JSON.
    Price in price, 4, 4, "Ціна", 1_000_000_000_000
);
fixed_decimal!(
    /// Exchange rate (UAH per one unit of currency). Keeps 8 decimals: the NBU publishes up to 7
    /// for low-value currencies (VND 0.0017576), and rounding them would move the hryvnia amount
    /// away from the official rate (П(С)БО 21, п. 5). The text form has at least 4 decimals
    /// (`41.2500`) and all the significant ones (`0.0017576`).
    Rate in rate, 8, 4, "Курс", 1_000_000
);

impl Mul<Qty> for Price {
    type Output = Amount;
    /// `price × qty`, rounded to kopecks.
    fn mul(self, rhs: Qty) -> Amount {
        Amount::new(self.decimal() * rhs.decimal())
    }
}

impl Mul<Price> for Qty {
    type Output = Amount;
    fn mul(self, rhs: Price) -> Amount {
        rhs * self
    }
}

impl Amount {
    /// Unit price `self / qty` with 4 decimal places; `None` for a zero quantity.
    pub fn unit_price(self, qty: Qty) -> Option<Price> {
        if qty.is_zero() {
            None
        } else {
            self.decimal().checked_div(qty.decimal()).map(Price::new)
        }
    }

    /// Amount in whole hryvnias as `i64` (truncated); convenient for thresholds in messages.
    /// Saturates at the `i64` range, like [`Amount::to_scaled`], and never silently returns zero.
    /// An amount in the books cannot reach that limit: [`Amount::MAX_UNITS`] is 10¹³.
    #[must_use]
    pub fn whole_units(self) -> i64 {
        self.decimal()
            .trunc()
            .to_i64()
            // saturate: `MAX_UNITS` is 10¹³, far below `i64::MAX`: the bound is never reached
            .unwrap_or(if self.decimal().is_sign_negative() {
                i64::MIN
            } else {
                i64::MAX
            })
    }
}

impl Qty {
    /// Cost share for this quantity out of a layer of `layer_qty` that costs `layer_amount`:
    /// `layer_amount × self / layer_qty`, rounded to kopecks. Returns the whole layer amount
    /// when `self == layer_qty`, which keeps FIFO layers free of rounding drift.
    pub fn share_of(self, layer_qty: Qty, layer_amount: Amount) -> Amount {
        if layer_qty.is_zero() {
            return Amount::ZERO;
        }
        if self == layer_qty {
            return layer_amount;
        }
        Amount::new(layer_amount.decimal() * self.decimal() / layer_qty.decimal())
    }
}

/// VAT contained in an amount that already includes VAT: `gross × rate / (1 + rate)`. `rate` is a
/// fraction (`0.20` for 20%). The typed form is [`crate::GrossAmount::split_vat`] (the same
/// digits); it computes VAT only on a hryvnia [`Amount`], not on a currency amount.
pub fn vat_from_gross(gross: Amount, rate: Decimal) -> Amount {
    let divisor = Decimal::ONE + rate;
    if divisor.is_zero() {
        return Amount::ZERO;
    }
    Amount::new(gross.decimal() * rate / divisor)
}

/// VAT charged on top of a net amount: `net × rate`. `rate` is a fraction (`0.20` for 20%).
/// The typed form is [`crate::NetAmount::with_vat`] (the same digits).
pub fn vat_on_net(net: Amount, rate: Decimal) -> Amount {
    Amount::new(net.decimal() * rate)
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;
    use proptest::prelude::*;
    use rust_decimal_macros::dec;

    fn a(s: &str) -> Amount {
        s.parse().unwrap()
    }

    #[test]
    fn rounding_is_midpoint_away_from_zero() {
        assert_eq!(a("1.005").to_string(), "1.01");
        assert_eq!(a("1.004").to_string(), "1.00");
        assert_eq!(a("-1.005").to_string(), "-1.01");
        assert_eq!(a("2.675").to_string(), "2.68");
        assert_eq!(Qty::new(dec!(0.0005)).to_string(), "0.001");
        assert_eq!(Rate::new(dec!(41.123456785)).to_string(), "41.12345679");
    }

    #[test]
    fn rate_keeps_the_precision_of_the_nbu_and_shows_at_least_four_decimals() {
        let r = |s: &str| s.parse::<Rate>().unwrap();
        // Values published by the NBU on 02.11.2026.
        assert_eq!(r("0.0017576").to_string(), "0.0017576");
        assert_eq!(r("0.28855").to_string(), "0.28855");
        assert_eq!(r("0.000506").to_string(), "0.000506");
        // The usual form is unchanged.
        assert_eq!(r("41.25").to_string(), "41.2500");
        assert_eq!(r("41.2500").to_string(), "41.2500");
        assert_eq!(Rate::ZERO.to_string(), "0.0000");
        assert_eq!(Rate::from_int(1).to_string(), "1.0000");
        // 1 000 000 × 0.0017576 = 1 757.60, not 1 800.00 at the rate rounded to 4 decimals
        let at = |rate: &str| {
            crate::FxRate::entered(crate::Currency::USD, r(rate))
                .unwrap()
                .convert(crate::CurAmount::new(a("1000000"), crate::Currency::USD))
                .unwrap()
        };
        assert_eq!(at("0.0017576"), a("1757.60"));
        assert_eq!(at("0.28855"), a("288550.00"));
        // Text stored by earlier versions reads back as the same value.
        assert_eq!(r("41.0000"), Rate::from_int(41));
    }

    #[test]
    fn display_keeps_fixed_scale_and_no_negative_zero() {
        assert_eq!(Amount::from_int(5).to_string(), "5.00");
        assert_eq!(Amount::ZERO.to_string(), "0.00");
        assert_eq!(a("-0.001").to_string(), "0.00");
        assert_eq!(Qty::from_int(2).to_string(), "2.000");
        assert_eq!(Price::new(dec!(1.5)).to_string(), "1.5000");
    }

    #[test]
    fn parsing_accepts_user_formats() {
        assert_eq!(a("1 234,50"), Amount::from_scaled(123_450));
        assert_eq!(a(" 12.3 "), Amount::from_scaled(1230));
        assert_eq!(a("1\u{a0}000"), Amount::from_scaled(100_000));
        assert_eq!(a("1e3"), Amount::from_scaled(100_000));
        assert!("".parse::<Amount>().is_err());
        assert!("abc".parse::<Amount>().is_err());
        assert!("1.2.3".parse::<Amount>().is_err());
        let err = "x".parse::<Qty>().unwrap_err();
        assert_eq!(err.to_string(), "Некоректне число «x» для типу Кількість");
    }

    #[test]
    fn scaled_round_trip() {
        assert_eq!(a("12.34").to_scaled(), 1234);
        assert_eq!(Amount::from_scaled(-5).to_string(), "-0.05");
        assert_eq!(Qty::new(dec!(1.5)).to_scaled(), 1500);
        assert_eq!(Rate::new(dec!(41.25)).to_scaled(), 4_125_000_000);
    }

    #[test]
    fn arithmetic() {
        assert_eq!(a("10.10") + a("0.95"), a("11.05"));
        assert_eq!(a("10.10") - a("0.95"), a("9.15"));
        assert_eq!(-a("3.00"), a("-3.00"));
        let mut x = a("1.00");
        x += a("2.50");
        x -= a("0.25");
        assert_eq!(x, a("3.25"));
        let total: Amount = [a("1.10"), a("2.20"), a("3.30")].iter().sum();
        assert_eq!(total, a("6.60"));
        assert_eq!(a("100.00").mul_dec(dec!(0.18)), a("18.00"));
        assert_eq!(a("10.00").div_dec(dec!(3)), Some(a("3.33")));
        assert_eq!(a("10.00").div_dec(Decimal::ZERO), None);
        assert_eq!(a("1.00").min_of(a("2.00")), a("1.00"));
        assert_eq!(a("1.00").max_of(a("2.00")), a("2.00"));
    }

    #[test]
    fn price_times_qty() {
        let p = Price::new(dec!(12.3456));
        let q = Qty::new(dec!(3.5));
        // 12.3456 × 3.5 = 43.2096 → 43.21
        assert_eq!(p * q, a("43.21"));
        assert_eq!(q * p, a("43.21"));
    }

    #[test]
    fn currency_conversion() {
        use crate::{CurAmount, Currency, FxRate};
        let usd = CurAmount::new(a("100.00"), Currency::USD);
        let rate = FxRate::entered(Currency::USD, Rate::new(dec!(41.2345))).unwrap();
        assert_eq!(rate.convert(usd), Ok(a("4123.45")));
        assert_eq!(rate.to_currency(a("4123.45")), usd);
        // A zero rate is invalid: nothing can be converted with it.
        assert!(FxRate::entered(Currency::USD, Rate::ZERO).is_err());
    }

    #[test]
    fn unit_price_and_share() {
        assert_eq!(
            a("100.00").unit_price(Qty::from_int(3)),
            Some(Price::new(dec!(33.3333)))
        );
        assert_eq!(a("1.00").unit_price(Qty::ZERO), None);
        let layer_qty = Qty::from_int(3);
        let layer_amount = a("100.00");
        assert_eq!(
            Qty::from_int(1).share_of(layer_qty, layer_amount),
            a("33.33")
        );
        assert_eq!(
            Qty::from_int(3).share_of(layer_qty, layer_amount),
            a("100.00")
        );
        assert_eq!(
            Qty::from_int(1).share_of(Qty::ZERO, layer_amount),
            Amount::ZERO
        );
    }

    #[test]
    fn vat_helpers() {
        assert_eq!(vat_from_gross(a("1200.00"), dec!(0.20)), a("200.00"));
        // 100 × 0.2 / 1.2 = 16.666… → 16.67
        assert_eq!(vat_from_gross(a("100.00"), dec!(0.20)), a("16.67"));
        assert_eq!(vat_from_gross(a("107.00"), dec!(0.07)), a("7.00"));
        assert_eq!(vat_on_net(a("1000.00"), dec!(0.20)), a("200.00"));
        assert_eq!(vat_on_net(a("33.33"), dec!(0.20)), a("6.67"));
    }

    #[test]
    fn allocate_gives_remainder_to_largest_weight() {
        // 100 / 3 equal weights: 33.33 ×3 = 99.99, remainder 0.01 → first (ties → first).
        let shares = Amount::allocate(a("100.00"), &[dec!(1), dec!(1), dec!(1)]).unwrap();
        assert_eq!(shares, vec![a("33.34"), a("33.33"), a("33.33")]);
        // Weights 1:2:7 of 10.01 → 1.001, 2.002, 7.007 → 1.00, 2.00, 7.01 (sum 10.01 exactly).
        let shares = Amount::allocate(a("10.01"), &[dec!(1), dec!(2), dec!(7)]).unwrap();
        assert_eq!(shares, vec![a("1.00"), a("2.00"), a("7.01")]);
        // 0.05 over 3,3,3 → 0.0166… each: cut to 0.01, and the two leftover cents go to the first
        // two. Rounding every share up and taking the extra cent off the first would give 0.01,
        // 0.02, 0.02
        let shares = Amount::allocate(a("0.05"), &[dec!(3), dec!(3), dec!(3)]).unwrap();
        assert_eq!(shares, vec![a("0.02"), a("0.02"), a("0.01")]);
        // Remainder to the largest weight, not the first.
        let shares = Amount::allocate(a("1.00"), &[dec!(1), dec!(1), dec!(4)]).unwrap();
        assert_eq!(shares, vec![a("0.17"), a("0.17"), a("0.66")]);
    }

    /// The largest remainder method: every share is the exact proportional value cut to cents, and
    /// the leftover cents go one by one to the largest cut-off remainders (the first of equal
    /// ones). No share is negative when the total and the weights are not, and each is within a
    /// cent of its exact value.
    #[test]
    fn allocate_is_the_largest_remainder() {
        // 0,14 on 21 weights (14 × 6, 20, 6 × 6; sum 140): exact 0,006 × 20 and 0,02. Cutting gives
        // 0,02, and the 12 leftover cents go to the first twelve 0,006. (Rounding every share and
        // putting the rest on the largest weight would give 20 × 0,01 + 0,02 − 0,08 = −0,06 on it.)
        let mut weights = vec![dec!(6); 14];
        weights.push(dec!(20));
        weights.extend([dec!(6); 6]);
        let shares = Amount::allocate(a("0.14"), &weights).unwrap();
        let mut expected = vec![a("0.01"); 12];
        expected.extend([a("0.00"), a("0.00"), a("0.02")]);
        expected.extend([a("0.00"); 6]);
        assert_eq!(shares, expected);
        // 0,05 on ten equal weights: 0,005 each → the first five 0,01 (was −0,04 and 9 × 0,01)
        let shares = Amount::allocate(a("0.05"), &[dec!(1); 10]).unwrap();
        let mut expected = vec![a("0.01"); 5];
        expected.extend([a("0.00"); 5]);
        assert_eq!(shares, expected);
        // A negative total gives the same shares with the sign: −allocate(x) = allocate(−x).
        let shares = Amount::allocate(a("-0.05"), &[dec!(1); 10]).unwrap();
        let mut expected = vec![a("-0.01"); 5];
        expected.extend([a("0.00"); 5]);
        assert_eq!(shares, expected);
    }

    fn table(parts: &[&str], rows: &[&str]) -> Vec<Vec<Amount>> {
        let (parts, rows): (Vec<Amount>, Vec<Amount>) = (
            parts.iter().map(|p| a(p)).collect(),
            rows.iter().map(|r| a(r)).collect(),
        );
        let cells = Amount::allocate_table(&parts, &rows).unwrap();
        for (part, row) in parts.iter().zip(&cells) {
            assert_eq!(row.iter().copied().sum::<Amount>(), *part);
        }
        for (j, r) in rows.iter().enumerate() {
            assert_eq!(cells.iter().map(|c| c[j]).sum::<Amount>(), *r);
        }
        cells
    }

    /// Every part keeps its sum and every row gets exactly its own (an overhead item allocated to
    /// its bases, by the item's balance rows on 91).
    #[test]
    fn allocate_table_holds_both_sums() {
        // 33,33 + 33,33 + 33,34 over 50,00 + 50,00: four 16,67 and two 16,66. Splitting every part
        // alone (33,33 → 16,67 + 16,66, the cent to the first) would give 49,99 and 50,01
        let mut all: Vec<Amount> = table(&["33.33", "33.33", "33.34"], &["50", "50"]).concat();
        all.sort();
        assert_eq!(
            all,
            ["16.66", "16.66", "16.67", "16.67", "16.67", "16.67"].map(a)
        );
        // Three rows of 0,01 and three parts of 0,01: one cent each, not all on the first row.
        let cells = table(&["0.01", "0.01", "0.01"], &["0.01", "0.01", "0.01"]);
        assert!(
            cells
                .iter()
                .all(|row| row.iter().filter(|c| !c.is_zero()).count() == 1)
        );
        // Rows that net to zero (a correction moved 100,00 between divisions) still close.
        assert_eq!(
            table(&["0", "0"], &["100", "-100"]),
            vec![vec![a("0"), a("0")], vec![a("100"), a("-100")]]
        );
        table(&["300", "200"], &["600", "-100"]);
        // What is left adds up to zero while a part does not (parts of two signs).
        table(&["5", "-5"], &["3", "-3"]);
        // A cent item on 21 bases: shares 0,00–0,02, no cell is negative.
        let mut weights = vec![dec!(6); 14];
        weights.push(dec!(20));
        weights.extend([dec!(6); 6]);
        let shares = Amount::allocate(a("0.14"), &weights).unwrap();
        let shares: Vec<String> = shares.iter().map(|s| s.to_string()).collect();
        let shares: Vec<&str> = shares.iter().map(String::as_str).collect();
        let cells = table(&shares, &["0.08", "0.06"]);
        assert!(cells.concat().iter().all(|c| !c.is_negative()));
        assert_eq!(
            Amount::allocate_table(&[a("1")], &[a("2")]),
            Err(KernelError::TableTotals {
                parts: "1.00".into(),
                rows: "2.00".into()
            })
        );
    }

    #[test]
    fn allocate_edge_cases() {
        assert_eq!(Amount::allocate(Amount::ZERO, &[]).unwrap(), vec![]);
        assert_eq!(
            Amount::allocate(a("1.00"), &[]),
            Err(KernelError::ZeroWeights)
        );
        assert_eq!(
            Amount::allocate(a("1.00"), &[dec!(0), dec!(0)]),
            Err(KernelError::ZeroWeights)
        );
        let shares = Amount::allocate(a("-10.00"), &[dec!(1), dec!(2)]).unwrap();
        assert_eq!(shares, vec![a("-3.33"), a("-6.67")]);
        let q = Qty::allocate(Qty::from_int(1), &[dec!(1), dec!(1), dec!(1)]).unwrap();
        assert_eq!(
            q,
            vec![
                Qty::new(dec!(0.334)),
                Qty::new(dec!(0.333)),
                Qty::new(dec!(0.333))
            ]
        );
    }

    #[test]
    fn limits_are_inclusive_and_reported_in_ukrainian() {
        assert_eq!(a("10000000000000").to_string(), "10000000000000.00");
        assert_eq!(a("-10 000 000 000 000,00"), -Amount::max_value());
        let err = "10000000000000.01".parse::<Amount>().unwrap_err();
        assert_eq!(
            err.to_string(),
            "Значення «10000000000000.01» для типу Сума перевищує допустиму межу ±10 000 000 000 000"
        );
        assert!(matches!(err, KernelError::OutOfRange { .. }));
        assert_eq!("1000000000".parse::<Qty>().unwrap(), Qty::max_value());
        assert!("1000000000.001".parse::<Qty>().is_err());
        assert!("1000000000000".parse::<Price>().is_ok());
        assert!("1000000000000.0001".parse::<Price>().is_err());
        assert!("1000000".parse::<Rate>().is_ok());
        assert!("1000000.0001".parse::<Rate>().is_err());
        // Far beyond the decimal range: still "too large", not "not a number".
        let huge = "1e40".parse::<Amount>().unwrap_err();
        assert!(matches!(huge, KernelError::OutOfRange { .. }), "{huge:?}");
        let huge = "79228162514264337593543950336000"
            .parse::<Price>()
            .unwrap_err();
        assert!(matches!(huge, KernelError::OutOfRange { .. }), "{huge:?}");
        assert!(matches!(
            "1e".parse::<Amount>().unwrap_err(),
            KernelError::InvalidNumber { .. }
        ));
        // JSON numbers are bounded too
        assert!(serde_json::from_value::<Qty>(serde_json::json!(1_000_000_001)).is_err());
        assert!(serde_json::from_value::<Qty>(serde_json::json!(-1_000_000_000)).is_ok());
        assert!(serde_json::from_value::<Amount>(serde_json::json!(u64::MAX)).is_err());
        assert!(serde_json::from_value::<Amount>(serde_json::json!(1.0e20)).is_err());
        // The limits keep every product the engine computes inside the decimal range.
        let product = Price::max_value() * Qty::max_value();
        assert_eq!(
            product.decimal(),
            Decimal::from(10i64.pow(12)) * Decimal::from(10i64.pow(9))
        );
        assert!(!product.in_range());
        let max_rate = crate::FxRate::entered(crate::Currency::USD, Rate::max_value()).unwrap();
        assert!(
            max_rate
                .convert(crate::CurAmount::new(
                    Amount::max_value(),
                    crate::Currency::USD
                ))
                .unwrap()
                .is_positive()
        );
        assert_eq!(
            Amount::max_value().try_to_scaled(),
            Ok(1_000_000_000_000_000)
        );
        assert_eq!(Amount::checked(dec!(0.004)), Ok(Amount::ZERO));
        assert!(Amount::checked(dec!(10000000000000.005)).is_err());
    }

    #[test]
    fn serde_as_strings() {
        let v = serde_json::to_value(a("1234.5")).unwrap();
        assert_eq!(v, serde_json::json!("1234.50"));
        let back: Amount = serde_json::from_value(serde_json::json!("1234,50")).unwrap();
        assert_eq!(back, a("1234.50"));
        let from_num: Amount = serde_json::from_value(serde_json::json!(12.5)).unwrap();
        assert_eq!(from_num, a("12.50"));
        let from_int: Qty = serde_json::from_value(serde_json::json!(7)).unwrap();
        assert_eq!(from_int.to_string(), "7.000");
        assert!(serde_json::from_value::<Amount>(serde_json::json!("x")).is_err());
        assert!(serde_json::from_value::<Amount>(serde_json::json!(true)).is_err());
    }

    proptest! {
        /// For any parts and rows with the same sum, every part and every row keeps its own sum.
        #[test]
        fn allocate_table_holds_both_sums_always(
            parts in prop::collection::vec(0i64..1_000_000, 1..8),
            rows in prop::collection::vec(-500_000i64..1_000_000, 1..6),
        ) {
            let mut rows: Vec<Amount> = rows.into_iter().map(Amount::from_scaled).collect();
            let parts: Vec<Amount> = parts.into_iter().map(Amount::from_scaled).collect();
            // The last row makes the sums equal.
            let diff = parts.iter().copied().sum::<Amount>() - rows.iter().copied().sum::<Amount>();
            *rows.last_mut().unwrap() += diff;
            let cells = Amount::allocate_table(&parts, &rows).unwrap();
            for (part, row) in parts.iter().zip(&cells) {
                prop_assert_eq!(row.iter().copied().sum::<Amount>(), *part);
            }
            for (j, r) in rows.iter().enumerate() {
                prop_assert_eq!(cells.iter().map(|c| c[j]).sum::<Amount>(), *r);
            }
        }

        #[test]
        fn allocate_sums_to_total(total in -10_000_000i64..10_000_000, weights in prop::collection::vec(1i64..1_000_000, 1..20)) {
            let total = Amount::from_scaled(total);
            let w: Vec<Decimal> = weights.iter().map(|x| Decimal::from(*x)).collect();
            let shares = Amount::allocate(total, &w).unwrap();
            prop_assert_eq!(shares.len(), w.len());
            let sum: Amount = shares.iter().sum();
            prop_assert_eq!(sum, total);
            // The largest remainder: less than a cent from the exact value, the sign of the total.
            let wsum: Decimal = w.iter().copied().sum();
            for (s, wi) in shares.iter().zip(&w) {
                let exact = total.decimal() * *wi / wsum;
                prop_assert!((s.decimal() - exact).abs() < dec!(0.01));
                prop_assert!(total.is_negative() || !s.is_negative());
            }
            // Each share deviates from the exact proportional value by less than the remainder bound.
            let n = Decimal::from(w.len() as i64);
            let wsum: Decimal = w.iter().copied().sum();
            for (s, wi) in shares.iter().zip(&w) {
                let exact = total.decimal() * *wi / wsum;
                prop_assert!((s.decimal() - exact).abs() <= n * dec!(0.01));
            }
        }

        #[test]
        fn add_sub_round_trip(x in -1_000_000_000i64..1_000_000_000, y in -1_000_000_000i64..1_000_000_000) {
            let ax = Amount::from_scaled(x);
            let ay = Amount::from_scaled(y);
            prop_assert_eq!(ax + ay - ay, ax);
            prop_assert_eq!((ax + ay).to_scaled(), x + y);
        }

        #[test]
        fn display_parse_round_trip(x in -1_000_000_000_000_000i64..=1_000_000_000_000_000) {
            let v = Amount::from_scaled(x);
            let back: Amount = v.to_string().parse().unwrap();
            prop_assert_eq!(back, v);
        }

        #[test]
        fn values_beyond_the_limit_never_parse(extra in 1i64..1_000_000_000, negative in any::<bool>()) {
            // The limit plus at least one kopeck.
            let scaled = Amount::MAX_UNITS * 100 + extra;
            let v = Amount::from_scaled(if negative { -scaled } else { scaled });
            prop_assert!(!v.in_range());
            prop_assert!(v.to_string().parse::<Amount>().is_err());
            prop_assert!(serde_json::from_value::<Amount>(serde_json::json!(v.to_string())).is_err());
        }
    }
}
