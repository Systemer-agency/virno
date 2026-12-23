//! Calendar days with a fraction ([`FractionalDays`]): a vacation entitlement balance, the days of
//! a proportional vacation (ст. 6 Закону «Про відпустки»: the days earned for the time worked), the
//! days compensated at dismissal (ст. 24), the days granted in advance. Part of a day is kept until
//! a rule rounds it to a whole day; [`super::Days`] are whole calendar days and do not add up with
//! these without [`From`].
//!
//! ```
//! use kernel::{Days, FractionalDays};
//! // 24 days for 200 of 365 days worked: 13,15… — 13 by the arithmetic rule, 14 rounded up
//! let earned = FractionalDays::pro_rata(Days::new(24), Days::new(200), Days::new(365)).unwrap();
//! assert_eq!(earned.round_half_up().whole_days(), Some(Days::new(13)));
//! assert_eq!(earned.ceil().whole_days(), Some(Days::new(14)));
//! // a balance minus a vacation of whole days
//! let left = FractionalDays::new("12.5".parse().unwrap()) - FractionalDays::from(Days::new(14));
//! assert_eq!(left.format_ua(), "-1,5 дн.");
//! assert_eq!(left.positive_part(), FractionalDays::ZERO);
//! ```
//!
//! ```compile_fail,E0308
//! use kernel::{Days, FractionalDays};
//! let _ = FractionalDays::ZERO + Days::new(1); // whole days convert explicitly
//! ```

use std::fmt;
use std::iter::Sum;
use std::ops::{Add, AddAssign, Neg, Sub, SubAssign};
use std::str::FromStr;

use rust_decimal::prelude::ToPrimitive;
use rust_decimal::{Decimal, RoundingStrategy};
use serde::de::{self, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use super::time::Days;
use super::{ValueError, ValueKind};
use crate::Qty;

/// Calendar days with a fraction (see the module). Kept as given (`12.5`, `-3.50`, `24`); equality
/// is numeric. In JSON it is written like a decimal in a field, as a string of its digits
/// (`"12.5"`), and read from a string (also with a comma) or a number.
#[must_use]
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
#[repr(transparent)]
pub struct FractionalDays(Decimal);

impl FractionalDays {
    pub const ZERO: FractionalDays = FractionalDays(Decimal::ZERO);

    pub fn new(days: Decimal) -> Self {
        FractionalDays(days)
    }

    /// `full × part / whole`, multiplying first: the days of `full` earned for `part` of `whole`
    /// days (the proportional vacation). `None` for a zero `whole`.
    pub fn pro_rata(full: Days, part: Days, whole: Days) -> Option<Self> {
        (!whole.is_zero()).then(|| {
            FractionalDays(
                Decimal::from(full.get()) * Decimal::from(part.get()) / Decimal::from(whole.get()),
            )
        })
    }

    /// Days from a register resource kept as a quantity (scale 3).
    pub fn from_qty(q: Qty) -> Self {
        FractionalDays(q.decimal())
    }

    /// The days as a quantity of a register resource: rounded to three decimals (`Qty::new`).
    pub fn to_qty(self) -> Qty {
        Qty::new(self.0)
    }

    /// The number of days.
    #[must_use]
    pub fn decimal(self) -> Decimal {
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

    #[must_use]
    pub fn is_negative(self) -> bool {
        self.0 < Decimal::ZERO
    }

    /// The days when positive, otherwise zero (a balance that is not an advance).
    pub fn positive_part(self) -> Self {
        self.max_of(FractionalDays::ZERO)
    }

    pub fn min_of(self, other: Self) -> Self {
        if other < self { other } else { self }
    }

    pub fn max_of(self, other: Self) -> Self {
        if other > self { other } else { self }
    }

    /// Rounds to a whole day by the arithmetic rule: half a day or more rounds up (away from zero).
    pub fn round_half_up(self) -> Self {
        FractionalDays(
            self.0
                .round_dp_with_strategy(0, RoundingStrategy::MidpointAwayFromZero),
        )
    }

    /// Rounds to a whole day, with any part of a day rounded up.
    pub fn ceil(self) -> Self {
        FractionalDays(self.0.ceil())
    }

    /// The whole days, when there is no part of a day; `None` for a fraction (round first) or a
    /// number out of `i64`.
    #[must_use]
    pub fn whole_days(self) -> Option<Days> {
        if self.0.fract().is_zero() {
            self.0.to_i64().map(Days::new)
        } else {
            None
        }
    }

    /// Without trailing zeros (`12.50` → `12.5`): the text the rights of a dismissal write.
    pub fn normalized(self) -> Self {
        FractionalDays(self.0.normalize())
    }

    /// The text for the accountant: «12,5 дн.», «24 дн.».
    #[must_use]
    pub fn format_ua(self) -> String {
        format!(
            "{} дн.",
            crate::format_trimmed_ua(&self.0.normalize().to_string())
        )
    }
}

impl From<Days> for FractionalDays {
    fn from(d: Days) -> Self {
        FractionalDays(Decimal::from(d.get()))
    }
}

impl fmt::Display for FractionalDays {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.0, f)
    }
}

impl fmt::Debug for FractionalDays {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "FractionalDays({})", self.0)
    }
}

