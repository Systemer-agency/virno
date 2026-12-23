//! A value the accountant entered or left empty: [`Entered<T>`]. «Not entered» is not zero: a typed
//! 0 is a value, an empty field is [`Entered::NotEntered`], and nothing in this type turns one into
//! the other (no `unwrap_or_default`, no `From<Entered<T>> for T`). The wizard and «Введення
//! залишків» read their inputs as `Entered<Amount>`, so the server never mistakes an empty field
//! for a typed 0 (otherwise an empty advance would count as zero in `advance × 20/120`).
//!
//! In the API, `null`, a missing key (with `#[serde(default)]`) and a blank string are
//! `NotEntered`; anything else must parse as `T`. `NotEntered` is written as `null`.
//!
//! ```
//! use kernel::{Amount, Entered};
//! let typed: Entered<Amount> = serde_json::from_str("\"0\"").unwrap();
//! let empty: Entered<Amount> = serde_json::from_str("null").unwrap();
//! assert_eq!(typed, Entered::Value(Amount::ZERO));
//! assert_eq!(empty, Entered::NotEntered);
//! assert_ne!(typed, empty);
//! assert_eq!(empty.entered(), None);
//! ```
//!
//! What does not compile (a value from an empty field):
//!
//! ```compile_fail,E0599
//! use kernel::{Amount, Entered};
//! let _: Amount = Entered::<Amount>::NotEntered.unwrap_or_default();
//! ```
//!
//! ```compile_fail,E0277
//! use kernel::{Amount, Entered};
//! let _: Amount = Entered::Value(Amount::ZERO).into();
//! ```

use std::fmt;

use serde::de::{Deserialize, Deserializer, IntoDeserializer};
use serde::{Serialize, Serializer};

/// A value of an input field: entered (zero included) or not entered.
#[must_use]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Entered<T> {
    /// The field is empty: the accountant gave no value.
    NotEntered,
    /// The value as entered (`0` is a value).
    Value(T),
}

impl<T> Default for Entered<T> {
    /// An absent field is not entered (not zero).
    fn default() -> Self {
        Entered::NotEntered
    }
}

impl<T> Entered<T> {
    /// The value, when entered.
    #[must_use]
    pub fn entered(self) -> Option<T> {
        match self {
            Entered::NotEntered => None,
            Entered::Value(v) => Some(v),
        }
    }

    /// The value by reference, when entered.
    #[must_use]
    pub fn value(&self) -> Option<&T> {
        match self {
            Entered::NotEntered => None,
            Entered::Value(v) => Some(v),
        }
    }

    #[must_use]
    pub fn is_entered(&self) -> bool {
        matches!(self, Entered::Value(_))
    }

    pub fn as_ref(&self) -> Entered<&T> {
        match self {
            Entered::NotEntered => Entered::NotEntered,
            Entered::Value(v) => Entered::Value(v),
        }
    }

    /// Converts the entered value; an empty field stays empty.
    pub fn map<U>(self, f: impl FnOnce(T) -> U) -> Entered<U> {
        match self {
            Entered::NotEntered => Entered::NotEntered,
            Entered::Value(v) => Entered::Value(f(v)),
        }
    }
}

/// An optional value of the model is entered when present: `None` is an empty field.
impl<T> From<Option<T>> for Entered<T> {
    fn from(value: Option<T>) -> Self {
        match value {
            None => Entered::NotEntered,
            Some(v) => Entered::Value(v),
        }
    }
}

impl<T> From<Entered<T>> for Option<T> {
    fn from(value: Entered<T>) -> Self {
        value.entered()
    }
}

impl<T: fmt::Display> fmt::Display for Entered<T> {
    /// The value as entered; an empty field is an empty text.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Entered::NotEntered => Ok(()),
            Entered::Value(v) => v.fmt(f),
        }
    }
}

impl<T: Serialize> Serialize for Entered<T> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Entered::NotEntered => serializer.serialize_none(),
            Entered::Value(v) => serializer.serialize_some(v),
        }
    }
}

impl<'de, T: Deserialize<'de>> Deserialize<'de> for Entered<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = serde_json::Value::deserialize(deserializer)?;
        match value {
            serde_json::Value::Null => Ok(Entered::NotEntered),
            serde_json::Value::String(s) if super::is_blank(&s) => Ok(Entered::NotEntered),
            other @ (serde_json::Value::Bool(_)
            | serde_json::Value::Number(_)
            | serde_json::Value::String(_)
            | serde_json::Value::Array(_)
            | serde_json::Value::Object(_)) => T::deserialize(other.into_deserializer())
                .map(Entered::Value)
                .map_err(serde::de::Error::custom),
        }
    }
}

#[cfg(feature = "schema")]
impl<T: schemars::JsonSchema> schemars::JsonSchema for Entered<T> {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        format!("Entered_{}", T::schema_name()).into()
    }

    fn inline_schema() -> bool {
        true
    }

    fn json_schema(generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
        <Option<T> as schemars::JsonSchema>::json_schema(generator)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Amount;

    #[derive(Debug, PartialEq, serde::Deserialize, serde::Serialize)]
    struct Input {
        #[serde(default)]
        advance: Entered<Amount>,
    }

    #[test]
    fn an_empty_field_is_not_a_zero() {
        for json in [
            r#"{}"#,
            r#"{"advance": null}"#,
            r#"{"advance": ""}"#,
            r#"{"advance": " "}"#,
        ] {
            let i: Input = serde_json::from_str(json).unwrap();
            assert_eq!(i.advance, Entered::NotEntered, "{json}");
        }
        for json in [r#"{"advance": "0"}"#, r#"{"advance": 0}"#] {
            let i: Input = serde_json::from_str(json).unwrap();
            assert_eq!(i.advance, Entered::Value(Amount::ZERO), "{json}");
        }
        let i: Input = serde_json::from_str(r#"{"advance": "1 200,50"}"#).unwrap();
        assert_eq!(
            i.advance.entered().map(|a| a.to_string()).as_deref(),
            Some("1200.50")
        );
        assert!(serde_json::from_str::<Input>(r#"{"advance": "abc"}"#).is_err());
    }

    #[test]
    fn written_back_as_given() {
        let empty = serde_json::to_string(&Input {
            advance: Entered::NotEntered,
        })
        .unwrap();
        assert_eq!(empty, r#"{"advance":null}"#);
        let zero = serde_json::to_string(&Input {
            advance: Entered::Value(Amount::ZERO),
        })
        .unwrap();
        assert_eq!(zero, r#"{"advance":"0.00"}"#);
    }

    #[test]
    fn the_size_is_that_of_an_option() {
        assert_eq!(
            std::mem::size_of::<Entered<Amount>>(),
            std::mem::size_of::<Option<Amount>>()
        );
        assert_eq!(
            std::mem::size_of::<Entered<crate::Id>>(),
            std::mem::size_of::<Option<crate::Id>>()
        );
    }
}
