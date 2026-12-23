//! A value from the previous year together with where it came from: [`Sourced<T>`]. A comparative,
//! a previous-year base or a value for the enterprise category is read from the books, taken from
//! the comparatives of a filed statement or entered by hand. A value without a source does not
//! exist: there is no `Sourced` of a bare value, so «the previous year is 0» cannot slip in where
//! the books do not reach back to that year.
//!
//! Every place that makes a value names its source ([`Sourced::from_ledger`],
//! [`Sourced::from_comparatives`], [`Sourced::entered`]); the fields are private, so these
//! constructors are the only way in.
//!
//! ```
//! use kernel::{Amount, PriorYearSource, Sourced};
//! let revenue = Sourced::from_comparatives(Amount::new(120_500.into()));
//! assert_eq!(revenue.source(), PriorYearSource::Comparatives);
//! assert_eq!(*revenue.value(), Amount::new(120_500.into()));
//! ```
//!
//! What does not compile (a value with a source picked by the caller outside the constructors, and
//! a value without one):
//!
//! ```compile_fail,E0451
//! use kernel::{Amount, PriorYearSource, Sourced};
//! let _ = Sourced { value: Amount::ZERO, source: PriorYearSource::Ledger };
//! ```
//!
//! ```compile_fail,E0599
//! use kernel::{Amount, Sourced};
//! let _ = Sourced::<Amount>::default(); // «the previous year is 0» with no source
//! ```

use serde::{Deserialize, Serialize};

/// Where a previous-year value came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum PriorYearSource {
    /// Computed from the books of that year (the accounting covers it).
    Ledger,
    /// The comparatives of a filed statement (the books start later: «Порівняльні показники»).
    Comparatives,
    /// Entered by the accountant for this figure.
    Entered,
}

/// A previous-year value and its source.
#[must_use]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Sourced<T> {
    value: T,
    source: PriorYearSource,
}

impl<T> Sourced<T> {
    /// A value computed from the previous year's books.
    pub fn from_ledger(value: T) -> Self {
        Sourced {
            value,
            source: PriorYearSource::Ledger,
        }
    }

    /// A value taken from the comparatives of a filed statement.
    pub fn from_comparatives(value: T) -> Self {
        Sourced {
            value,
            source: PriorYearSource::Comparatives,
        }
    }

    /// A value the accountant entered.
    pub fn entered(value: T) -> Self {
        Sourced {
            value,
            source: PriorYearSource::Entered,
        }
    }

    #[must_use]
    pub fn value(&self) -> &T {
        &self.value
    }

    #[must_use]
    pub fn into_value(self) -> T {
        self.value
    }

    #[must_use]
    pub fn source(&self) -> PriorYearSource {
        self.source
    }

    /// Converts the value; the source stays.
    pub fn map<U>(self, f: impl FnOnce(T) -> U) -> Sourced<U> {
        Sourced {
            value: f(self.value),
            source: self.source,
        }
    }

    pub fn as_ref(&self) -> Sourced<&T> {
        Sourced {
            value: &self.value,
            source: self.source,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Amount;

    #[test]
    fn the_source_travels_with_the_figure() {
        let a = Sourced::from_ledger(Amount::new(10.into()));
        let doubled = a.map(|v| v + v);
        assert_eq!(doubled.source(), PriorYearSource::Ledger);
        assert_eq!(doubled.into_value(), Amount::new(20.into()));
        assert_eq!(Sourced::entered(1).source(), PriorYearSource::Entered);
    }

    #[test]
    fn json_names_the_source() {
        let json = serde_json::to_string(&Sourced::from_comparatives(Amount::ZERO)).unwrap();
        assert_eq!(json, r#"{"value":"0.00","source":"COMPARATIVES"}"#);
        let back: Sourced<Amount> = serde_json::from_str(&json).unwrap();
        assert_eq!(back.source(), PriorYearSource::Comparatives);
        assert!(serde_json::from_str::<Sourced<Amount>>(r#"{"value":"1.00"}"#).is_err());
    }
}
