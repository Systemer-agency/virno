//! The number of a document in the books, [`DocNumber`]. It is not a comment, not the number of a
//! contract or of the counterparty's document (`incomingNumber`), and not the sequential number of
//! a tax invoice (`serialNumber`, an integer of `HNUM`).
//!
//! The rules are the platform's (`engine/src/platform/document`):
//! * the number is stored trimmed (`doc.number.trim()` before every save); a blank number counts as
//!   none, and the platform assigns the next one (`Option<DocNumber>` with
//!   [`crate::values::blank`]);
//! * the platform's number is the type prefix and six digits: [`DocNumber::sequential`]
//!   (`РН-000015`);
//! * two numbers are the same when their texts are (`number = ?` of the unique index
//!   `pri_core_documents__ix_number_unique`, per organization, type and year);
//! * the serial of a sequence number is the digits after the prefix ([`DocNumber::serial`], the
//!   invariant of continuous numbering), and by default the trailing digits
//!   ([`DocNumber::trailing_serial`]) are the sequential number of a tax invoice (`mod-vat`
//!   `numbering::digits_of`).
//!
//! Lists are ordered by the platform (`ukey(number)`, Ukrainian letter order), so the type does not
//! implement `Ord`.
//!
//! In JSON it is the text (`"РН-000015"`); a JSON number is read as its digits (`Fields::get_str`).
//!
//! ```
//! use kernel::DocNumber;
//! let n = DocNumber::sequential("РН-", 15);
//! assert_eq!(n.as_str(), "РН-000015");
//! assert_eq!(n.serial("РН-"), Some(15));
//! assert_eq!(" РН-000015 ".parse::<DocNumber>().unwrap(), n);
//! ```
//!
//! Not every text is a number:
//!
//! ```compile_fail,E0308
//! use kernel::DocNumber;
//! let comment = String::from("оплата за договором");
//! let _: DocNumber = comment;
//! ```

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use super::{ValueError, ValueKind, scalar_text};

pub use number::DocNumber;

/// [`DocNumber`] lives in its own module: only its constructors create it, and the rest of the file
/// must use them (the compiler checks this).
mod number {
    use super::*;

    /// A document number: trimmed and not blank.
    #[must_use]
    #[derive(Clone, PartialEq, Eq, Hash)]
    #[repr(transparent)]
    pub struct DocNumber(String);

    impl DocNumber {
        /// The number a sequence gives: the type prefix and six digits (`РН-000015`; a serial above
        /// 999 999 keeps all its digits). It matches the platform's numbering,
        /// `format!("{prefix}{n:06}")`.
        pub fn sequential(prefix: &str, serial: u64) -> Self {
            DocNumber(format!("{prefix}{serial:06}").trim().to_string())
        }

        /// Trims and parses a number; blank text is an error (read an optional number with
        /// [`crate::values::parse_opt`] or [`crate::values::blank`]).
        pub fn parse(input: &str) -> Result<Self, ValueError> {
            let text = input.trim();
            if text.is_empty() {
                return Err(ValueError::new(
                    ValueKind::DocNumber,
                    input,
                    "Не заповнено номер документа",
                ));
            }
            Ok(DocNumber(text.to_string()))
        }

        #[must_use]
        pub fn as_str(&self) -> &str {
            &self.0
        }

        #[must_use]
        pub fn into_string(self) -> String {
            self.0
        }

        /// The serial of a number in the sequence with `prefix`: the digits right after the prefix
        /// (`ПКО-000007` → 7). `None` if the number is not from that sequence (another prefix,
        /// letters after it) or the serial is not positive.
        #[must_use]
        pub fn serial(&self, prefix: &str) -> Option<i64> {
            let digits = self.0.strip_prefix(prefix)?;
            if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            // saturate: a number without digits has no serial (`None` of the API)
            digits.parse().ok().filter(|n| *n > 0)
        }

        /// The trailing digits of the number (`ПН-000015` → 15, `15/1` → 1); `None` without
        /// trailing digits.
        pub fn trailing_serial(&self) -> Option<i64> {
            let digits = self.0.len() - self.0.bytes().rev().take_while(u8::is_ascii_digit).count();
            // The trailing bytes are ASCII digits, so `digits` is a boundary of a character
            // saturate: a number without digits has no serial (`None` of the API).
            self.0.get(digits..)?.parse().ok()
        }
    }

