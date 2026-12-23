//! A total of rounded parts: [`SumOfRounded<T>`]. A printed total equals the sum of its printed
//! lines: the total of a form, a register or a payroll sheet is added up from values already
//! rounded to their scale, never rounded separately from the exact sum (a total in thousands
//! rounded independently of its lines differs from their sum by a unit).
//!
//! A `SumOfRounded` is made only by [`SumOfRounded::of`] (or [`SumOfRounded::plus`]) from values of
//! a rounded type ([`RoundedValue`]: [`crate::Amount`], [`crate::Qty`], [`crate::Thousands`] and
//! the amount kinds). An [`crate::Exact`] is not one, so «round the exact total» does not compile
//! where a `SumOfRounded` is expected.
//!
//! ```
//! use kernel::{Amount, SumOfRounded};
//! let lines: Vec<Amount> = ["0.33", "0.33", "0.34"].iter().map(|s| s.parse().unwrap()).collect();
//! let total = SumOfRounded::of(lines.iter().copied());
//! assert_eq!(total.value().to_string(), "1.00");
//! ```
//!
//! What does not compile:
//!
//! ```compile_fail,E0277
//! use kernel::{Exact, SumOfRounded};
//! let _ = SumOfRounded::of([Exact::ZERO]); // the exact parts are not rounded
//! ```
//!
//! ```compile_fail,E0423
//! use kernel::{Amount, SumOfRounded};
//! let _ = SumOfRounded(Amount::ZERO); // a total is added up, not given
//! ```

use std::fmt;
use std::ops::Add;

use crate::values::amount_kinds::{BookCost, TaxCost, TransferredTax, WithheldTax};
use crate::values::vat::{GrossAmount, NetAmount};
use crate::{Amount, Qty, Thousands};

mod sealed {
    pub trait Sealed {}
}

/// A value already rounded to its scale (the sum of two such values is one too).
pub trait RoundedValue: Copy + Add<Output = Self> + sealed::Sealed {
    const ZERO: Self;
}

macro_rules! rounded {
    ($($t:ty),* $(,)?) => {$(
        impl sealed::Sealed for $t {}
        impl RoundedValue for $t {
            const ZERO: Self = <$t>::ZERO;
        }
    )*};
}

rounded!(
    Amount,
    Qty,
    NetAmount,
    GrossAmount,
    WithheldTax,
    TransferredTax,
    TaxCost,
    BookCost,
    Thousands,
);

/// The total of rounded parts.
#[must_use]
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(transparent)]
pub struct SumOfRounded<T>(T);

impl<T: RoundedValue> SumOfRounded<T> {
    /// The total of no parts.
    pub fn zero() -> Self {
        SumOfRounded(T::ZERO)
    }

    pub fn of(parts: impl IntoIterator<Item = T>) -> Self {
        SumOfRounded(parts.into_iter().fold(T::ZERO, |acc, p| acc + p))
    }

    /// The total with one more part.
    pub fn plus(self, part: T) -> Self {
        SumOfRounded(self.0 + part)
    }

    /// The total as a value of its type.
    pub fn value(self) -> T {
        self.0
    }
}

impl<T: RoundedValue> Add for SumOfRounded<T> {
    type Output = SumOfRounded<T>;
    fn add(self, rhs: Self) -> Self {
        SumOfRounded(self.0 + rhs.0)
    }
}

impl<T: fmt::Display> fmt::Display for SumOfRounded<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

impl<T: fmt::Debug> fmt::Debug for SumOfRounded<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "SumOfRounded({:?})", self.0)
    }
}

impl<T: serde::Serialize> serde::Serialize for SumOfRounded<T> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.serialize(serializer)
    }
}

#[cfg(feature = "schema")]
impl<T: schemars::JsonSchema> schemars::JsonSchema for SumOfRounded<T> {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        T::schema_name()
    }

    fn inline_schema() -> bool {
        true
    }

    fn json_schema(generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
        T::json_schema(generator)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_total_is_the_sum_of_the_rounded_parts() {
        // Three thirds of 1,00 rounded each: 0,33 + 0,33 + 0,33 = 0,99, not round(1,00).
        let third: Amount = "0.33".parse().unwrap();
        let t = SumOfRounded::of([third, third, third]);
        assert_eq!(t.value().to_string(), "0.99");
        assert_eq!(t.plus("0.01".parse().unwrap()).value().to_string(), "1.00");
        assert_eq!(SumOfRounded::<Qty>::zero().value(), Qty::ZERO);
        assert_eq!(serde_json::to_string(&t).unwrap(), r#""0.99""#);
        assert_eq!(
            std::mem::size_of::<SumOfRounded<Amount>>(),
            std::mem::size_of::<Amount>()
        );
    }
}
