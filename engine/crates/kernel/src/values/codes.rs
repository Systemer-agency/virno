//! Codes as value objects: a code that exists only in a valid format.
//!
//! The formats and error texts are the ones the engine checks today:
//!
//! | Type | Format | Error text |
//! |---|---|---|
//! | [`Edrpou`] | 8 digits | «Код ЄДРПОУ юридичної особи має містити 8 цифр» |
//! | [`Rnokpp`] | 10 digits | «РНОКПП має містити 10 цифр» |
//! | [`EdrpouOrRnokpp`] | 8 or 10 digits | «Код … : очікується 8 цифр ЄДРПОУ або 10 цифр РНОКПП» |
//! | [`IpnVat`] | 12 digits (legal entity) or 10 (ФОП) | «ІПН …: очікується 12 цифр (юридична особа) або 10 цифр (ФОП)» |
//! | [`Iban`] | ISO 13616, MOD 97-10 ([`crate::requisites::check_iban`]) | [`crate::requisites::iban_problem`] |
//! | [`Mfo`] | 6 digits | «МФО банку має містити 6 цифр» |
//! | [`Kved`] | `NN.NN` (ДК 009:2010) | «Код класу КВЕД «…» має формат NN.NN, наприклад 62.01 (ДК 009:2010)» |
//! | [`PostalCode`] | 5 digits | «Поштовий індекс має містити 5 цифр» |
//! | [`Katottg`] | `UA` and 17 digits | «Код за КАТОТТГ має містити «UA» і 17 цифр» |
//! | [`Kspovo`] | 4 digits (ДК 011-96) | «Код КСПОВО «…» — 4 цифри, наприклад 2009 — штука» |
//! | [`Country`] | ISO 3166-1 alpha-2 | «Код країни «…» має складатися з двох латинських літер (ISO 3166-1), наприклад UA» |
//! | [`Bic`] | ISO 9362: 8 or 11 characters | «SWIFT (BIC) «…» має містити 8 або 11 знаків …» |
//!
//! The check digit of an ЄДРПОУ or a РНОКПП is **not** part of the format: some real codes were
//! issued before the current method, and the accountant must be able to save what is printed on the
//! registration documents. A parsed value tells whether its check digit agrees (`check_digit_ok`)
//! and gives the engine's warning text (`warning`). The IBAN is different: wrong check digits are
//! an error (the shared IBAN policy of [`crate::requisites`]).
//!
//! Context-specific messages stay with their context: the organization reports «РНОКПП фізичної
//! особи — підприємця має містити 10 цифр», the counterparty «РНОКПП фізичної особи має містити 10
//! цифр». The parse error tells the caller only *that* the format check failed
//! ([`ValueError::kind`]).
//!
//! A code can only be created by parsing:
//!
//! ```
//! let code: kernel::Edrpou = "14360570".parse().unwrap();
//! assert_eq!(code.as_str(), "14360570");
//! ```
//!
//! ```compile_fail
//! let _ = kernel::Edrpou(*b"1436057A"); // the field is private: no unchecked code
//! ```

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use super::{ValueError, ValueKind, scalar_text};
use crate::requisites;

fn all_digits(b: &[u8]) -> bool {
    b.iter().all(u8::is_ascii_digit)
}

/// The slice is taken from a code that parsing limited to ASCII (digits, Latin letters, a dot), so
/// every byte index is a character boundary and the slice cannot split a letter.
#[expect(
    clippy::string_slice,
    reason = "the codes are ASCII by their parsing: every index is a character boundary"
)]
fn ascii_part<R: std::slice::SliceIndex<str, Output = str>>(code: &str, range: R) -> &str {
    debug_assert!(code.is_ascii(), "a parsed code is ASCII: {code}");
    &code[range]
}

/// Converts the ASCII bytes the parsers accepted to text (this never fails for them).
fn ascii(b: &[u8]) -> &str {
    // saturate: ASCII bytes are always valid UTF-8
    std::str::from_utf8(b).unwrap_or_default()
}

