//! Identifiers of units of goods in a row of a tax invoice (пп. «е» п. 201.1 ПКУ as amended by
//! Закон № 5064-IX від 11.11.2026, in force from 01.01.2027): a vehicle's VIN code ([`VinCode`]), a
//! phone's IMEI ([`Imei`]) and the list of units that a row carries ([`UnitCodes`]). A unit
//! ([`CodedUnit`]) has one code or several: a phone with two radio modules has two IMEI, written
//! with «/» between them.
//!
//! A [`VinCode`] or an [`Imei`] can only be valid. A code that matches neither format is not a raw
//! string either: it is [`UnitCode::NonStandard`] with the reason, and a document accepts it only
//! when the accountant confirms it (the law names the code, not its format). Which goods need which
//! code is not a property of the type: it is a dated norm (the list of УКТ ЗЕД codes, `engine`
//! `vat.unit_code_goods`).
//!
//! ```
//! use kernel::values::unit_codes::{Imei, UnitCode, UnitCodes, VinCode};
//! let vin: VinCode = "WVWZZZ1KZ6W612305".parse().unwrap();
//! let imei: Imei = "490154203237518".parse().unwrap();
//! let codes: UnitCodes = "490154203237518, 35-209900-176148-1".parse().unwrap();
//! assert_eq!(codes.len(), 2);
//! assert_eq!(codes.to_string(), "490154203237518, 352099001761481");
//! assert!(matches!(codes.codes().next(), Some(UnitCode::Imei(i)) if *i == imei));
//! // One phone with two IMEI and one with a single IMEI: two units, three codes.
//! let two: UnitCodes = "350000000000014/350000000000022, 350000000000030".parse().unwrap();
//! assert_eq!((two.len(), two.codes().count()), (2, 3));
//! assert_eq!(vin.as_str(), "WVWZZZ1KZ6W612305");
//! ```
//!
//! ```compile_fail
//! let _ = kernel::values::unit_codes::VinCode(*b"WVWZZZ1KZ6W612305"); // private: no unchecked code
//! ```

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use super::{ValueError, ValueKind, scalar_text};

/// Converts the ASCII bytes a parser accepted to text (this never fails for them).
fn ascii(b: &[u8]) -> &str {
    // saturate: ASCII bytes are always valid UTF-8
    std::str::from_utf8(b).unwrap_or_default()
}

/// Whether the byte is a VIN character: a digit or a Latin capital other than I, O and Q (ISO 3779
/// does not use the letters that read as 1 and 0).
fn vin_char(b: u8) -> bool {
    b.is_ascii_digit() || (b.is_ascii_uppercase() && !matches!(b, b'I' | b'O' | b'Q'))
}

/// Whether 15 digits pass the Luhn check: the last digit of an IMEI is the check digit of the
/// first 14 (3GPP TS 23.003, annex B).
fn luhn_ok(digits: &[u8; Imei::LEN]) -> bool {
    let sum: u32 = digits
        .iter()
        .rev()
        .enumerate()
        .map(|(i, d)| {
            let d = u32::from(d - b'0');
            if i % 2 == 1 {
                let x = d * 2;
                if x > 9 { x - 9 } else { x }
            } else {
                d
            }
        })
        .sum();
    sum.is_multiple_of(10)
}

mod vin {
    use super::*;

    /// A vehicle's VIN code: 17 characters, digits and Latin capitals other than I, O, Q (ISO
    /// 3779). The North American VIN check digit (the 9th character) is not part of the format,
    /// since European VINs do not have it.
    #[must_use]
    #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
    #[repr(transparent)]
    pub struct VinCode([u8; VinCode::LEN]);

    impl VinCode {
        /// Number of characters of the code.
        pub const LEN: usize = 17;

        /// The code as text.
        pub fn as_str(&self) -> &str {
            ascii(&self.0)
        }

        /// Parses the code exactly as given (no trimming, no change of case).
        pub fn parse(input: &str) -> Result<Self, ValueError> {
            match <[u8; VinCode::LEN]>::try_from(input.as_bytes()) {
                Ok(bytes) if bytes.iter().all(|b| vin_char(*b)) => Ok(VinCode(bytes)),
                _ => Err(ValueError::new(
                    ValueKind::Vin,
                    input,
                    format!(
                        "VIN-код «{input}» має містити 17 знаків: цифри й латинські великі літери, крім I, O, Q"
                    ),
                )),
            }
        }
    }
}

