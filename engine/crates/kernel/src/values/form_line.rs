//! The code of a line of a particular form (the VAT return, the profit tax return, the balance
//! sheet, a statistical form): [`FormLine<F>`]. The form is a type ([`Form`], a marker declared by
//! the module that owns the form), so a line of one form cannot be put into another and the codes
//! of two forms cannot be compared: `code` no longer means different things in different places.
//!
//! The text is the code as the form prints it: `1.1`, `10.1`, `2.1`, `18` (ПДВ), `01`, `05`,
//! `03 РІ`, `06.1 КІК`, `РІ 1.2.1 АМ` (податок на прибуток), `1000`, `2000` (фінансова звітність).
//! The general rule ([`is_line_code`]) allows 1–32 characters: letters, digits, `.`, `-`, `/` and
//! single spaces between them. A form that lists its lines ([`Form::LINES`]) accepts only those.
//!
//! In JSON the code is a string (`"1.1"`); reading also accepts a JSON number as its digits, like
//! `Fields::get_str` (`5` → `"5"`, so a lost leading zero of `05` is rejected by a form that lists
//! its lines, as it fails the lookup). Codes are ordered as texts, like the keys of a
//! `BTreeMap<String, _>`.
//!
//! ```
//! use kernel::{Form, FormLine};
//! struct VatReturn;
//! impl Form for VatReturn {
//!     const CODE: &'static str = "J0200125";
//!     const LABEL: &'static str = "Декларація з ПДВ";
//!     const LINES: Option<&'static [&'static str]> = Some(&["1.1", "1.2", "10.1"]);
//! }
//! const L1_1: FormLine<VatReturn> = FormLine::of("1.1"); // checked when compiled
//! let parsed: FormLine<VatReturn> = "1.1".parse().unwrap();
//! assert_eq!(parsed, L1_1);
//! assert!("10.5".parse::<FormLine<VatReturn>>().is_err());
//! ```
//!
//! A line of one form is not a line of another:
//!
//! ```compile_fail,E0308
//! use kernel::{Form, FormLine};
//! struct VatReturn;
//! impl Form for VatReturn { const CODE: &'static str = "J0200125"; const LABEL: &'static str = "ПДВ"; }
//! struct ProfitTax;
//! impl Form for ProfitTax { const CODE: &'static str = "J0100125"; const LABEL: &'static str = "Прибуток"; }
//! let vat: FormLine<VatReturn> = FormLine::of("01");
//! let profit: FormLine<ProfitTax> = FormLine::of("01");
//! let _ = vat == profit;
//! ```
//!
//! ```compile_fail,E0308
//! use kernel::{Form, FormLine};
//! struct VatReturn;
//! impl Form for VatReturn { const CODE: &'static str = "J0200125"; const LABEL: &'static str = "ПДВ"; }
//! struct ProfitTax;
//! impl Form for ProfitTax { const CODE: &'static str = "J0100125"; const LABEL: &'static str = "Прибуток"; }
//! let mut lines: std::collections::BTreeMap<FormLine<VatReturn>, i32> = Default::default();
//! lines.insert(FormLine::<ProfitTax>::of("01"), 1);
//! ```
//!
//! A line that the form does not have does not compile:
//!
//! ```compile_fail,E0080
//! use kernel::{Form, FormLine};
//! struct VatReturn;
//! impl Form for VatReturn {
//!     const CODE: &'static str = "J0200125";
//!     const LABEL: &'static str = "ПДВ";
//!     const LINES: Option<&'static [&'static str]> = Some(&["1.1"]);
//! }
//! const L: FormLine<VatReturn> = FormLine::of("10.5");
//! ```

use std::borrow::Cow;
use std::cmp::Ordering;
use std::fmt;
use std::hash::{Hash, Hasher};
use std::marker::PhantomData;
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use super::{ValueError, ValueKind, scalar_text};