/// A code with a fixed number of ASCII characters, stored inline (so the value is `Copy`) in its
/// own private module (`$module`). Only `parse` (and the constants from `$extra` inside the module)
/// create it, and the rest of the file must use them (the compiler checks this).
macro_rules! fixed_code {
    (
        $(#[$doc:meta])*
        $name:ident in $module:ident, $len:expr, $kind:expr, $valid:expr, $message:expr,
        $pattern:expr, $example:expr $(, extra: { $($extra:item)* })?
    ) => {
        pub use $module::$name;

        mod $module {
            use super::*;

            $(#[$doc])*
            #[must_use]
            #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
            #[repr(transparent)]
            pub struct $name([u8; $len]);

            impl $name {
                /// Number of characters of the code.
                pub const LEN: usize = $len;

                /// The code as text.
                pub fn as_str(&self) -> &str {
                    ascii(&self.0)
                }

                /// Parses the code exactly as given (no trimming).
                pub fn parse(input: &str) -> Result<Self, ValueError> {
                    let b = input.as_bytes();
                    let valid: fn(&[u8]) -> bool = $valid;
                    match <[u8; $len]>::try_from(b) {
                        Ok(bytes) if valid(&bytes) => Ok($name(bytes)),
                        _ => {
                            let message: fn(&str) -> String = $message;
                            Err(ValueError::new($kind, input, message(input)))
                        }
                    }
                }
            }

            impl fmt::Display for $name {
                fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                    f.write_str(self.as_str())
                }
            }

            impl fmt::Debug for $name {
                fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                    write!(f, "{}({})", stringify!($name), self.as_str())
                }
            }

            impl FromStr for $name {
                type Err = ValueError;
                fn from_str(input: &str) -> Result<Self, ValueError> {
                    Self::parse(input)
                }
            }

            impl AsRef<str> for $name {
                fn as_ref(&self) -> &str {
                    self.as_str()
                }
            }

            impl Serialize for $name {
                fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                    serializer.serialize_str(self.as_str())
                }
            }

            impl<'de> Deserialize<'de> for $name {
                fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                    let text = scalar_text(deserializer, concat!(stringify!($name), " (рядок)"))?;
                    Self::parse(&text).map_err(serde::de::Error::custom)
                }
            }

            #[cfg(feature = "sql")]
            impl rusqlite::types::ToSql for $name {
                fn to_sql(&self) -> rusqlite::Result<rusqlite::types::ToSqlOutput<'_>> {
                    Ok(rusqlite::types::ToSqlOutput::from(self.as_str()))
                }
            }

            #[cfg(feature = "sql")]
            impl rusqlite::types::FromSql for $name {
                fn column_result(
                    value: rusqlite::types::ValueRef<'_>,
                ) -> rusqlite::types::FromSqlResult<Self> {
                    Self::parse(value.as_str()?)
                        .map_err(|e| rusqlite::types::FromSqlError::Other(Box::new(e)))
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

                fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
                    schemars::json_schema!({
                        "type": "string",
                        "title": $kind.label(),
                        "pattern": $pattern,
                        "examples": [$example],
                    })
                }
            }

            $($($extra)*)?
        }
    };
}

fixed_code!(
    /// The 8-digit code of a legal entity in ЄДРПОУ. The check digit is not part of the format
    /// ([`Edrpou::check_digit_ok`], [`Edrpou::warning`]).
    Edrpou in edrpou,
    8,
    ValueKind::Edrpou,
    all_digits,
    |_| "Код ЄДРПОУ юридичної особи має містити 8 цифр".to_string(),
    "^\\d{8}$",
    "14360570"
);

fixed_code!(
    /// The 10-digit РНОКПП of an individual. The check digit is not part of the format
    /// ([`Rnokpp::check_digit_ok`], [`Rnokpp::warning`]).
    Rnokpp in rnokpp,
    10,
    ValueKind::Rnokpp,
    all_digits,
    |_| "РНОКПП має містити 10 цифр".to_string(),
    "^\\d{10}$",
    "3000000008"
);

fixed_code!(
    /// The 6-digit code of a Ukrainian bank (МФО), which is characters 5–10 of its IBAN
    /// ([`Iban::mfo`]).
    Mfo in mfo,
    6,
    ValueKind::Mfo,
    all_digits,
    |_| "МФО банку має містити 6 цифр".to_string(),
    "^\\d{6}$",
    "322313"
);

fixed_code!(
    /// The code of a class of КВЕД (ДК 009:2010), `NN.NN`. Whether the class exists in the
    /// classifier is the catalog `kved`'s check, not the format's.
    Kved in kved,
    5,
    ValueKind::Kved,
    |b| b[2] == b'.' && [0, 1, 3, 4].iter().all(|&i| b[i].is_ascii_digit()),
    |input| format!("Код класу КВЕД «{input}» має формат NN.NN, наприклад 62.01 (ДК 009:2010)"),
    "^\\d{2}\\.\\d{2}$",
    "62.01"
);

fixed_code!(
    /// A Ukrainian postal code: 5 digits.
    PostalCode in postal_code,
    5,
    ValueKind::PostalCode,
    all_digits,
    |_| "Поштовий індекс має містити 5 цифр".to_string(),
    "^\\d{5}$",
    "01001"
);

fixed_code!(
    /// An ISO 3166-1 alpha-2 country code (`UA`, `DE`), two Latin capitals: the state in an address
    /// (ч. 4 ст. 26-3 Закону № 3038-VI, п. 1: «держава»).
    Country in country,
    2,
    ValueKind::Country,
    |b| b.iter().all(u8::is_ascii_uppercase),
    |input| {
        format!(
            "Код країни «{input}» має складатися з двох латинських літер (ISO 3166-1), наприклад UA"
        )
    },
    "^[A-Z]{2}$",
    "UA",
    extra: {
        impl Country {
            /// Україна.
            pub const UA: Country = Country(*b"UA");
        }
    }
);

fixed_code!(
    /// A code of the Кодифікатор адміністративно-територіальних одиниць та територій
    /// територіальних громад (КАТОТТГ): `UA` and 17 digits.
    Katottg in katottg,
    19,
    ValueKind::Katottg,
    |b| b.starts_with(b"UA") && all_digits(&b[2..]),
    |_| "Код за КАТОТТГ має містити «UA» і 17 цифр".to_string(),
    "^UA\\d{17}$",
    "UA80000000000093317"
);

fixed_code!(
    /// A unit of measure code from the Класифікатор системи позначень одиниць вимірювання та обліку
    /// ДК 011-96 (КСПОВО): 4 digits with leading zeros (`2009` — штука, `0301` — кілограм). The
    /// classifier has no unit «послуга». The ДПС XSD takes it as `DGI4lz` (графа 5 розділу Б
    /// податкової накладної, `RXXXXG105_2S`); the format does not check whether the classifier
    /// contains the code.
    Kspovo in kspovo,
    4,
    ValueKind::Kspovo,
    all_digits,
    |input| format!("Код КСПОВО «{input}» — 4 цифри, наприклад 2009 — штука (ДК 011-96)"),
    "^\\d{4}$",
    "2009",
    extra: {
        impl Kspovo {
            /// 2009 — штука.
            pub const PIECE: Kspovo = Kspovo(*b"2009");
            /// 0301 — кілограм.
            pub const KILOGRAM: Kspovo = Kspovo(*b"0301");
            /// 0138 — літр.
            pub const LITRE: Kspovo = Kspovo(*b"0138");
        }
    }
);

