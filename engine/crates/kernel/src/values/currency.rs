//! The currency of an amount, a rate, a document or an entry: the letter code of ISO 4217.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use super::{ValueError, ValueKind, scalar_text};

pub use iso_code::Currency;
pub use iso4217::{IsoNumeric, Withdrawn};

pub mod iso4217;

/// [`Currency`] lives in its own module: only its constructors create it, and the rest of the file
/// must use them (the compiler checks this).
mod iso_code {
    use super::*;

    /// The ISO 4217 letter code of a currency (`UAH`, `USD`, `EUR`): a code from List One of
    /// current currencies or a withdrawn one from List Three ([`iso4217`]), kept in upper case. It
    /// is the code of the `currency` catalog («Літерний код»). The numeric code (`980`) is a field
    /// of that catalog, not part of this value.
    #[must_use]
    #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
    #[repr(transparent)]
    pub struct Currency([u8; 3]);

    impl Currency {
        /// The hryvnia, the currency the books are kept in.
        pub const UAH: Currency = Currency(*b"UAH");
        pub const USD: Currency = Currency(*b"USD");
        pub const EUR: Currency = Currency(*b"EUR");

        /// Parses a letter code from the list, in any case (`usd` → `USD`) and without trimming.
        /// Three Latin letters that are not an ISO 4217 code (`XYZ`) are an error: the list
        /// decides, not the «three Latin letters» pattern. A withdrawn code (HRK) is still a
        /// currency, because documents of its time are kept; [`Currency::in_use_on`] tells whether
        /// it is one on a given date.
        pub fn parse(input: &str) -> Result<Self, ValueError> {
            match <[u8; 3]>::try_from(input.as_bytes()) {
                Ok(b) if b.iter().all(u8::is_ascii_alphabetic) => {
                    let code = Currency(b.map(|c| c.to_ascii_uppercase()));
                    if super::iso4217_numeric(code.as_str()).is_some()
                        || super::withdrawn_of(code.as_str()).is_some()
                    {
                        Ok(code)
                    } else {
                        Err(ValueError::new(
                            ValueKind::Currency,
                            input,
                            format!(
                                "Код валюти «{input}» відсутній у переліку валют ISO 4217 \
                                 (редакція {}), наприклад USD",
                                super::iso4217::PUBLISHED
                            ),
                        ))
                    }
                }
                _ => Err(ValueError::new(
                    ValueKind::Currency,
                    input,
                    format!(
                        "Код валюти «{input}» має складатися з трьох латинських літер (ISO 4217), \
                     наприклад USD"
                    ),
                )),
            }
        }

        /// The ISO 4217 List One currency with this letter code, matched exactly as written: three
        /// upper-case Latin letters from the list (`USD`; not `usd`, not `XYZ`). This is the code
        /// of a new `currency` catalog card.
        pub fn iso(code: &str) -> Option<Self> {
            let bytes = <[u8; 3]>::try_from(code.as_bytes()).ok()?;
            super::iso4217_numeric(code).map(|_| Currency(bytes))
        }

        #[must_use]
        pub fn as_str(&self) -> &str {
            // saturate: the bytes are three ASCII letters by the parsing, never invalid UTF-8
            std::str::from_utf8(&self.0).unwrap_or_default()
        }

        /// Whether this is the hryvnia.
        #[must_use]
        pub fn is_uah(self) -> bool {
            self == Currency::UAH
        }

        /// Whether this is a foreign currency (not the hryvnia).
        #[must_use]
        pub fn is_foreign(self) -> bool {
            !self.is_uah()
        }
    }

    impl fmt::Display for Currency {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str(self.as_str())
        }
    }

    impl fmt::Debug for Currency {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            write!(f, "Currency({})", self.as_str())
        }
    }

    impl FromStr for Currency {
        type Err = ValueError;
        fn from_str(input: &str) -> Result<Self, ValueError> {
            Self::parse(input)
        }
    }

    impl AsRef<str> for Currency {
        fn as_ref(&self) -> &str {
            self.as_str()
        }
    }

    impl Serialize for Currency {
        fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
            serializer.serialize_str(self.as_str())
        }
    }

    impl<'de> Deserialize<'de> for Currency {
        fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
            let text = scalar_text(deserializer, "код валюти ISO 4217 (рядок)")?;
            Self::parse(&text).map_err(serde::de::Error::custom)
        }
    }

    #[cfg(feature = "sql")]
    impl rusqlite::types::ToSql for Currency {
        fn to_sql(&self) -> rusqlite::Result<rusqlite::types::ToSqlOutput<'_>> {
            Ok(rusqlite::types::ToSqlOutput::from(self.as_str()))
        }
    }

    #[cfg(feature = "sql")]
    impl rusqlite::types::FromSql for Currency {
        fn column_result(
            value: rusqlite::types::ValueRef<'_>,
        ) -> rusqlite::types::FromSqlResult<Self> {
            Self::parse(value.as_str()?)
                .map_err(|e| rusqlite::types::FromSqlError::Other(Box::new(e)))
        }
    }

    #[cfg(feature = "schema")]
    impl schemars::JsonSchema for Currency {
        fn schema_name() -> std::borrow::Cow<'static, str> {
            "Currency".into()
        }

        fn schema_id() -> std::borrow::Cow<'static, str> {
            "kernel::Currency".into()
        }

        fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
            schemars::json_schema!({
                "type": "string",
                "title": "Валюта",
                "description": "Літерний код валюти ISO 4217 великими літерами",
                "pattern": "^[A-Z]{3}$",
                "examples": ["UAH", "USD"],
            })
        }
    }
}