mod imei {
    use super::*;

    /// The IMEI of a mobile phone: 15 digits, the last of them the Luhn check digit of the
    /// first 14 (3GPP TS 23.003).
    #[must_use]
    #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
    #[repr(transparent)]
    pub struct Imei([u8; Imei::LEN]);

    impl Imei {
        /// Number of digits of the code.
        pub const LEN: usize = 15;

        /// The code as text.
        pub fn as_str(&self) -> &str {
            ascii(&self.0)
        }

        /// Parses the code exactly as given (no trimming, no hyphens).
        pub fn parse(input: &str) -> Result<Self, ValueError> {
            let bytes = match <[u8; Imei::LEN]>::try_from(input.as_bytes()) {
                Ok(b) if b.iter().all(u8::is_ascii_digit) => b,
                _ => {
                    return Err(ValueError::new(
                        ValueKind::Imei,
                        input,
                        format!("IMEI «{input}» має містити 15 цифр"),
                    ));
                }
            };
            if !luhn_ok(&bytes) {
                return Err(ValueError::new(
                    ValueKind::Imei,
                    input,
                    format!(
                        "IMEI «{input}»: остання цифра не збігається з контрольною (алгоритм Луна) — перевірте код"
                    ),
                ));
            }
            Ok(Imei(bytes))
        }
    }
}

pub use imei::Imei;
pub use vin::VinCode;

mod non_standard {
    /// A unit's code in neither VIN nor IMEI format: an old or home-built vehicle, or a phone with
    /// an IMEI outside 3GPP TS 23.003. The law names the code, not its format (пп. «е» п. 201.1
    /// ПКУ), so such a code is kept, explicitly as non-standard and with the reason
    /// ([`NonStandardCode::problem`]); a document accepts it only when the accountant confirms it.
    /// Only [`super::UnitCode::parse`] creates it.
    #[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
    pub struct NonStandardCode {
        code: String,
        problem: String,
    }

    impl NonStandardCode {
        /// The longest code taken: a technical bound of a text field, not a norm.
        pub const MAX_LEN: usize = 32;

        pub(super) fn new(code: String, problem: String) -> Self {
            NonStandardCode { code, problem }
        }

        /// The code as typed (Latin letters in capitals).
        pub fn as_str(&self) -> &str {
            &self.code
        }

        /// Why it is no VIN or IMEI: the text of the failed format.
        pub fn problem(&self) -> &str {
            &self.problem
        }
    }
}

pub use non_standard::NonStandardCode;

/// The identifier of one unit of goods in a row of a tax invoice.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum UnitCode {
    /// A vehicle (товарні позиції 8702–8705 УКТ ЗЕД).
    Vin(VinCode),
    /// A phone (8517 13 00 00, 8517 14 00 00 УКТ ЗЕД).
    Imei(Imei),
    /// A code that matches neither format (see [`NonStandardCode`]).
    NonStandard(NonStandardCode),
}

/// What identifies a unit of goods: the kind of [`UnitCode`] a norm requires.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum UnitCodeKind {
    Vin,
    Imei,
}

impl UnitCodeKind {
    /// The name for the accountant: «VIN-код», «IMEI».
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            UnitCodeKind::Vin => "VIN-код",
            UnitCodeKind::Imei => "IMEI",
        }
    }
}

impl UnitCode {
    /// The code as text.
    pub fn as_str(&self) -> &str {
        match self {
            UnitCode::Vin(v) => v.as_str(),
            UnitCode::Imei(i) => i.as_str(),
            UnitCode::NonStandard(n) => n.as_str(),
        }
    }

    /// Its kind: a VIN or an IMEI; a non-standard code has none (`None`).
    #[must_use]
    pub fn kind(&self) -> Option<UnitCodeKind> {
        match self {
            UnitCode::Vin(_) => Some(UnitCodeKind::Vin),
            UnitCode::Imei(_) => Some(UnitCodeKind::Imei),
            UnitCode::NonStandard(_) => None,
        }
    }

    /// The non-standard code, if it is one.
    #[must_use]
    pub fn non_standard(&self) -> Option<&NonStandardCode> {
        match self {
            UnitCode::NonStandard(n) => Some(n),
            UnitCode::Vin(_) | UnitCode::Imei(_) => None,
        }
    }