/// A classifier code that goes into ДПС XML unchanged. Its type has the format of the XSD simple
/// type of the tags it fills, so a card field written into an XML tag (`#[field(xml_tag = "…")]` of
/// the engine's derives) holds only values of that format: the card rejects any other value on
/// save, instead of the declaration file failing later.
pub trait XmlCode: FromStr<Err = ValueError> + AsRef<str> {
    /// The simple type in the ДПС `common_types.xsd` whose format this code follows.
    const XSD_TYPE: &'static str;
    /// An example code in the format.
    const EXAMPLE: &'static str;

    /// The type's error message for a value that is not in the format (shown on the card field when
    /// it is saved); `None` if it is a valid code.
    fn problem(input: &str) -> Option<String>
    where
        Self: Sized,
    {
        match Self::from_str(input) {
            Ok(_) => None,
            Err(e) => Some(e.message().to_string()),
        }
    }
}

impl XmlCode for Kspovo {
    const XSD_TYPE: &'static str = "DGI4lz";
    const EXAMPLE: &'static str = "2009";
}

impl XmlCode for Kved {
    const XSD_TYPE: &'static str = "DGkved";
    const EXAMPLE: &'static str = "62.01";
}

impl XmlCode for Katottg {
    const XSD_TYPE: &'static str = "DGKATOTTG";
    const EXAMPLE: &'static str = "UA80000000000093317";
}

impl Edrpou {
    /// Whether the 8th digit matches the register's check method ([`requisites::check_edrpou`]).
    #[must_use]
    pub fn check_digit_ok(&self) -> bool {
        requisites::check_edrpou(self.as_str()).is_ok()
    }

    /// The engine's warning about a check digit that does not agree; `None` when it agrees.
    #[must_use]
    pub fn warning(&self) -> Option<String> {
        (!self.check_digit_ok()).then(|| {
            format!(
                "Код ЄДРПОУ {}: контрольний розряд не збігається — перевірте код",
                self.as_str()
            )
        })
    }
}

impl Rnokpp {
    /// Whether the 10th (check) digit matches ([`requisites::check_rnokpp`]).
    #[must_use]
    pub fn check_digit_ok(&self) -> bool {
        requisites::check_rnokpp(self.as_str()).is_ok()
    }

    /// The engine's warning about a check digit that does not agree; `None` when it agrees.
    #[must_use]
    pub fn warning(&self) -> Option<String> {
        (!self.check_digit_ok()).then(|| {
            format!(
                "РНОКПП {}: контрольний розряд не збігається — перевірте код",
                self.as_str()
            )
        })
    }

    /// The birth date the first five digits encode ([`requisites::rnokpp_birth_date`]).
    #[must_use]
    pub fn birth_date(&self) -> Option<chrono::NaiveDate> {
        requisites::rnokpp_birth_date(self.as_str())
    }

    /// Whether the 9th digit is even, which marks a woman's code
    /// ([`requisites::rnokpp_is_female`]).
    #[must_use]
    pub fn is_female(&self) -> bool {
        // saturate: `None` only for a text that is not ten digits, and a parsed РНОКПП is ten
        requisites::rnokpp_is_female(self.as_str()).unwrap_or(false)
    }
}

impl Kved {
    /// The division (розділ) of the class: the first two digits (`62`).
    #[must_use]
    pub fn division(&self) -> &str {
        ascii_part(self.as_str(), ..2)
    }

    /// The group of the class: `NN.N` (`62.0`).
    #[must_use]
    pub fn group(&self) -> &str {
        ascii_part(self.as_str(), ..4)
    }
}

impl Katottg {
    /// The 17 digits after `UA`: the form of the code in Держстат XML.
    #[must_use]
    pub fn digits(&self) -> &str {
        ascii_part(self.as_str(), 2..)
    }

    /// The code's level parts. The code is hierarchical: 2 digits for the oblast (or a city with a
    /// special status: `80` Київ, `85` Севастополь), 2 for the district, 3 for the territorial
    /// community, 3 for the settlement, 2 for the city district, then 5 digits for the object,
    /// unique in the whole Кодифікатор (наказ Мінрегіону від 26.11.2020 № 290). The наказ does not
    /// describe the structure, so the file itself is the norm (checked, with no exceptions, against
    /// the editions of 14.01.2025 and 07.07.2026 п. 8; `regforms::derzhstat::territory` reads it
    /// the same way).
    #[must_use]
    pub fn oblast(&self) -> &str {
        ascii_part(self.digits(), 0..2)
    }

    /// See [`Katottg::oblast`].
    #[must_use]
    pub fn district(&self) -> &str {
        ascii_part(self.digits(), 2..4)
    }

    /// See [`Katottg::oblast`].
    #[must_use]
    pub fn community(&self) -> &str {
        ascii_part(self.digits(), 4..7)
    }

    /// See [`Katottg::oblast`].
    #[must_use]
    pub fn settlement(&self) -> &str {
        ascii_part(self.digits(), 7..10)
    }

    /// See [`Katottg::oblast`].
    #[must_use]
    pub fn city_district(&self) -> &str {
        ascii_part(self.digits(), 10..12)
    }