/// The letter codes of ISO 4217 List One ([`iso4217`]). A new card of the `currency` catalog must
/// have one of them: the НБУ rates, the ДПС XML and the printed forms know only these.
/// [`Currency::parse`] is more lenient: it also takes any case and the withdrawn codes, so that the
/// data of old databases can still be read.
impl Currency {
    /// The ISO 4217 List One currency with this numeric code (`840` → USD).
    pub fn iso_by_numeric(numeric: IsoNumeric) -> Option<Currency> {
        iso4217::LIST_ONE
            .iter()
            .find(|(_, n)| *n == numeric)
            .and_then(|(alpha, _)| Currency::iso(alpha))
    }

    /// The currency's ISO 4217 List One numeric code (`USD` → `840`); `None` if the code is not in
    /// the list.
    #[must_use]
    pub fn iso_numeric(self) -> Option<IsoNumeric> {
        iso4217_numeric(self.as_str())
    }

    /// Whether the code is in ISO 4217 List One (a current currency, not a withdrawn one).
    #[must_use]
    pub fn is_iso4217(self) -> bool {
        self.iso_numeric().is_some()
    }

    /// The month the currency was withdrawn (List Three); `None` for a current currency.
    #[must_use]
    pub fn withdrawn(self) -> Option<Withdrawn> {
        withdrawn_of(self.as_str())
    }

    /// Whether it is a currency on `date`: a current one always is, and a withdrawn one until the
    /// end of the month of its withdrawal (ISO 4217 List Three). After that month there is no НБУ
    /// rate and no amount in it.
    #[must_use]
    pub fn in_use_on(self, date: chrono::NaiveDate) -> bool {
        use chrono::Datelike;
        match self.withdrawn() {
            None => true,
            Some(w) => (date.year(), date.month()) <= (w.year, w.month),
        }
    }
}

/// The month a List Three letter code was withdrawn.
fn withdrawn_of(code: &str) -> Option<Withdrawn> {
    iso4217::WITHDRAWN
        .iter()
        .find(|(alpha, _, _)| *alpha == code)
        .map(|(_, _, w)| *w)
}