impl FromStr for FractionalDays {
    type Err = ValueError;
    /// The days as the accountant types them: `12`, `12,5`, `-3.75`.
    fn from_str(input: &str) -> Result<Self, ValueError> {
        Decimal::from_str_exact(&crate::number::normalize_input(input))
            .map(FractionalDays)
            .map_err(|_| {
                ValueError::new(
                    ValueKind::FractionalDays,
                    input,
                    format!(
                        "Некоректна кількість днів «{input}»: очікується число, наприклад 12,5"
                    ),
                )
            })
    }
}

impl Add for FractionalDays {
    type Output = FractionalDays;
    fn add(self, rhs: FractionalDays) -> FractionalDays {
        FractionalDays(self.0 + rhs.0)
    }
}

impl Sub for FractionalDays {
    type Output = FractionalDays;
    fn sub(self, rhs: FractionalDays) -> FractionalDays {
        FractionalDays(self.0 - rhs.0)
    }
}

impl Neg for FractionalDays {
    type Output = FractionalDays;
    fn neg(self) -> FractionalDays {
        FractionalDays(-self.0)
    }
}

impl AddAssign for FractionalDays {
    fn add_assign(&mut self, rhs: FractionalDays) {
        self.0 += rhs.0;
    }
}

impl SubAssign for FractionalDays {
    fn sub_assign(&mut self, rhs: FractionalDays) {
        self.0 -= rhs.0;
    }
}

impl Sum for FractionalDays {
    fn sum<I: Iterator<Item = FractionalDays>>(iter: I) -> FractionalDays {
        FractionalDays(iter.map(|d| d.0).sum())
    }
}

impl<'a> Sum<&'a FractionalDays> for FractionalDays {
    fn sum<I: Iterator<Item = &'a FractionalDays>>(iter: I) -> FractionalDays {
        FractionalDays(iter.map(|d| d.0).sum())
    }
}

impl Serialize for FractionalDays {
    /// Serialized like a decimal in a field: a string of its digits, keeping the given scale.
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        Serialize::serialize(&self.0, serializer)
    }
}

impl<'de> Deserialize<'de> for FractionalDays {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct V;
        impl Visitor<'_> for V {
            type Value = FractionalDays;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("кількість днів (рядок або число)")
            }
            fn visit_str<E: de::Error>(self, v: &str) -> Result<FractionalDays, E> {
                v.parse().map_err(E::custom)
            }
            fn visit_i64<E: de::Error>(self, v: i64) -> Result<FractionalDays, E> {
                Ok(FractionalDays(Decimal::from(v)))
            }
            fn visit_u64<E: de::Error>(self, v: u64) -> Result<FractionalDays, E> {
                Ok(FractionalDays(Decimal::from(v)))
            }
            fn visit_f64<E: de::Error>(self, v: f64) -> Result<FractionalDays, E> {
                v.to_string().parse().map_err(E::custom)
            }
        }
        deserializer.deserialize_any(V)
    }
}

#[cfg(feature = "schema")]
impl schemars::JsonSchema for FractionalDays {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "FractionalDays".into()
    }
    fn schema_id() -> std::borrow::Cow<'static, str> {
        "kernel::FractionalDays".into()
    }
    fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({
            "type": "string",
            "title": "Календарні дні з часткою",
            "description": "Кількість календарних днів десятковим числом рядком із крапкою (12.5); сервер приймає й число та кому",
            "pattern": "^-?\\d+(\\.\\d+)?$",
            "examples": ["24", "12.5"],
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal_macros::dec;
    use serde_json::json;

    #[test]
    fn keeps_the_scale_as_given() {
        let d: FractionalDays = serde_json::from_value(json!("-3,50")).unwrap();
        assert_eq!(serde_json::to_value(d).unwrap(), json!("-3.50"));
        assert_eq!(serde_json::to_value(d.normalized()).unwrap(), json!("-3.5"));
        let n: FractionalDays = serde_json::from_value(json!(24)).unwrap();
        assert_eq!(n, FractionalDays::from(Days::new(24)));
        assert_eq!(
            "три".parse::<FractionalDays>().unwrap_err().kind(),
            ValueKind::FractionalDays
        );
    }

    #[test]
    fn rounds_to_whole_days() {
        let half = FractionalDays::new(dec!(12.5));
        assert_eq!(half.round_half_up().whole_days(), Some(Days::new(13)));
        assert_eq!(half.ceil().whole_days(), Some(Days::new(13)));
        assert_eq!(half.whole_days(), None);
        let low = FractionalDays::new(dec!(12.1));
        assert_eq!(low.round_half_up().whole_days(), Some(Days::new(12)));
        assert_eq!(low.ceil().whole_days(), Some(Days::new(13)));
        assert_eq!(
            FractionalDays::pro_rata(Days::new(24), Days::new(1), Days::ZERO),
            None
        );
    }

    #[test]
    fn a_register_quantity_has_three_decimals() {
        let third = FractionalDays::pro_rata(Days::new(1), Days::new(1), Days::new(3)).unwrap();
        assert_eq!(third.to_qty(), Qty::new(dec!(0.333)));
        assert_eq!(
            FractionalDays::from_qty(Qty::new(dec!(1.5))),
            FractionalDays::new(dec!(1.5))
        );
        assert_eq!(
            [
                FractionalDays::new(dec!(1.5)),
                FractionalDays::new(dec!(-0.5))
            ]
            .iter()
            .sum::<FractionalDays>(),
            FractionalDays::new(dec!(1))
        );
    }
}