    /// Parses one code as the accountant typed it: letter case does not matter, and the hyphens of
    /// an IMEI written in groups (`35-209900-176148-1`) are dropped. 15 digits with a correct Luhn
    /// check digit are an IMEI, and 17 characters without I, O, Q a VIN; any other code is
    /// [`UnitCode::NonStandard`] with the reason. The only error is a code longer than
    /// [`NonStandardCode::MAX_LEN`].
    pub fn parse(input: &str) -> Result<Self, ValueError> {
        let upper: String = input.chars().map(|c| c.to_ascii_uppercase()).collect();
        let token: String = upper.chars().filter(|c| *c != '-').collect();
        let digits = !token.is_empty() && token.bytes().all(|b| b.is_ascii_digit());
        let attempt = if token.len() == VinCode::LEN {
            VinCode::parse(&token).map(UnitCode::Vin)
        } else if digits {
            Imei::parse(&token).map(UnitCode::Imei)
        } else {
            VinCode::parse(&token).map(UnitCode::Vin)
        };
        match attempt {
            Ok(code) => Ok(code),
            Err(_) if upper.chars().count() > NonStandardCode::MAX_LEN => Err(ValueError::new(
                ValueKind::UnitCode,
                input,
                format!(
                    "код одиниці «{input}» довший за {} знаки: VIN-коди, IMEI та інші коди одиниць розділяйте комою",
                    NonStandardCode::MAX_LEN
                ),
            )),
            Err(e) => Ok(UnitCode::NonStandard(NonStandardCode::new(
                upper,
                e.message().to_string(),
            ))),
        }
    }
}

impl fmt::Display for UnitCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl fmt::Display for VinCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl fmt::Debug for VinCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "VinCode({})", self.as_str())
    }
}

impl FromStr for VinCode {
    type Err = ValueError;
    fn from_str(input: &str) -> Result<Self, ValueError> {
        Self::parse(input)
    }
}

impl fmt::Display for Imei {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl fmt::Debug for Imei {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Imei({})", self.as_str())
    }
}

impl FromStr for Imei {
    type Err = ValueError;
    fn from_str(input: &str) -> Result<Self, ValueError> {
        Self::parse(input)
    }
}

/// The error of a code that stands twice.
fn repeated(c: &UnitCode) -> ValueError {
    let text = c.to_string();
    let (kind, label) = match c.kind() {
        Some(UnitCodeKind::Vin) => (ValueKind::Vin, UnitCodeKind::Vin.label()),
        Some(UnitCodeKind::Imei) => (ValueKind::Imei, UnitCodeKind::Imei.label()),
        None => (ValueKind::UnitCode, "Код"),
    };
    ValueError::new(
        kind,
        &text,
        format!("{label} «{text}» повторюється: кожна одиниця товару має власний код"),
    )
}

mod coded_unit {
    use super::*;

    /// The codes of one unit of goods: the VIN code of a vehicle, the one or several IMEI of a
    /// phone. Never empty and without repeats, in the order typed; shown with «/» between them.
    #[derive(Clone, PartialEq, Eq, Hash, Debug)]
    #[repr(transparent)]
    pub struct CodedUnit(Vec<UnitCode>);

    impl CodedUnit {
        /// Reads one unit: codes joined with «/». A code missing beside a «/» is an error.
        pub(super) fn parse(input: &str) -> Result<Self, ValueError> {
            let mut out: Vec<UnitCode> = Vec::new();
            for token in input.split('/') {
                if token.is_empty() {
                    return Err(ValueError::new(
                        ValueKind::UnitCode,
                        input,
                        format!(
                            "«{input}»: знак «/» з'єднує коди однієї одиниці — впишіть код з обох боків знака"
                        ),
                    ));
                }
                let code = UnitCode::parse(token)?;
                if out.contains(&code) {
                    return Err(repeated(&code));
                }
                out.push(code);
            }
            Ok(CodedUnit(out))
        }

        /// The codes of the unit in their order (at least one).
        pub fn codes(&self) -> impl ExactSizeIterator<Item = &UnitCode> {
            self.0.iter()
        }