/// The numeric code of a letter code of the list, matched exactly (case-sensitive).
fn iso4217_numeric(code: &str) -> Option<IsoNumeric> {
    iso4217::LIST_ONE
        .iter()
        .find(|(alpha, _)| *alpha == code)
        .map(|(_, numeric)| *numeric)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn letter_codes() {
        assert_eq!(Currency::parse("USD"), Ok(Currency::USD));
        assert_eq!(Currency::parse("eur"), Ok(Currency::EUR));
        assert!(Currency::UAH.is_uah() && Currency::USD.is_foreign());
        assert_eq!(
            Currency::parse("980").unwrap_err().to_string(),
            "Код валюти «980» має складатися з трьох латинських літер (ISO 4217), наприклад USD"
        );
        assert!(Currency::parse(" USD").is_err());
        assert!(Currency::parse("ГРН").is_err());
        assert_eq!(
            serde_json::to_value(Currency::UAH).unwrap(),
            serde_json::json!("UAH")
        );
        assert_eq!(
            serde_json::from_value::<Currency>(serde_json::json!("usd")).unwrap(),
            Currency::USD
        );
        assert_eq!(format!("{:?}", Currency::EUR), "Currency(EUR)");
    }

    // ISO 4217 List One of 17.09.2026 has 178 letter codes, unique and sorted, with 3-digit numeric
    // codes that are also unique
    #[test]
    fn iso_4217_list_one() {
        let list = iso4217::LIST_ONE;
        assert_eq!(list.len(), 178);
        assert!(list.windows(2).all(|w| w[0].0 < w[1].0), "sorted, unique");
        let mut nums: Vec<IsoNumeric> = list.iter().map(|r| r.1).collect();
        nums.sort_unstable();
        nums.dedup();
        assert_eq!(nums.len(), 178, "numeric codes are unique");
        for (alpha, numeric) in list {
            assert!(
                alpha.len() == 3 && alpha.bytes().all(|b| b.is_ascii_uppercase()),
                "{alpha}"
            );
            assert_eq!(
                IsoNumeric::parse(&numeric.to_string()),
                Some(*numeric),
                "{alpha}"
            );
        }
        assert_eq!(
            Currency::UAH
                .iso_numeric()
                .map(|n| n.to_string())
                .as_deref(),
            Some("980")
        );
        assert_eq!(
            Currency::USD
                .iso_numeric()
                .map(|n| n.to_string())
                .as_deref(),
            Some("840")
        );
        assert_eq!(
            Currency::EUR
                .iso_numeric()
                .map(|n| n.to_string())
                .as_deref(),
            Some("978")
        );
        assert_eq!(
            Currency::iso("ALL")
                .and_then(Currency::iso_numeric)
                .map(|n| n.to_string())
                .as_deref(),
            Some("008")
        );
        assert_eq!(Currency::iso("USD"), Some(Currency::USD));
        assert_eq!(Currency::iso("usd"), None);
        assert_eq!(Currency::iso("XYZ"), None);
        assert_eq!(Currency::iso("US"), None);
        // withdrawn: the kuna (2023) and the lev (2026) are in List Three, not List One
        assert_eq!(Currency::iso("HRK"), None);
        assert_eq!(Currency::iso("BGN"), None);
        // Three Latin letters that are no code of the list are no currency.
        assert_eq!(
            Currency::parse("xyz").unwrap_err().to_string(),
            "Код валюти «xyz» відсутній у переліку валют ISO 4217 (редакція 2026-09-17), наприклад USD"
        );
        // A withdrawn code is a currency of its time.
        let kuna = Currency::parse("hrk").unwrap();
        assert!(!kuna.is_iso4217());
        assert_eq!(
            kuna.withdrawn().map(|w| w.to_string()).as_deref(),
            Some("01.2023")
        );
        let day = |y, m, d| chrono::NaiveDate::from_ymd_opt(y, m, d).unwrap();
        assert!(kuna.in_use_on(day(2022, 12, 30)));
        assert!(kuna.in_use_on(day(2023, 1, 31)));
        assert!(!kuna.in_use_on(day(2023, 2, 1)));
        assert!(Currency::USD.in_use_on(day(2026, 12, 18)));
        let numeric = |t: &str| IsoNumeric::parse(t).unwrap();
        assert_eq!(
            Currency::iso_by_numeric(numeric("978")),
            Some(Currency::EUR)
        );
        assert_eq!(Currency::iso_by_numeric(numeric("000")), None);
        // Only three digits, leading zeros included.
        assert_eq!(IsoNumeric::parse("8"), None);
        assert_eq!(IsoNumeric::parse("08a"), None);
        assert_eq!(IsoNumeric::parse("0080"), None);
        assert_eq!(numeric("008").to_string(), "008");
    }

    // List Three since 2000: 60 withdrawn letter codes, unique, sorted, none of them current
    #[test]
    fn iso_4217_list_three() {
        let list = iso4217::WITHDRAWN;
        assert_eq!(list.len(), 60);
        assert!(list.windows(2).all(|w| w[0].0 < w[1].0), "sorted, unique");
        for (alpha, _, w) in list {
            assert!(Currency::iso(alpha).is_none(), "{alpha} is in List One");
            assert!(
                (2000..=2026).contains(&w.year) && (1..=12).contains(&w.month),
                "{alpha}"
            );
        }
        assert_eq!(
            Currency::parse("BGN").unwrap().withdrawn(),
            Some(Withdrawn::month(2026, 1))
        );
    }

    proptest! {
        #[test]
        fn round_trip(i in 0..iso4217::LIST_ONE.len(), lower in any::<bool>()) {
            let code = iso4217::LIST_ONE[i].0;
            let input = if lower { code.to_lowercase() } else { code.to_string() };
            let c = Currency::parse(&input).unwrap();
            prop_assert_eq!(c.to_string(), code);
            prop_assert_eq!(Currency::parse(c.as_str()).unwrap(), c);
        }

        #[test]
        fn three_letters_off_the_list_are_no_currency(code in "[A-Z]{3}") {
            let listed = iso4217::LIST_ONE.iter().any(|r| r.0 == code)
                || iso4217::WITHDRAWN.iter().any(|r| r.0 == code);
            prop_assert_eq!(Currency::parse(&code).is_ok(), listed);
        }
    }
}
