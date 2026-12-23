//! Amounts that must not be mixed with amounts of another meaning: each is an [`Amount`] under its
//! own name, adds only to its own kind and has no conversion into another kind. The compiler tells
//! them apart at no cost (`#[repr(transparent)]`).
//!
//! * [`WithheldTax`] and [`TransferredTax`]: a tax withheld from income and a tax paid to the
//!   budget (ПДФО, військовий збір). Withheld is not paid: the debt to the budget is
//!   [`WithheldTax::unpaid`] (otherwise `pdfo_paid += p.pdfo` would count the tax withheld on
//!   dividends as transferred; under пп. 168.1.2, 168.1.4 ПКУ the agent transfers the withheld tax
//!   together with the payment of the income).
//! * [`TaxCost`] and [`BookCost`]: the tax and book value of a fixed asset (пп. 14.1.138 ПКУ,
//!   НП(С)БО 7): two figures for one asset (the tax value is frozen while the asset is held for
//!   sale on 286), never added or swapped.
//!
//! ```
//! use kernel::{Amount, TransferredTax, WithheldTax};
//! let withheld = WithheldTax::new(Amount::new(1800.into()));
//! let paid = TransferredTax::new(Amount::new(1000.into()));
//! assert_eq!(withheld.unpaid(paid), Amount::new(800.into()));
//! ```
//!
//! What does not compile:
//!
//! ```compile_fail,E0308
//! use kernel::{TransferredTax, WithheldTax};
//! let mut paid = TransferredTax::ZERO;
//! paid += WithheldTax::ZERO; // withheld is not transferred
//! ```
//!
//! ```compile_fail,E0308
//! use kernel::{BookCost, TaxCost};
//! let _ = TaxCost::ZERO + BookCost::ZERO;
//! ```
//!
//! ```compile_fail,E0308
//! use kernel::{Amount, TaxCost};
//! let _ = TaxCost::ZERO + Amount::ZERO;
//! ```

use std::fmt;
use std::iter::Sum;
use std::ops::{Add, AddAssign, Neg, Sub, SubAssign};
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::{Amount, KernelError};

macro_rules! amount_kind {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        #[must_use]
        #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize)]
        #[serde(transparent)]
        #[repr(transparent)]
        pub struct $name(Amount);

        impl $name {
            pub const ZERO: $name = $name(Amount::ZERO);

            /// The amount of this kind.
            pub fn new(amount: Amount) -> Self {
                $name(amount)
            }

            /// The amount itself.
            pub fn amount(self) -> Amount {
                self.0
            }

            #[must_use]
            pub fn is_zero(self) -> bool {
                self.0.is_zero()
            }

            #[must_use]
            pub fn is_negative(self) -> bool {
                self.0.is_negative()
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
            type Err = KernelError;
            fn from_str(input: &str) -> Result<Self, KernelError> {
                input.parse().map($name)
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
                $name(iter.map(|v| v.0).sum())
            }
        }

        impl<'a> Sum<&'a $name> for $name {
            fn sum<I: Iterator<Item = &'a $name>>(iter: I) -> $name {
                $name(iter.map(|v| v.0).sum())
            }
        }

        #[cfg(feature = "schema")]
        impl schemars::JsonSchema for $name {
            fn schema_name() -> std::borrow::Cow<'static, str> {
                stringify!($name).into()
            }

            fn schema_id() -> std::borrow::Cow<'static, str> {
                concat!("kernel::", stringify!($name)).into()
            }

            fn json_schema(generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
                <Amount as schemars::JsonSchema>::json_schema(generator)
            }
        }
    };
}

amount_kind!(
    /// A tax withheld from an income (ПДФО, військовий збір): what the agent kept, not what it
    /// paid. Written as an [`Amount`].
    WithheldTax
);

amount_kind!(
    /// A tax transferred to the budget: a payment, not a withholding. Written as an [`Amount`].
    TransferredTax
);

amount_kind!(
    /// The tax value of a fixed asset (пп. 14.1.138 ПКУ), the base of tax depreciation. Serialized
    /// as an [`Amount`].
    TaxCost
);

amount_kind!(
    /// The book value of a fixed asset (НП(С)БО 7): the cost less the depreciation of the books.
    /// Written as an [`Amount`].
    BookCost
);

impl WithheldTax {
    /// The part of the withheld tax not yet transferred: `withheld − transferred` (negative if more
    /// was transferred than withheld).
    pub fn unpaid(self, transferred: TransferredTax) -> Amount {
        self.0 - transferred.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_kind_adds_to_itself_and_keeps_the_json_of_an_amount() {
        let a = TaxCost::new("100.10".parse().unwrap());
        let b: TaxCost = "0.90".parse().unwrap();
        assert_eq!((a + b).amount(), "101.00".parse::<Amount>().unwrap());
        assert_eq!([a, b].iter().sum::<TaxCost>(), a + b);
        assert_eq!(serde_json::to_string(&a).unwrap(), r#""100.10""#);
        assert_eq!(format!("{a:?}"), "TaxCost(100.10)");
        assert_eq!(
            std::mem::size_of::<WithheldTax>(),
            std::mem::size_of::<Amount>()
        );
    }
}