        /// Whether both name the same unit: a code of one is among the codes of the other. A
        /// document that names a phone by one of its IMEI means the whole phone.
        #[must_use]
        pub fn shares_code(&self, other: &CodedUnit) -> bool {
            self.0.iter().any(|c| other.0.contains(c))
        }
    }

    impl From<UnitCode> for CodedUnit {
        fn from(code: UnitCode) -> Self {
            CodedUnit(vec![code])
        }
    }
}

pub use coded_unit::CodedUnit;

impl fmt::Display for CodedUnit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (i, c) in self.codes().enumerate() {
            if i > 0 {
                f.write_str("/")?;
            }
            f.write_str(c.as_str())?;
        }
        Ok(())
    }
}

/// The units in one row with their codes, no code twice, in the order typed. Stored and shown as
/// one text: «, » between the units and «/» between the codes of one unit. Read from units separated
/// by commas, semicolons, spaces or line breaks; spaces around «/» do not matter.
#[derive(Clone, PartialEq, Eq, Hash, Debug, Default)]
#[repr(transparent)]
pub struct UnitCodes(Vec<CodedUnit>);

impl UnitCodes {
    /// No codes.
    pub const EMPTY: UnitCodes = UnitCodes(Vec::new());

    /// Builds the list from `units`; a code that stands twice (in one unit or in two) is an error.
    pub fn of(units: impl IntoIterator<Item = CodedUnit>) -> Result<Self, ValueError> {
        let mut out = UnitCodes::EMPTY;
        for u in units {
            if let Some(c) = u.codes().find(|c| out.codes().any(|x| x == *c)) {
                return Err(repeated(c));
            }
            out.0.push(u);
        }
        Ok(out)
    }

    /// Builds the list from `units`, each unit once: a unit already in the list by one of its codes
    /// is left out.
    pub fn distinct(units: impl IntoIterator<Item = CodedUnit>) -> Self {
        let mut out = UnitCodes::EMPTY;
        for u in units {
            if !out.names(&u) {
                out.0.push(u);
            }
        }
        out
    }

    /// Reads the text the accountant typed (see the type).
    pub fn parse(input: &str) -> Result<Self, ValueError> {
        // Spaces and line breaks around «/» do not separate units.
        let mut text = String::with_capacity(input.len());
        for (i, part) in input.split('/').enumerate() {
            if i > 0 {
                text.truncate(text.trim_end().len());
                text.push('/');
                text.push_str(part.trim_start());
            } else {
                text.push_str(part);
            }
        }
        let units = text
            .split(|c: char| c == ',' || c == ';' || c.is_whitespace())
            .filter(|t| !t.is_empty())
            .map(CodedUnit::parse)
            .collect::<Result<Vec<_>, _>>()?;
        UnitCodes::of(units)
    }

    /// The number of units.
    #[must_use]
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// The number of units as a quantity of goods: a row of whole units names as many units as its
    /// quantity.
    pub fn units(&self) -> crate::Qty {
        // saturate: a list in memory never has more than `i64::MAX` units
        crate::Qty::from_int(i64::try_from(self.0.len()).unwrap_or(i64::MAX))
    }

    /// No codes.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The units in their order.
    pub fn iter(&self) -> impl ExactSizeIterator<Item = &CodedUnit> {
        self.0.iter()
    }

    /// The codes of all units in their order.
    pub fn codes(&self) -> impl Iterator<Item = &UnitCode> {
        self.0.iter().flat_map(CodedUnit::codes)
    }

    /// Whether the list has the unit `unit` ([`CodedUnit::shares_code`]).
    #[must_use]
    pub fn names(&self, unit: &CodedUnit) -> bool {
        self.0.iter().any(|u| u.shares_code(unit))
    }

    /// The units without those `gone` names: a unit named by one of its codes leaves with all of
    /// them.
    pub fn without(&self, gone: &UnitCodes) -> UnitCodes {
        UnitCodes(self.0.iter().filter(|u| !gone.names(u)).cloned().collect())
    }

    /// The VIN codes or IMEI of a kind other than `kind`. A non-standard code has no kind and is
    /// not among them (see [`UnitCodes::non_standard`]).
    pub fn not_of(&self, kind: UnitCodeKind) -> impl Iterator<Item = &UnitCode> {
        self.codes()
            .filter(move |c| c.kind().is_some_and(|k| k != kind))
    }