    /// The code's level in the Кодифікатор, by its digits: 1 is an oblast or a city with a special
    /// status (Київ, Севастополь), 2 a district, 3 a territorial community, 4 a settlement
    /// (категорії «М», «Х», «С»), 5 a city district (колонка «Додатковий рівень», категорія «В»).
    /// In a higher-level code, the lower parts are zeros.
    #[must_use]
    pub fn level(&self) -> u8 {
        if self.city_district() != "00" {
            5
        } else if self.settlement() != "000" {
            4
        } else if self.community() != "000" {
            3
        } else if self.district() != "00" {
            2
        } else {
            1
        }
    }

    /// The code belongs to a city with a special status (`80` Київ, `85` Севастополь): the city
    /// itself is a unit of the first level, its districts are of the additional level.
    #[must_use]
    pub fn special_status_city(&self) -> bool {
        matches!(self.oblast(), "80" | "85")
    }
}

/// The code of a party that is a legal entity (ЄДРПОУ, 8 digits) or an individual (РНОКПП, 10
/// digits), told apart by length. It is the `edrpou` field of a counterparty and of an organization
/// (`FieldSemantic::EdrpouOrRnokpp`).
#[must_use]
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum EdrpouOrRnokpp {
    Edrpou(Edrpou),
    Rnokpp(Rnokpp),
}

impl EdrpouOrRnokpp {
    pub fn parse(input: &str) -> Result<Self, ValueError> {
        let err = || {
            ValueError::new(
                ValueKind::EdrpouOrRnokpp,
                input,
                format!("Код {input}: очікується 8 цифр ЄДРПОУ або 10 цифр РНОКПП"),
            )
        };
        match input.len() {
            Edrpou::LEN => Edrpou::parse(input)
                .map(EdrpouOrRnokpp::Edrpou)
                .map_err(|_| err()),
            Rnokpp::LEN => Rnokpp::parse(input)
                .map(EdrpouOrRnokpp::Rnokpp)
                .map_err(|_| err()),
            _ => Err(err()),
        }
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            EdrpouOrRnokpp::Edrpou(c) => c.as_str(),
            EdrpouOrRnokpp::Rnokpp(c) => c.as_str(),
        }
    }

    #[must_use]
    pub fn check_digit_ok(&self) -> bool {
        match self {
            EdrpouOrRnokpp::Edrpou(c) => c.check_digit_ok(),
            EdrpouOrRnokpp::Rnokpp(c) => c.check_digit_ok(),
        }
    }

    /// The engine's check digit warning for this kind of code.
    #[must_use]
    pub fn warning(&self) -> Option<String> {
        match self {
            EdrpouOrRnokpp::Edrpou(c) => c.warning(),
            EdrpouOrRnokpp::Rnokpp(c) => c.warning(),
        }
    }
}

impl From<Edrpou> for EdrpouOrRnokpp {
    fn from(c: Edrpou) -> Self {
        EdrpouOrRnokpp::Edrpou(c)
    }
}

impl From<Rnokpp> for EdrpouOrRnokpp {
    fn from(c: Rnokpp) -> Self {
        EdrpouOrRnokpp::Rnokpp(c)
    }
}

pub use ipn_vat::IpnVat;

/// [`IpnVat`] lives in its own module: only [`IpnVat::parse`] creates it.
mod ipn_vat {
    use super::*;

    /// A VAT payer's ІПН: 12 digits for a legal entity, or the РНОКПП (10 digits) of a ФОП. The
    /// check digit of the 12-digit ІПН is not published, so only its format is checked; the РНОКПП
    /// of a ФОП has a check digit ([`IpnVat::warning`]).
    #[must_use]
    #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub struct IpnVat {
        digits: [u8; 12],
        /// 12 for a legal entity, 10 for a ФОП.
        len: u8,
    }

    impl IpnVat {
        /// Digits of the ІПН of a legal entity.
        pub const LEGAL_LEN: usize = 12;
        /// Digits of the ІПН of a ФОП (the РНОКПП).
        pub const FOP_LEN: usize = 10;

        pub fn parse(input: &str) -> Result<Self, ValueError> {
            let b = input.as_bytes();
            if all_digits(b) && (b.len() == Self::LEGAL_LEN || b.len() == Self::FOP_LEN) {
                let mut digits = [b'0'; 12];
                digits[..b.len()].copy_from_slice(b);
                Ok(IpnVat {
                    digits,
                    len: if b.len() == Self::LEGAL_LEN { 12 } else { 10 },
                })
            } else {
                Err(ValueError::new(
                    ValueKind::IpnVat,
                    input,
                    format!("ІПН {input}: очікується 12 цифр (юридична особа) або 10 цифр (ФОП)"),
                ))
            }
        }

        #[must_use]
        pub fn as_str(&self) -> &str {
            ascii(&self.digits[..usize::from(self.len)])
        }

        /// Whether this is the ІПН of a ФОП (his РНОКПП).
        #[must_use]
        pub fn is_fop(&self) -> bool {
            usize::from(self.len) == Self::FOP_LEN
        }

        /// The РНОКПП of a ФОП; `None` for a legal entity.
        #[must_use]
        pub fn rnokpp(&self) -> Option<Rnokpp> {
            if self.is_fop() {
                // saturate: a code that does not parse as a РНОКПП gives `None`
                Rnokpp::parse(self.as_str()).ok()
            } else {
                None
            }
        }

        /// The engine's warning (`ipn_warning`): the check digit of the РНОКПП of a ФОП; the ІПН of
        /// a legal entity has none to check.
        #[must_use]
        pub fn warning(&self) -> Option<String> {
            self.rnokpp()
                .and_then(|r| r.warning())
                .map(|m| format!("ІПН ФОП (РНОКПП): {m}"))
        }
    }
}

