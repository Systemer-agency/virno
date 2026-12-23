//! [`Valid`]: the typed output of a service's rules in typed (`livr::schema!`) inputs.

use std::fmt;
use std::ops::Deref;
use std::str::FromStr;

use livr::{ConvertError, FromLivr, FromLivrRef, Value};
use serde::{Serialize, Serializer};

/// A value that a service's LIVR rule has checked, parsed into the service's type: `Valid<Id>`,
/// `Valid<Date>`, `Valid<Decimal>`, … (`#[rule(even = …, output = Valid<u64>)]` of
/// `livr::schema!`).
///
/// The rules output canonical strings (`"12.50"`, `"2026-03-01"`), and `Valid` parses them. It
/// dereferences to the value, so `&input.id` passes where `&Id` is expected and `*input.id` copies
/// the `Id`; [`Valid::into_inner`] takes the value out. It serializes as the value. Only the `livr`
/// conversion makes one, so a `Valid` always holds a value that its rule accepted.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Valid<T>(T);

impl<T> Valid<T> {
    pub fn into_inner(self) -> T {
        self.0
    }
}

impl<T> Deref for Valid<T> {
    type Target = T;

    fn deref(&self) -> &T {
        &self.0
    }
}

impl<T: fmt::Debug> fmt::Debug for Valid<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

impl<T: fmt::Display> fmt::Display for Valid<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

impl<T: Serialize> Serialize for Valid<T> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.serialize(serializer)
    }
}

impl<T: FromStr> FromLivrRef for Valid<T> {
    fn from_livr_ref(value: &Value) -> Result<Self, ConvertError> {
        // The rule wrote the canonical string the type parses: a failure is a defect of the rule,
        // which `livr` reports as a conversion error.
        let Some(text) = value.as_str() else {
            return Err(ConvertError::new("string"));
        };
        text.parse()
            .map(Valid)
            .map_err(|_| ConvertError::new("string"))
    }
}

impl<T: FromStr> FromLivr for Valid<T> {
    fn from_livr(value: Value) -> Result<Self, ConvertError> {
        Self::from_livr_ref(&value)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]

    use super::*;
    use serde_json::json;
    use std::net::Ipv4Addr;

    #[test]
    fn parses_canonical_strings_and_serializes_the_value() {
        let n = Valid::<u32>::from_livr(json!("12")).unwrap();
        assert_eq!(*n, 12);
        assert_eq!(serde_json::to_value(n).unwrap(), json!(12));
        assert!(Valid::<u32>::from_livr_ref(&json!(5)).is_err());
        assert!(Valid::<u32>::from_livr_ref(&json!("x")).is_err());
        let ip = Valid::<Ipv4Addr>::from_livr(json!("10.0.0.1")).unwrap();
        assert_eq!(ip.into_inner(), Ipv4Addr::new(10, 0, 0, 1));
        assert_eq!(format!("{ip:?}"), "10.0.0.1");
        assert_eq!(ip.to_string(), "10.0.0.1");
    }
}