    /// The non-standard codes.
    pub fn non_standard(&self) -> impl Iterator<Item = &NonStandardCode> {
        self.codes().filter_map(UnitCode::non_standard)
    }

    /// The kind of the first VIN or IMEI; `None` if there are no codes or only non-standard ones.
    #[must_use]
    pub fn first_kind(&self) -> Option<UnitCodeKind> {
        self.codes().find_map(UnitCode::kind)
    }
}

impl<'a> IntoIterator for &'a UnitCodes {
    type Item = &'a CodedUnit;
    type IntoIter = std::slice::Iter<'a, CodedUnit>;
    fn into_iter(self) -> Self::IntoIter {
        self.0.iter()
    }
}

impl fmt::Display for UnitCodes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (i, u) in self.0.iter().enumerate() {
            if i > 0 {
                f.write_str(", ")?;
            }
            fmt::Display::fmt(u, f)?;
        }
        Ok(())
    }
}

impl FromStr for UnitCodes {
    type Err = ValueError;
    fn from_str(input: &str) -> Result<Self, ValueError> {
        Self::parse(input)
    }
}

impl Serialize for UnitCodes {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for UnitCodes {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = scalar_text(deserializer, "UnitCodes (рядок)")?;
        Self::parse(&text).map_err(serde::de::Error::custom)
    }
}