/// A form whose lines have codes; a marker type declared by the module that owns the form.
pub trait Form: 'static {
    /// The form code (`J0200125`, `vat_return`, `1-ПВ`), for messages and keys.
    const CODE: &'static str;
    /// The name of the form for the accountant («Декларація з ПДВ»).
    const LABEL: &'static str;
    /// The form's lines, if it has a fixed list. `None` accepts any code that follows the general
    /// rule ([`is_line_code`]), for forms whose lines come from data (the analytics lines of the
    /// profit tax return: «АМ 1.1»).
    const LINES: Option<&'static [&'static str]> = None;
    /// The official form prints line numbers without the code's leading zero («1» for the line «01»
    /// of J0103509). The code remains the line's key (data, API, the XSD tag `R001G3`), and the
    /// accountant sees [`FormLine::printed`].
    const PRINTED_WITHOUT_LEADING_ZERO: bool = false;
}

/// The longest code of a line.
pub const MAX_LINE_CODE: usize = 32;

/// The general rule for a line code: 1–[`MAX_LINE_CODE`] characters (letters, digits, `.`, `-`, `/`
/// and single spaces between them), with no space at either end.
#[must_use]
pub fn is_line_code(code: &str) -> bool {
    bytes_ok(code.as_bytes()) && code.chars().all(|c| c.is_ascii() || c.is_alphabetic())
}

/// The rule on the bytes (a byte above 0x7F is a part of a letter; [`is_line_code`] checks
/// the letters): what [`FormLine::of`] checks when compiled.
const fn bytes_ok(b: &[u8]) -> bool {
    if b.is_empty() || b.len() > MAX_LINE_CODE * 4 || b[0] == b' ' || b[b.len() - 1] == b' ' {
        return false;
    }
    let mut chars = 0;
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        let ok = c.is_ascii_alphanumeric()
            || c == b'.'
            || c == b'-'
            || c == b'/'
            || (c == b' ' && b[i - 1] != b' ')
            || c >= 0x80;
        if !ok {
            return false;
        }
        // A UTF-8 continuation byte is not a separate character.
        if c & 0xC0 != 0x80 {
            chars += 1;
        }
        i += 1;
    }
    chars <= MAX_LINE_CODE
}

const fn same(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut i = 0;
    while i < a.len() {
        if a[i] != b[i] {
            return false;
        }
        i += 1;
    }
    true
}

/// Whether the form `F` has the line `code` (an open form has every code the rule allows).
const fn listed<F: Form>(code: &str) -> bool {
    let Some(lines) = F::LINES else {
        return true;
    };
    let mut i = 0;
    while i < lines.len() {
        if same(lines[i].as_bytes(), code.as_bytes()) {
            return true;
        }
        i += 1;
    }
    false
}

pub use line::FormLine;

/// [`FormLine`] lives in its own module: only its constructors create it, and the rest of the file
/// must use them (the compiler checks this).
mod line {
    use super::*;

    /// A line code of the form `F`.
    #[must_use]
    pub struct FormLine<F: Form> {
        code: Cow<'static, str>,
        form: PhantomData<fn() -> F>,
    }

    impl<F: Form> FormLine<F> {
        /// Makes the line with this code. In a `const` it is checked at compile time (a code that
        /// breaks the rule or a line the form does not list is a compile error); at run time a
        /// wrong code panics, so use [`FormLine::parse`] for codes that come from data.
        pub const fn of(code: &'static str) -> Self {
            assert!(
                bytes_ok(code.as_bytes()),
                "the code of a line is out of the rule"
            );
            assert!(listed::<F>(code), "the form has no such line");
            FormLine {
                code: Cow::Borrowed(code),
                form: PhantomData,
            }
        }

        /// Parses a code exactly (no trimming).
        pub fn parse(code: &str) -> Result<Self, ValueError> {
            if !is_line_code(code) {
                return Err(ValueError::new(
                    ValueKind::FormLine,
                    code,
                    format!(
                        "Некоректний код рядка «{code}» форми «{}»: очікуються цифри, літери й \
                     крапки, наприклад 1.1",
                        F::LABEL
                    ),
                ));
            }
            if !listed::<F>(code) {
                return Err(ValueError::new(
                    ValueKind::FormLine,
                    code,
                    format!("Форма «{}» не має рядка «{code}»", F::LABEL),
                ));
            }
            // A listed line keeps the text of the list: no allocation.
            let code = match F::LINES.and_then(|lines| lines.iter().find(|l| **l == code)) {
                Some(listed) => Cow::Borrowed(*listed),
                None => Cow::Owned(code.to_string()),
            };
            Ok(FormLine {
                code,
                form: PhantomData,
            })
        }