    impl fmt::Display for DocNumber {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str(&self.0)
        }
    }

    impl fmt::Debug for DocNumber {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            write!(f, "DocNumber({})", self.0)
        }
    }

    impl FromStr for DocNumber {
        type Err = ValueError;
        fn from_str(input: &str) -> Result<Self, ValueError> {
            Self::parse(input)
        }
    }

    impl AsRef<str> for DocNumber {
        fn as_ref(&self) -> &str {
            &self.0
        }
    }

    impl Serialize for DocNumber {
        fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
            serializer.serialize_str(&self.0)
        }
    }

    impl<'de> Deserialize<'de> for DocNumber {
        fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
            let text = scalar_text(deserializer, "номер документа (рядок)")?;
            Self::parse(&text).map_err(serde::de::Error::custom)
        }
    }

    #[cfg(feature = "sql")]
    impl rusqlite::types::ToSql for DocNumber {
        fn to_sql(&self) -> rusqlite::Result<rusqlite::types::ToSqlOutput<'_>> {
            Ok(rusqlite::types::ToSqlOutput::from(self.0.as_str()))
        }
    }

    #[cfg(feature = "sql")]
    impl rusqlite::types::FromSql for DocNumber {
        fn column_result(
            value: rusqlite::types::ValueRef<'_>,
        ) -> rusqlite::types::FromSqlResult<Self> {
            Self::parse(value.as_str()?)
                .map_err(|e| rusqlite::types::FromSqlError::Other(Box::new(e)))
        }
    }

    #[cfg(feature = "schema")]
    impl schemars::JsonSchema for DocNumber {
        fn schema_name() -> std::borrow::Cow<'static, str> {
            "DocNumber".into()
        }

        fn schema_id() -> std::borrow::Cow<'static, str> {
            "kernel::DocNumber".into()
        }

        fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
            schemars::json_schema!({
                "type": "string",
                "title": "Номер документа",
                "minLength": 1,
                "examples": ["РН-000015"],
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use serde_json::json;

    #[test]
    fn sequential_numbers() {
        assert_eq!(DocNumber::sequential("РН-", 1).as_str(), "РН-000001");
        assert_eq!(
            DocNumber::sequential("РН-", 1_234_567).as_str(),
            "РН-1234567"
        );
        assert_eq!(DocNumber::sequential("", 42).as_str(), "000042");
        let n = DocNumber::sequential("ПКО-", 7);
        assert_eq!(n.serial("ПКО-"), Some(7));
        assert_eq!(n.serial("ВКО-"), None);
        assert_eq!(n.trailing_serial(), Some(7));
    }

    #[test]
    fn serials_as_the_numbering_reads_them() {
        let n = |s: &str| DocNumber::parse(s).unwrap();
        // The invariant of continuous numbering: digits right after the prefix, positive.
        assert_eq!(n("РН-000000").serial("РН-"), None);
        assert_eq!(n("РН-12а").serial("РН-"), None);
        assert_eq!(n("РН-").serial("РН-"), None);
        assert_eq!(n("РН-0012").serial("РН-"), Some(12));
        // The trailing digits of `mod-vat` (`digits_of`).
        assert_eq!(n("ПН-000015").trailing_serial(), Some(15));
        assert_eq!(n("15/1").trailing_serial(), Some(1));
        assert_eq!(n("ПН").trailing_serial(), None);
        assert_eq!(n("№ 99999999999999999999").trailing_serial(), None);
    }

    #[test]
    fn parsing_and_json() {
        assert_eq!(DocNumber::parse("  15 ").unwrap().as_str(), "15");
        let err = DocNumber::parse("  ").unwrap_err();
        assert_eq!(err.kind(), ValueKind::DocNumber);
        assert_eq!(err.to_string(), "Не заповнено номер документа");
        let n = DocNumber::parse("РН-000015").unwrap();
        assert_eq!(serde_json::to_value(&n).unwrap(), json!("РН-000015"));
        assert_eq!(
            serde_json::from_value::<DocNumber>(json!("РН-000015")).unwrap(),
            n
        );
        assert_eq!(
            serde_json::from_value::<DocNumber>(json!(15))
                .unwrap()
                .as_str(),
            "15"
        );
        assert!(serde_json::from_value::<DocNumber>(json!(null)).is_err());
        assert_ne!(
            DocNumber::parse("рн-1").unwrap(),
            DocNumber::parse("РН-1").unwrap()
        );
    }

    proptest! {
        #[test]
        fn trimmed_text_round_trip(text in "\\PC{0,20}") {
            match DocNumber::parse(&text) {
                Ok(n) => {
                    prop_assert_eq!(n.as_str(), text.trim());
                    prop_assert_eq!(n.to_string().parse::<DocNumber>().unwrap(), n.clone());
                    let json = serde_json::to_value(&n).unwrap();
                    prop_assert_eq!(serde_json::from_value::<DocNumber>(json).unwrap(), n);
                }
                Err(_) => prop_assert!(text.trim().is_empty()),
            }
        }

        #[test]
        fn a_sequential_number_has_its_serial(serial in 1u64..10_000_000) {
            let n = DocNumber::sequential("РН-", serial);
            prop_assert_eq!(n.serial("РН-"), Some(serial as i64));
            prop_assert_eq!(n.trailing_serial(), Some(serial as i64));
        }
    }
}