#[cfg(feature = "schema")]
impl schemars::JsonSchema for UnitCodes {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "UnitCodes".into()
    }

    fn schema_id() -> std::borrow::Cow<'static, str> {
        "kernel::UnitCodes".into()
    }

    fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({
            "type": "string",
            "title": "VIN-коди або IMEI одиниць товару",
            "examples": ["WVWZZZ1KZ6W612305", "490154203237518, 352099001761481", "350000000000014/350000000000022, 350000000000030"],
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_vin_is_17_characters_without_i_o_q() {
        assert_eq!(
            VinCode::parse("WVWZZZ1KZ6W612305").unwrap().as_str(),
            "WVWZZZ1KZ6W612305"
        );
        assert!(VinCode::parse("12345678901234567").is_ok());
        // I, O, Q are not used (ISO 3779)
        for bad in [
            "WVWZZZ1KZ6W61230O",
            "IVWZZZ1KZ6W612305",
            "QVWZZZ1KZ6W612305",
        ] {
            assert_eq!(VinCode::parse(bad).unwrap_err().kind(), ValueKind::Vin);
        }
        // The length, a small letter, a Cyrillic letter.
        assert!(VinCode::parse("WVWZZZ1KZ6W61230").is_err());
        assert!(VinCode::parse("wvwzzz1kz6w612305").is_err());
        assert!(VinCode::parse("WVWZZZ1KZ6W61230А").is_err());
    }

    #[test]
    fn an_imei_is_15_digits_with_the_luhn_check_digit() {
        // 49015420323751 → check digit 8 (3GPP TS 23.003, the example of annex B)
        assert!(Imei::parse("490154203237518").is_ok());
        let e = Imei::parse("490154203237519").unwrap_err();
        assert_eq!(e.kind(), ValueKind::Imei);
        assert!(e.message().contains("алгоритм Луна"), "{e}");
        assert!(Imei::parse("49015420323751").is_err());
        assert!(Imei::parse("49015420323751A").is_err());
    }

    #[test]
    fn the_luhn_check_digit_is_computed_from_the_14_digits() {
        // 35209900176148: the doubled digits from the right 8, 1, 7, 0, 9, 0, 5 → 16→7, 2,
        // 14→5, 0, 18→9, 0, 10→1 = 24; the others 4, 6, 1, 0, 9, 2, 3 = 25; 49 → check digit 1
        assert!(Imei::parse("352099001761481").is_ok());
        assert!(Imei::parse("352099001761489").is_err());
    }

    #[test]
    fn the_list_reads_separators_case_and_hyphens() {
        let codes = UnitCodes::parse(" wvwzzz1kz6w612305 ;\n35-209900-176148-1 ").unwrap();
        assert_eq!(codes.to_string(), "WVWZZZ1KZ6W612305, 352099001761481");
        assert_eq!(
            codes.codes().map(UnitCode::kind).collect::<Vec<_>>(),
            [Some(UnitCodeKind::Vin), Some(UnitCodeKind::Imei)]
        );
        assert!(UnitCodes::parse("").unwrap().is_empty());
        assert_eq!(codes.not_of(UnitCodeKind::Imei).count(), 1);
        assert_eq!(codes.units(), crate::Qty::from_int(2));
    }

    #[test]
    fn a_repeated_code_is_an_error() {
        let e = UnitCodes::parse("490154203237518, 490154203237518").unwrap_err();
        assert!(e.message().contains("повторюється"), "{e}");
    }

    /// «/» joins the codes of one unit: spaces and line breaks around it do not matter, a missing
    /// code beside it and a code that stands twice are errors.
    #[test]
    fn a_slash_joins_the_codes_of_one_unit() {
        let codes = UnitCodes::parse(
            "350000000000014 / 350000000000022; 350000000000030/\n350000000000048\n350000000000055",
        )
        .unwrap();
        assert_eq!(
            codes.to_string(),
            "350000000000014/350000000000022, 350000000000030/350000000000048, 350000000000055"
        );
        assert_eq!(codes.units(), crate::Qty::from_int(3));
        assert_eq!(codes.codes().count(), 5);
        assert_eq!(UnitCodes::parse(&codes.to_string()).unwrap(), codes);
        for bad in [
            "350000000000014/",
            "/350000000000014",
            "350000000000014//350000000000022",
            "350000000000014/, 350000000000022",
        ] {
            let e = UnitCodes::parse(bad).unwrap_err();
            assert!(e.message().contains("знак «/»"), "{bad}: {e}");
        }
        for bad in [
            "350000000000014/350000000000014",
            "350000000000014/350000000000022, 350000000000022",
        ] {
            let e = UnitCodes::parse(bad).unwrap_err();
            assert!(e.message().contains("повторюється"), "{bad}: {e}");
        }
    }

    /// A phone named by one of its IMEI is the whole phone.
    #[test]
    fn a_unit_leaves_the_list_with_all_its_codes() {
        let codes = UnitCodes::parse(
            "350000000000014/350000000000022, 350000000000030/350000000000048, 350000000000055",
        )
        .unwrap();
        let gone = UnitCodes::parse("350000000000048").unwrap();
        assert_eq!(
            codes.without(&gone).to_string(),
            "350000000000014/350000000000022, 350000000000055"
        );
        assert_eq!(
            UnitCodes::distinct(codes.iter().chain(gone.iter()).cloned()),
            codes
        );
    }

    #[test]
    fn a_code_of_neither_format_is_non_standard_with_its_reason() {
        let short = UnitCode::parse("1234567890").unwrap();
        let n = short.non_standard().unwrap();
        assert_eq!(n.as_str(), "1234567890");
        assert!(n.problem().contains("15 цифр"), "{}", n.problem());
        assert_eq!(short.kind(), None);
        // A wrong Luhn digit is a non-standard IMEI, not an error.
        let luhn = UnitCode::parse("490154203237519").unwrap();
        assert!(
            luhn.non_standard()
                .unwrap()
                .problem()
                .contains("алгоритм Луна")
        );
        // An old VIN of 13 characters, small letters taken in capitals.
        let old = UnitCode::parse("xta2106012345").unwrap();
        assert_eq!(old.as_str(), "XTA2106012345");
        assert!(old.non_standard().unwrap().problem().contains("17 знаків"));
        let codes = UnitCodes::parse("XTA2106012345, 490154203237518").unwrap();
        assert_eq!(codes.non_standard().count(), 1);
        assert_eq!(codes.first_kind(), Some(UnitCodeKind::Imei));
        assert_eq!(codes.not_of(UnitCodeKind::Imei).count(), 0);
        // Too long: two codes run together.
        let e = UnitCode::parse("WVWZZZ1KZ6W612305490154203237518X").unwrap_err();
        assert_eq!(e.kind(), ValueKind::UnitCode);
    }

    #[test]
    fn json_is_the_text() {
        let codes = UnitCodes::parse("490154203237518,352099001761481").unwrap();
        let json = serde_json::to_value(&codes).unwrap();
        assert_eq!(json, serde_json::json!("490154203237518, 352099001761481"));
        assert_eq!(serde_json::from_value::<UnitCodes>(json).unwrap(), codes);
    }
}