        /// Whether the code is the list's constant (borrowed, not copied). Used by tests.
        #[cfg(test)]
        pub(super) fn is_borrowed(&self) -> bool {
            matches!(self.code, Cow::Borrowed(_))
        }

        #[must_use]
        pub fn as_str(&self) -> &str {
            &self.code
        }

        /// The line number as the official form prints it ([`Form::PRINTED_WITHOUT_LEADING_ZERO`]).
        /// Screens, print forms and messages for the accountant show it; the code
        /// ([`FormLine::as_str`]) stays the key.
        #[must_use]
        pub fn printed(&self) -> &str {
            let code: &str = &self.code;
            match code.strip_prefix('0') {
                Some(rest) if F::PRINTED_WITHOUT_LEADING_ZERO && !rest.is_empty() => rest,
                Some(_) | None => code,
            }
        }

        /// The code of the form ([`Form::CODE`]).
        #[must_use]
        pub fn form_code(&self) -> &'static str {
            F::CODE
        }
    }

    impl<F: Form> Clone for FormLine<F> {
        fn clone(&self) -> Self {
            FormLine {
                code: self.code.clone(),
                form: PhantomData,
            }
        }
    }

    impl<F: Form> PartialEq for FormLine<F> {
        fn eq(&self, other: &Self) -> bool {
            self.code == other.code
        }
    }

    impl<F: Form> Eq for FormLine<F> {}

    impl<F: Form> PartialOrd for FormLine<F> {
        fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
            Some(self.cmp(other))
        }
    }

    impl<F: Form> Ord for FormLine<F> {
        /// Orders as texts, the same order as in maps of lines keyed by string.
        fn cmp(&self, other: &Self) -> Ordering {
            self.code.cmp(&other.code)
        }
    }

    impl<F: Form> Hash for FormLine<F> {
        fn hash<H: Hasher>(&self, state: &mut H) {
            self.code.hash(state);
        }
    }

    impl<F: Form> fmt::Display for FormLine<F> {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str(&self.code)
        }
    }

    impl<F: Form> fmt::Debug for FormLine<F> {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            write!(f, "FormLine({} {})", F::CODE, self.code)
        }
    }

    impl<F: Form> FromStr for FormLine<F> {
        type Err = ValueError;
        fn from_str(code: &str) -> Result<Self, ValueError> {
            Self::parse(code)
        }
    }

    impl<F: Form> Serialize for FormLine<F> {
        fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
            serializer.serialize_str(&self.code)
        }
    }

    impl<'de, F: Form> Deserialize<'de> for FormLine<F> {
        fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
            let text = scalar_text(deserializer, "код рядка форми (рядок)")?;
            Self::parse(&text).map_err(serde::de::Error::custom)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use serde_json::json;
    use std::collections::BTreeMap;

    struct Vat;
    impl Form for Vat {
        const CODE: &'static str = "J0200125";
        const LABEL: &'static str = "Декларація з ПДВ";
        const LINES: Option<&'static [&'static str]> =
            Some(&["1.1", "1.2", "2.1", "5", "10.1", "18", "19.1"]);
    }

    struct Profit;
    impl Form for Profit {
        const CODE: &'static str = "J0100125";
        const LABEL: &'static str = "Декларація з податку на прибуток";
    }

    const L1_1: FormLine<Vat> = FormLine::of("1.1");

    /// A form that prints «1» for the line «01» (J0103509).
    struct Legal;
    impl Form for Legal {
        const CODE: &'static str = "J0103509";
        const LABEL: &'static str = "Декларація ЄП юрособи";
        const LINES: Option<&'static [&'static str]> = Some(&["01", "10", "0"]);
        const PRINTED_WITHOUT_LEADING_ZERO: bool = true;
    }

    #[test]
    fn a_line_is_printed_as_the_blank_prints_it_and_keeps_its_code() {
        let one: FormLine<Legal> = FormLine::of("01");
        assert_eq!(one.as_str(), "01");
        assert_eq!(one.printed(), "1");
        assert_eq!(FormLine::<Legal>::of("10").printed(), "10");
        assert_eq!(FormLine::<Legal>::of("0").printed(), "0");
        // A form that keeps the zero (F0103309) prints the code.
        assert_eq!(L1_1.printed(), "1.1");
    }

    #[test]
    fn codes_of_the_forms() {
        for code in [
            "1.1",
            "10.1",
            "01",
            "05",
            "03 РІ",
            "06.1 КІК",
            "РІ 1.2.1 АМ",
            "АМ 1.1",
            "1000",
            "2.1",
            "4.1.1",
            "Д1-2",
        ] {
            assert!(is_line_code(code), "{code}");
            assert_eq!(FormLine::<Profit>::parse(code).unwrap().as_str(), code);
        }
        for bad in [
            "",
            " 1.1",
            "1.1 ",
            "1  1",
            "1\t1",
            "1,1",
            "a\u{a0}b",
            "р😀",
            "123456789012345678901234567890123",
        ] {
            assert!(!is_line_code(bad), "{bad:?}");
            let err = FormLine::<Profit>::parse(bad).unwrap_err();
            assert_eq!(err.kind(), ValueKind::FormLine);
        }
        assert_eq!(
            FormLine::<Profit>::parse("1,1").unwrap_err().to_string(),
            "Некоректний код рядка «1,1» форми «Декларація з податку на прибуток»: очікуються \
             цифри, літери й крапки, наприклад 1.1"
        );
        assert!(is_line_code(&"Ї".repeat(32)) && !is_line_code(&"Ї".repeat(33)));
    }

    #[test]
    fn a_listed_form_takes_its_lines() {
        let l: FormLine<Vat> = "10.1".parse().unwrap();
        assert_eq!(l.to_string(), "10.1");
        assert_eq!(l.form_code(), "J0200125");
        assert_eq!(format!("{l:?}"), "FormLine(J0200125 10.1)");
        assert!(l.is_borrowed());
        assert_eq!(
            "10.5".parse::<FormLine<Vat>>().unwrap_err().to_string(),
            "Форма «Декларація з ПДВ» не має рядка «10.5»"
        );
        assert_eq!(FormLine::<Vat>::parse("1.1").unwrap(), L1_1);
        assert!(!FormLine::<Profit>::parse("01").unwrap().is_borrowed());
    }

    #[test]
    fn json_and_maps() {
        assert_eq!(serde_json::to_value(L1_1.clone()).unwrap(), json!("1.1"));
        assert_eq!(
            serde_json::from_value::<FormLine<Vat>>(json!("1.1")).unwrap(),
            L1_1
        );
        // A number is read as its digits: `5` is the line 5, the lost zero of `05` is not.
        assert_eq!(
            serde_json::from_value::<FormLine<Vat>>(json!(5)).unwrap(),
            FormLine::of("5")
        );
        assert!(serde_json::from_value::<FormLine<Vat>>(json!(1.5)).is_err());
        let mut sums: BTreeMap<FormLine<Vat>, i32> = BTreeMap::new();
        for code in ["10.1", "2.1", "1.1"] {
            sums.insert(code.parse().unwrap(), 1);
        }
        let keys: Vec<&str> = sums.keys().map(FormLine::as_str).collect();
        // Ordered as texts, like `BTreeMap<String, _>` keys.
        assert_eq!(keys, ["1.1", "10.1", "2.1"]);
        assert_eq!(
            serde_json::to_string(&sums).unwrap(),
            r#"{"1.1":1,"10.1":1,"2.1":1}"#
        );
    }

    proptest! {
        #[test]
        fn the_const_rule_is_the_rule(code in "\\PC{0,40}") {
            // What compiles is what parses, but for the letters of the non-ASCII bytes.
            if is_line_code(&code) {
                prop_assert!(bytes_ok(code.as_bytes()));
            }
            if bytes_ok(code.as_bytes()) && code.is_ascii() {
                prop_assert!(is_line_code(&code));
            }
        }

        #[test]
        fn text_round_trip(code in "[0-9А-ЯІЇЄ]{1,3}(\\.[0-9]{1,2}){0,3}( [А-ЯІ]{2})?") {
            let l = FormLine::<Profit>::parse(&code).unwrap();
            let json = serde_json::to_value(&l).unwrap();
            prop_assert_eq!(serde_json::from_value::<FormLine<Profit>>(json).unwrap(), l.clone());
            prop_assert_eq!(l.to_string(), code);
        }
    }
}