pub use iban::Iban;

/// [`Iban`] lives in its own module: only [`Iban::parse`] creates it.
mod iban {
    use super::*;

    /// An IBAN that passes the program's shared IBAN policy ([`requisites::check_iban`]: ISO 13616,
    /// MOD 97-10; a Ukrainian IBAN has 29 characters). Spaces and letter case in the input are
    /// ignored; the value is kept normalized (no spaces, upper case, as the bank account card
    /// stores it), and [`Iban::grouped`] prints it in groups.
    #[must_use]
    #[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
    #[repr(transparent)]
    pub struct Iban(String);

    impl Iban {
        pub fn parse(input: &str) -> Result<Self, ValueError> {
            if crate::values::is_blank(input) {
                return Err(ValueError::new(ValueKind::Iban, input, "IBAN не заповнено"));
            }
            match requisites::iban_problem(input) {
                None => Ok(Iban(requisites::normalize_iban(input))),
                Some(problem) => {
                    // The text of `engine::requisites::iban_message`: the problem as a sentence.
                    let mut chars = problem.chars();
                    let message = match chars.next() {
                        Some(c) => c.to_uppercase().collect::<String>() + chars.as_str(),
                        None => problem,
                    };
                    Err(ValueError::new(ValueKind::Iban, input, message))
                }
            }
        }

        /// The normalized IBAN (`UA213223130000026007233566001`).
        #[must_use]
        pub fn as_str(&self) -> &str {
            &self.0
        }

        /// In groups of four characters, as banks print it (`UA21 3223 1300 …`).
        #[must_use]
        pub fn grouped(&self) -> String {
            requisites::group_iban(&self.0)
        }

        /// The country code (`UA`).
        #[must_use]
        pub fn country(&self) -> &str {
            ascii_part(&self.0, ..2)
        }

        /// Whether the IBAN is Ukrainian.
        #[must_use]
        pub fn is_ua(&self) -> bool {
            self.country() == "UA"
        }

        /// The МФО of the bank in a Ukrainian IBAN (characters 5–10); `None` for a foreign one. The
        /// IBAN has already been parsed (a Ukrainian one is `UA` and 27 digits), so the МФО can be
        /// read by byte positions without splitting a character.
        #[must_use]
        pub fn mfo(&self) -> Option<Mfo> {
            if !self.is_ua() {
                return None;
            }
            // saturate: an IBAN whose bank part does not parse has no МФО, so the result is `None`
            Mfo::parse(ascii_part(&self.0, 4..10)).ok()
        }
    }
}

pub use bic::Bic;

/// [`Bic`] lives in its own module: only [`Bic::parse`] creates it.
mod bic {
    use super::*;

    /// A SWIFT code, the business identifier code of ISO 9362: a business party prefix (4 letters
    /// or digits), a country (2 letters, ISO 3166-1 alpha-2), a business party suffix (2 letters or
    /// digits) and an optional branch (3 letters or digits), 8 or 11 characters in all (ISO
    /// 9362:2014 (unverified); before it the prefix was 4 letters). Spaces and letter case in the
    /// input are ignored; the value is kept in capitals without spaces, as the cards store it. It
    /// identifies the payee's bank in a foreign currency payment instruction (Положення НБУ № 216,
    /// п. 14 пп. 8).
    #[must_use]
    #[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
    #[repr(transparent)]
    pub struct Bic(String);

    impl Bic {
        /// Characters of a BIC without a branch.
        pub const SHORT_LEN: usize = 8;
        /// Characters of a BIC with a branch.
        pub const LONG_LEN: usize = 11;

        pub fn parse(input: &str) -> Result<Self, ValueError> {
            let code: String = input
                .chars()
                .filter(|c| !c.is_whitespace())
                .collect::<String>()
                .to_ascii_uppercase();
            let b = code.as_bytes();
            let alnum = |r: &[u8]| r.iter().all(u8::is_ascii_alphanumeric);
            let valid = (b.len() == Self::SHORT_LEN || b.len() == Self::LONG_LEN)
                && b.get(..4).is_some_and(alnum)
                && b.get(4..6)
                    .is_some_and(|c| c.iter().all(u8::is_ascii_uppercase))
                && b.get(6..).is_some_and(alnum);
            if valid {
                Ok(Bic(code))
            } else {
                Err(ValueError::new(
                    ValueKind::Bic,
                    input,
                    format!(
                        "SWIFT (BIC) «{}» має містити 8 або 11 латинських літер і цифр, знаки 5–6 — \
                         код країни (ISO 9362), наприклад PBANUA2X",
                        input.trim()
                    ),
                ))
            }
        }

        /// The code (`PBANUA2X`).
        #[must_use]
        pub fn as_str(&self) -> &str {
            &self.0
        }

        /// The country of the institution: characters 5–6 (`UA`).
        #[must_use]
        pub fn country(&self) -> &str {
            ascii_part(&self.0, 4..6)
        }
    }
}

macro_rules! string_like {
    ($name:ident, $what:expr) => {
        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(self.as_str())
            }
        }

        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "{}({})", stringify!($name), self.as_str())
            }
        }

        impl FromStr for $name {
            type Err = ValueError;
            fn from_str(input: &str) -> Result<Self, ValueError> {
                Self::parse(input)
            }
        }

        impl AsRef<str> for $name {
            fn as_ref(&self) -> &str {
                self.as_str()
            }
        }

        impl Serialize for $name {
            fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                serializer.serialize_str(self.as_str())
            }
        }

        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                let text = scalar_text(deserializer, $what)?;
                Self::parse(&text).map_err(serde::de::Error::custom)
            }
        }

        #[cfg(feature = "sql")]
        impl rusqlite::types::ToSql for $name {
            fn to_sql(&self) -> rusqlite::Result<rusqlite::types::ToSqlOutput<'_>> {
                Ok(rusqlite::types::ToSqlOutput::from(self.as_str()))
            }
        }

        #[cfg(feature = "sql")]
        impl rusqlite::types::FromSql for $name {
            fn column_result(
                value: rusqlite::types::ValueRef<'_>,
            ) -> rusqlite::types::FromSqlResult<Self> {
                Self::parse(value.as_str()?)
                    .map_err(|e| rusqlite::types::FromSqlError::Other(Box::new(e)))
            }
        }
    };
}

string_like!(EdrpouOrRnokpp, "код ЄДРПОУ або РНОКПП (рядок)");
string_like!(IpnVat, "ІПН (рядок)");
string_like!(Iban, "IBAN (рядок)");
string_like!(Bic, "SWIFT (BIC) (рядок)");

#[cfg(feature = "schema")]
mod schema {
    use std::borrow::Cow;

    use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};

    use super::{Bic, EdrpouOrRnokpp, Iban, IpnVat};

    impl JsonSchema for EdrpouOrRnokpp {
        fn schema_name() -> Cow<'static, str> {
            "EdrpouOrRnokpp".into()
        }
        fn schema_id() -> Cow<'static, str> {
            "kernel::EdrpouOrRnokpp".into()
        }
        fn json_schema(_: &mut SchemaGenerator) -> Schema {
            json_schema!({
                "type": "string",
                "title": "Код ЄДРПОУ або РНОКПП",
                "pattern": "^(\\d{8}|\\d{10})$",
                "examples": ["14360570", "3000000008"],
            })
        }
    }

    impl JsonSchema for IpnVat {
        fn schema_name() -> Cow<'static, str> {
            "IpnVat".into()
        }
        fn schema_id() -> Cow<'static, str> {
            "kernel::IpnVat".into()
        }
        fn json_schema(_: &mut SchemaGenerator) -> Schema {
            json_schema!({
                "type": "string",
                "title": "ІПН платника ПДВ",
                "pattern": "^(\\d{12}|\\d{10})$",
                "examples": ["143605726543"],
            })
        }
    }

    impl JsonSchema for Iban {
        fn schema_name() -> Cow<'static, str> {
            "Iban".into()
        }
        fn schema_id() -> Cow<'static, str> {
            "kernel::Iban".into()
        }
        fn json_schema(_: &mut SchemaGenerator) -> Schema {
            json_schema!({
                "type": "string",
                "title": "IBAN",
                "description": "IBAN за ISO 13616 без пробілів, великими літерами; сервер приймає й пробіли та малі літери",
                "pattern": "^[A-Z]{2}\\d{2}[A-Z0-9]{11,30}$",
                "examples": ["UA213223130000026007233566001"],
            })
        }
    }
    impl JsonSchema for Bic {
        fn schema_name() -> Cow<'static, str> {
            "Bic".into()
        }
        fn schema_id() -> Cow<'static, str> {
            "kernel::Bic".into()
        }
        fn json_schema(_: &mut SchemaGenerator) -> Schema {
            json_schema!({
                "type": "string",
                "title": "SWIFT (BIC)",
                "description": "Код ISO 9362, 8 або 11 знаків, великими літерами; сервер приймає й пробіли та малі літери",
                "pattern": "^[A-Z0-9]{4}[A-Z]{2}[A-Z0-9]{2}([A-Z0-9]{3})?$",
                "examples": ["PBANUA2X"],
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn a_bic_is_8_or_11_characters_of_iso_9362() {
        let b = Bic::parse(" pban ua2x ").unwrap();
        assert_eq!(b.as_str(), "PBANUA2X");
        assert_eq!(b.country(), "UA");
        assert_eq!(Bic::parse("COBADEFFXXX").unwrap().country(), "DE");
        assert_eq!(
            serde_json::to_value(&b).unwrap(),
            serde_json::json!("PBANUA2X")
        );
        for bad in [
            "PBANUA2",
            "PBANUA2XX",
            "PBAN1A2X",
            "PBANUA2X-12",
            "ПБАНUA2X",
            "",
        ] {
            let err = Bic::parse(bad).unwrap_err();
            assert_eq!(err.kind(), ValueKind::Bic, "{bad}");
            assert!(err.to_string().contains("8 або 11"), "{bad}: {err}");
        }
    }

    #[test]
    fn formats_and_texts_of_the_engine() {
        assert_eq!(Edrpou::parse("14360570").unwrap().as_str(), "14360570");
        for bad in ["1436057", "1436057A", " 14360570", "143605700", ""] {
            let err = Edrpou::parse(bad).unwrap_err();
            assert_eq!(
                err.to_string(),
                "Код ЄДРПОУ юридичної особи має містити 8 цифр",
                "{bad:?}"
            );
            assert_eq!(err.kind(), ValueKind::Edrpou);
        }
        assert_eq!(
            Rnokpp::parse("311111111").unwrap_err().to_string(),
            "РНОКПП має містити 10 цифр"
        );
        assert_eq!(
            Kved::parse("62.1").unwrap_err().to_string(),
            "Код класу КВЕД «62.1» має формат NN.NN, наприклад 62.01 (ДК 009:2010)"
        );
        assert_eq!(
            Kved::parse("6201").unwrap_err().to_string(),
            "Код класу КВЕД «6201» має формат NN.NN, наприклад 62.01 (ДК 009:2010)"
        );
        assert_eq!(
            Katottg::parse("UA8000000000009331")
                .unwrap_err()
                .to_string(),
            "Код за КАТОТТГ має містити «UA» і 17 цифр"
        );
        assert!(Katottg::parse("ua80000000000093317").is_err());
        assert_eq!(
            PostalCode::parse("0100").unwrap_err().to_string(),
            "Поштовий індекс має містити 5 цифр"
        );
        assert_eq!(
            Mfo::parse("32231").unwrap_err().to_string(),
            "МФО банку має містити 6 цифр"
        );
        assert_eq!(
            EdrpouOrRnokpp::parse("123").unwrap_err().to_string(),
            "Код 123: очікується 8 цифр ЄДРПОУ або 10 цифр РНОКПП"
        );
        assert_eq!(
            IpnVat::parse("12345").unwrap_err().to_string(),
            "ІПН 12345: очікується 12 цифр (юридична особа) або 10 цифр (ФОП)"
        );
    }

    /// The warnings match those of `engine::accounting::requisites` (`texts_of_platform_ux_p2`).
    #[test]
    fn check_digits_are_warnings() {
        let bad = Edrpou::parse("34554321").unwrap();
        assert!(!bad.check_digit_ok());
        assert_eq!(
            bad.warning().as_deref(),
            Some("Код ЄДРПОУ 34554321: контрольний розряд не збігається — перевірте код")
        );
        assert_eq!(Edrpou::parse("00032106").unwrap().warning(), None);
        let r = Rnokpp::parse("3111111111").unwrap();
        assert_eq!(
            r.warning().as_deref(),
            Some("РНОКПП 3111111111: контрольний розряд не збігається — перевірте код")
        );
        assert_eq!(Rnokpp::parse("3000000008").unwrap().warning(), None);
        let ipn = IpnVat::parse("3111111111").unwrap();
        assert!(ipn.is_fop());
        assert_eq!(
            ipn.warning().as_deref(),
            Some(
                "ІПН ФОП (РНОКПП): РНОКПП 3111111111: контрольний розряд не збігається — \
                 перевірте код"
            )
        );
        let legal = IpnVat::parse("300000000011").unwrap();
        assert!(!legal.is_fop());
        assert_eq!(legal.rnokpp(), None);
        assert_eq!(legal.warning(), None);
        let party = EdrpouOrRnokpp::parse("3111111116").unwrap();
        assert!(matches!(party, EdrpouOrRnokpp::Rnokpp(_)));
        assert_eq!(party.warning(), None);
        let party = EdrpouOrRnokpp::parse("34554321").unwrap();
        assert!(matches!(party, EdrpouOrRnokpp::Edrpou(_)));
        assert!(party.warning().is_some());
    }

    #[test]
    fn rnokpp_knows_the_birth_date_and_the_sex() {
        let woman = Rnokpp::parse("3010000027").unwrap();
        assert!(woman.is_female());
        assert!(!Rnokpp::parse("3010000010").unwrap().is_female());
        assert_eq!(
            Rnokpp::parse("0000100000").unwrap().birth_date(),
            chrono::NaiveDate::from_ymd_opt(1900, 1, 1)
        );
    }

    #[test]
    fn iban_is_the_one_policy() {
        let iban = Iban::parse("ua21 3223 1300 0002 6007 2335 6600 1").unwrap();
        assert_eq!(iban.as_str(), "UA213223130000026007233566001");
        assert_eq!(iban.grouped(), "UA21 3223 1300 0002 6007 2335 6600 1");
        assert!(iban.is_ua());
        assert_eq!(iban.mfo(), Some(Mfo::parse("322313").unwrap()));
        let de = Iban::parse("DE89370400440532013000").unwrap();
        assert_eq!((de.country(), de.mfo()), ("DE", None));
        // the text of `engine::requisites::iban_message`
        assert_eq!(
            Iban::parse("UA183000010000026007000000001")
                .unwrap_err()
                .to_string(),
            "IBAN «UA18 3000 0100 0002 6007 0000 0000 1»: контрольна сума не збігається \
             (ISO 13616, mod 97) — перевірте цифри"
        );
        assert!(
            Iban::parse("26000000012345678901")
                .unwrap_err()
                .to_string()
                .starts_with("«2600 0000 0123 4567 8901» не є номером IBAN")
        );
        assert_eq!(
            Iban::parse(" ").unwrap_err().to_string(),
            "IBAN не заповнено"
        );
    }

    #[test]
    fn katottg_and_kved_parts() {
        let k = Katottg::parse("UA80000000000719633").unwrap();
        assert_eq!(k.digits(), "80000000000719633");
        assert_eq!((k.oblast(), k.district()), ("80", "00"));
        assert_eq!(
            (k.community(), k.settlement(), k.city_district()),
            ("000", "000", "07")
        );
        let kved = Kved::parse("62.01").unwrap();
        assert_eq!((kved.division(), kved.group()), ("62", "62.0"));
    }

    #[test]
    fn katottg_level() {
        // Rows of the Кодифікатор (редакція 07.07.2026).
        let level = |c: &str| Katottg::parse(c).unwrap().level();
        assert_eq!(level("UA80000000000093317"), 1); // м. Київ (K)
        assert_eq!(level("UA80000000000719633"), 5); // Подільський район м. Києва (B)
        assert_eq!(level("UA12000000000090473"), 1); // Дніпропетровська область (O)
        assert_eq!(level("UA12060000000022633"), 2); // Криворізький район (P)
        assert_eq!(level("UA12060170000091033"), 3); // Криворізька громада (H)
        assert_eq!(level("UA12060170010065850"), 4); // м. Кривий Ріг (M)
        assert_eq!(level("UA12060170010585703"), 5); // Саксаганський район (B)
        assert!(
            Katottg::parse("UA80000000000093317")
                .unwrap()
                .special_status_city()
        );
        assert!(
            !Katottg::parse("UA12060170010065850")
                .unwrap()
                .special_status_city()
        );
    }

    #[test]
    fn json_is_the_stored_string() {
        let c: Edrpou = serde_json::from_value(serde_json::json!("14360570")).unwrap();
        assert_eq!(
            serde_json::to_value(c).unwrap(),
            serde_json::json!("14360570")
        );
        // A number is read as its digits (`Fields::get_str`).
        let c: Edrpou = serde_json::from_value(serde_json::json!(14360570)).unwrap();
        assert_eq!(c.as_str(), "14360570");
        // …so lost leading zeros fail the format check
        assert!(serde_json::from_value::<Edrpou>(serde_json::json!(32106)).is_err());
        assert!(serde_json::from_value::<Edrpou>(serde_json::json!(true)).is_err());
        let iban: Iban =
            serde_json::from_value(serde_json::json!("UA21 3223 1300 0002 6007 2335 6600 1"))
                .unwrap();
        assert_eq!(
            serde_json::to_value(&iban).unwrap(),
            serde_json::json!("UA213223130000026007233566001")
        );
        let ipn: IpnVat = serde_json::from_value(serde_json::json!("300000000011")).unwrap();
        assert_eq!(
            serde_json::to_value(ipn).unwrap(),
            serde_json::json!("300000000011")
        );
        let k: Kved = serde_json::from_value(serde_json::json!("46.37")).unwrap();
        assert_eq!(format!("{k} {k:?}"), "46.37 Kved(46.37)");
    }

    proptest! {
        #[test]
        fn fixed_codes_round_trip(
            edrpou in "[0-9]{8}", rnokpp in "[0-9]{10}", mfo in "[0-9]{6}",
            zip in "[0-9]{5}", katottg in "[0-9]{17}", kved in "[0-9]{2}\\.[0-9]{2}",
        ) {
            prop_assert_eq!(Edrpou::parse(&edrpou).unwrap().to_string(), edrpou.clone());
            prop_assert_eq!(Rnokpp::parse(&rnokpp).unwrap().to_string(), rnokpp.clone());
            prop_assert_eq!(Mfo::parse(&mfo).unwrap().to_string(), mfo);
            prop_assert_eq!(PostalCode::parse(&zip).unwrap().to_string(), zip);
            let k = format!("UA{katottg}");
            prop_assert_eq!(Katottg::parse(&k).unwrap().to_string(), k);
            prop_assert_eq!(Kved::parse(&kved).unwrap().to_string(), kved);
            // The check digit decides the warning, never the parse.
            let e = Edrpou::parse(&edrpou).unwrap();
            prop_assert_eq!(e.warning().is_none(), requisites::check_edrpou(&edrpou).is_ok());
            let r = Rnokpp::parse(&rnokpp).unwrap();
            prop_assert_eq!(r.warning().is_none(), requisites::check_rnokpp(&rnokpp).is_ok());
            let json = serde_json::to_value(e).unwrap();
            prop_assert_eq!(serde_json::from_value::<Edrpou>(json).unwrap(), e);
            prop_assert_eq!(
                EdrpouOrRnokpp::parse(&edrpou).unwrap(),
                EdrpouOrRnokpp::Edrpou(e)
            );
            prop_assert_eq!(
                EdrpouOrRnokpp::parse(&rnokpp).unwrap(),
                EdrpouOrRnokpp::Rnokpp(r)
            );
        }

        /// Text with other characters or another length is never a code.
        #[test]
        fn wrong_codes_never_parse(text in "\\PC{0,20}") {
            let digits = !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
            prop_assert_eq!(Edrpou::parse(&text).is_ok(), digits && text.len() == 8);
            prop_assert_eq!(Rnokpp::parse(&text).is_ok(), digits && text.len() == 10);
            prop_assert_eq!(PostalCode::parse(&text).is_ok(), digits && text.len() == 5);
            prop_assert_eq!(
                IpnVat::parse(&text).is_ok(),
                digits && (text.len() == 10 || text.len() == 12)
            );
        }

        /// An IBAN parses exactly when the shared IBAN policy accepts it, and its text parses back.
        #[test]
        fn iban_round_trip(bank in "[0-9]{6}", account in "[0-9]{19}", tail in "[0-9]{27}") {
            let good = requisites::ua_iban(&bank, &account).unwrap();
            let iban = Iban::parse(&requisites::group_iban(&good).to_lowercase()).unwrap();
            prop_assert_eq!(iban.as_str(), good.as_str());
            prop_assert_eq!(Iban::parse(&iban.grouped()).unwrap(), iban.clone());
            prop_assert_eq!(iban.mfo().map(|m| m.to_string()), Some(bank));
            let any = format!("UA{tail}");
            prop_assert_eq!(Iban::parse(&any).is_ok(), requisites::check_iban(&any).is_ok());
        }
    }
}
