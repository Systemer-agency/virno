//! Value objects: values with their own rules (a format, a check, a presentation for print and XML)
//! that can only be created valid ("parse, don't validate").
//!
//! * Codes ([`codes`]): [`Edrpou`], [`Rnokpp`], [`EdrpouOrRnokpp`], [`IpnVat`], [`Iban`], [`Mfo`],
//!   [`Kved`], [`PostalCode`], [`Katottg`], [`Country`], [`Bic`] (SWIFT, ISO 9362). Each is parsed
//!   with the format checks of [`crate::requisites`] and the engine's error texts. A wrong check
//!   digit of an ЄДРПОУ or РНОКПП is **not** a parse error (the engine warns about it, and the
//!   value is saved as entered); the IBAN is checked fully (the shared IBAN policy).
//! * [`Currency`]: an ISO 4217 letter code.
//! * Arithmetic ([`arith`]): [`Percent`] (a rate in percent), [`Exact`] (an intermediate value not
//!   yet rounded), [`Rounding`] (the named rules for rounding to an [`crate::Amount`]).
//! * Money in a currency ([`money`]): [`CurAmount`] (an amount with its currency), [`FxRate`] (an
//!   exchange rate, the only way to hryvnias and back) and [`Valued`] (a currency amount with its
//!   hryvnias).
//! * VAT ([`vat`]): [`NetAmount`] and [`GrossAmount`], amounts without and with VAT; one becomes
//!   the other only through a rate and a rounding ([`VatSplit`]).
//! * Periods and time: [`Year`], [`Month`] ([`calendar`]), [`TaxPeriod`] (the reporting period of a
//!   form, [`tax_period`]), [`Days`], [`WorkingDays`], [`Hours`] and the rates per unit of them
//!   ([`Per`], [`time`]), [`Months`] (a term in months, not a calendar month, [`term`]),
//!   [`FractionalDays`] (calendar days with a fraction, such as a vacation entitlement,
//!   [`fractional_days`]).
//! * Staff numbers ([`headcount`]): [`StaffUnits`] (the units of a position, in steps of 0,25) and
//!   [`AvgHeadcount`] (the average number of staff in a month, Інструкція № 286).
//! * Values with a range ([`ranged`], [`share`], [`fraction`]): [`Share`] (0–100 %), [`Fraction`]
//!   (a common fraction `num/den`: the share a court orders to be deducted, ст. 183 СК),
//!   [`Discount`], [`PayPercent`], [`VatCreditCoef`] (0–100 %), [`DayOfMonth`] (1–31),
//!   [`DailyHours`] (0–24); a constant outside the range does not compile.
//! * Bookkeeping codes: [`FormLine`] (a line of a particular [`Form`], [`form_line`]),
//!   [`DocNumber`] (a document number, [`doc_number`]).
//! * Static guarantees: [`Entered`] (entered or not, which is not zero), [`Sourced`] (a value of
//!   the previous year with its source), [`OnDate`] and [`Timeline`] (a dated fact read on a date),
//!   [`SumOfRounded`] (a total of rounded parts), [`WithheldTax`] / [`TransferredTax`], [`TaxCost`]
//!   / [`BookCost`] (amounts of one meaning each) and [`ContractPrice`] (a price above zero that
//!   states whether VAT is included); [`crate::Thousands`], a presented value of a form, made by
//!   algorithm R ([`crate::thousands`]).
//! * Composite values: [`Address`] and [`PersonName`]. Both are read from an object of parts or
//!   from the one-line text that earlier versions stored.
//!
//! **Text and JSON.** Every value has `Display` and `FromStr`, and `serde` writes it the way the
//! value is stored: a code as its string (`"14360570"`, `"UA21…"`, `"62.01"`, `"USD"`), a percent
//! and an exact value as a decimal string. Reading follows the lenient rules of the engine's
//! `Fields`: a code may also come as a JSON number (rendered as text, so lost leading zeros fail
//! the format check), and a number as a string with a comma. A blank value (`null`, `""`) means
//! "absent": [`blank`] reads `Option<T>` that way.
//!
//! **Parsing is exact.** `FromStr` does not trim the input (the catalogs check the stored text as
//! is, `digits_n`), except where the rule itself normalizes (an IBAN drops spaces and is
//! upper-cased, a currency code is upper-cased). Callers that trim do so before parsing.

pub mod address;
pub mod amount_kinds;
pub mod arith;
pub mod calendar;
pub mod codes;
pub mod contract_price;
pub mod currency;
pub mod dated;
pub mod doc_number;
pub mod entered;
pub mod form_line;
pub mod fraction;
pub mod fractional_days;
pub mod headcount;
pub mod invoice_price;
pub mod money;
pub mod person_name;
pub mod ranged;
pub mod rounded_sum;
pub mod share;
pub mod sourced;
pub mod tax_period;
pub mod term;
pub mod time;
pub mod unit_codes;
pub mod vat;

use std::fmt;

pub use address::{Address, AddressPart, AddressParts, PremisesKind};
pub use amount_kinds::{BookCost, TaxCost, TransferredTax, WithheldTax};
pub use arith::{Exact, Percent, Rounding};
pub use calendar::{Month, Year};
pub use codes::{
    Bic, Country, Edrpou, EdrpouOrRnokpp, Iban, IpnVat, Katottg, Kspovo, Kved, Mfo, PostalCode,
    Rnokpp, XmlCode,
};
pub use contract_price::{ContractPrice, PriceSide};
pub use currency::{Currency, IsoNumeric};
pub use dated::{DuplicateVersion, OnDate, Timeline};
pub use doc_number::DocNumber;
pub use entered::Entered;
pub use form_line::{Form, FormLine};
pub use fraction::Fraction;
pub use fractional_days::FractionalDays;
pub use headcount::{AvgHeadcount, StaffUnits};
pub use invoice_price::{InvoicePrice, PRICE_MAX_SCALE};
pub use money::{CurAmount, FxRate, Valued};
pub use person_name::{PersonName, PrescribedBlank, SignatoryName};
pub use ranged::{DailyHours, DayOfMonth, Discount, PayPercent, VatCreditCoef};
pub use rounded_sum::{RoundedValue, SumOfRounded};
pub use share::Share;
pub use sourced::{PriorYearSource, Sourced};
pub use tax_period::{TaxPeriod, TaxPeriodKind};
pub use term::Months;
pub use time::{Days, Hours, Per, PerDay, PerHour, PerWorkingDay, TimeUnit, WorkingDays};
pub use vat::{GrossAmount, NetAmount, VatSplit};

/// Which value object an error is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ValueKind {
    Edrpou,
    Rnokpp,
    EdrpouOrRnokpp,
    IpnVat,
    Iban,
    Mfo,
    Kved,
    PostalCode,
    Katottg,
    Country,
    Currency,
    Address,
    PersonName,
    TaxPeriod,
    FormLine,
    DocNumber,
    Days,
    WorkingDays,
    Hours,
    Year,
    Month,
    Months,
    FxRate,
    Share,
    Discount,
    PayPercent,
    VatCreditCoef,
    DayOfMonth,
    DailyHours,
    StaffUnits,
    FractionalDays,
    Bic,
    ContractPrice,
    Vin,
    Imei,
    UnitCode,
    Kspovo,
}

impl ValueKind {
    /// The name of the value for the accountant («Код ЄДРПОУ»).
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            ValueKind::Edrpou => "Код ЄДРПОУ",
            ValueKind::Rnokpp => "РНОКПП",
            ValueKind::EdrpouOrRnokpp => "Код ЄДРПОУ або РНОКПП",
            ValueKind::IpnVat => "ІПН платника ПДВ",
            ValueKind::Iban => "IBAN",
            ValueKind::Mfo => "МФО банку",
            ValueKind::Kved => "Код КВЕД",
            ValueKind::PostalCode => "Поштовий індекс",
            ValueKind::Katottg => "Код за КАТОТТГ",
            ValueKind::Country => "Код країни",
            ValueKind::Currency => "Код валюти",
            ValueKind::Address => "Адреса",
            ValueKind::PersonName => "Прізвище, ім'я, по батькові",
            ValueKind::TaxPeriod => "Звітний період",
            ValueKind::FormLine => "Код рядка форми",
            ValueKind::DocNumber => "Номер документа",
            ValueKind::Days => "Календарні дні",
            ValueKind::WorkingDays => "Робочі дні",
            ValueKind::Hours => "Години",
            ValueKind::Year => "Рік",
            ValueKind::Month => "Місяць",
            ValueKind::Months => "Кількість місяців",
            ValueKind::FxRate => "Курс валюти",
            ValueKind::Share => "Частка",
            ValueKind::Discount => "Знижка",
            ValueKind::PayPercent => "Відсоток оплати",
            ValueKind::VatCreditCoef => "Частка оподатковуваних операцій",
            ValueKind::DayOfMonth => "День місяця",
            ValueKind::DailyHours => "Годин на день",
            ValueKind::StaffUnits => "Штатні одиниці",
            ValueKind::FractionalDays => "Календарні дні з часткою",
            ValueKind::Bic => "SWIFT (BIC)",
            ValueKind::ContractPrice => "Ціна договору",
            ValueKind::Vin => "VIN-код",
            ValueKind::Imei => "IMEI",
            ValueKind::UnitCode => "Код одиниці товару",
            ValueKind::Kspovo => "Код КСПОВО",
        }
    }
}

/// A value that failed to parse: its kind, the input as given and the Ukrainian message for the
/// accountant (the same text the engine gives for that check).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValueError {
    kind: ValueKind,
    input: String,
    message: String,
}

impl ValueError {
    pub(crate) fn new(kind: ValueKind, input: &str, message: impl Into<String>) -> Self {
        ValueError {
            kind,
            input: input.to_string(),
            message: message.into(),
        }
    }

    #[must_use]
    pub fn kind(&self) -> ValueKind {
        self.kind
    }

    /// The input as given.
    #[must_use]
    pub fn input(&self) -> &str {
        &self.input
    }

    /// The text for the accountant (also `Display`).
    #[must_use]
    pub fn message(&self) -> &str {
        &self.message
    }
}

impl fmt::Display for ValueError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for ValueError {}

/// Whether a text is blank: the engine treats a missing value, `null` and `""` alike, and text of
/// only spaces is blank too (`Fields::opt_str`).
#[must_use]
pub fn is_blank(text: &str) -> bool {
    text.trim().is_empty()
}

/// Parses an optional value the way the engine reads fields: a blank text is `None`, anything
/// else must parse.
pub fn parse_opt<T: std::str::FromStr>(text: &str) -> Result<Option<T>, T::Err> {
    if is_blank(text) {
        Ok(None)
    } else {
        text.parse().map(Some)
    }
}

/// `#[serde(with = "kernel::values::blank")]` for an `Option<T>`: a missing key (with
/// `#[serde(default)]`), `null` and a blank string read as `None`; `None` is written as `null`.
pub mod blank {
    use serde::de::{Deserialize, Deserializer, IntoDeserializer};
    use serde::{Serialize, Serializer};

    pub fn serialize<T: Serialize, S: Serializer>(
        value: &Option<T>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        value.serialize(serializer)
    }

    pub fn deserialize<'de, T, D>(deserializer: D) -> Result<Option<T>, D::Error>
    where
        T: Deserialize<'de>,
        D: Deserializer<'de>,
    {
        let value = serde_json::Value::deserialize(deserializer)?;
        match value {
            serde_json::Value::Null => Ok(None),
            serde_json::Value::String(s) if super::is_blank(&s) => Ok(None),
            other @ (serde_json::Value::Bool(_)
            | serde_json::Value::Number(_)
            | serde_json::Value::String(_)
            | serde_json::Value::Array(_)
            | serde_json::Value::Object(_)) => T::deserialize(other.into_deserializer())
                .map(Some)
                .map_err(serde::de::Error::custom),
        }
    }
}

/// The text of a JSON scalar the way `Fields::get_str` renders it: a string as is, a number as
/// its digits; anything else is not a text.
pub(crate) fn scalar_text<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
    expecting: &'static str,
) -> Result<String, D::Error> {
    #[repr(transparent)]
    struct V(&'static str);
    impl serde::de::Visitor<'_> for V {
        type Value = String;
        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str(self.0)
        }
        fn visit_str<E: serde::de::Error>(self, v: &str) -> Result<String, E> {
            Ok(v.to_string())
        }
        fn visit_string<E: serde::de::Error>(self, v: String) -> Result<String, E> {
            Ok(v)
        }
        fn visit_i64<E: serde::de::Error>(self, v: i64) -> Result<String, E> {
            Ok(v.to_string())
        }
        fn visit_u64<E: serde::de::Error>(self, v: u64) -> Result<String, E> {
            Ok(v.to_string())
        }
    }
    deserializer.deserialize_any(V(expecting))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, serde::Deserialize, serde::Serialize, PartialEq)]
    struct Holder {
        #[serde(default, with = "blank")]
        code: Option<Edrpou>,
    }

    #[test]
    fn blank_values_are_absent() {
        for json in [
            r#"{}"#,
            r#"{"code": null}"#,
            r#"{"code": ""}"#,
            r#"{"code": "  "}"#,
        ] {
            let h: Holder = serde_json::from_str(json).unwrap();
            assert_eq!(h.code, None, "{json}");
        }
        let h: Holder = serde_json::from_str(r#"{"code": "14360570"}"#).unwrap();
        assert_eq!(h.code.map(|c| c.to_string()).as_deref(), Some("14360570"));
        let err = serde_json::from_str::<Holder>(r#"{"code": "1436057"}"#).unwrap_err();
        assert!(
            err.to_string()
                .contains("Код ЄДРПОУ юридичної особи має містити 8 цифр"),
            "{err}"
        );
        assert_eq!(parse_opt::<Mfo>(" "), Ok(None));
        assert!(parse_opt::<Mfo>("12").is_err());
    }

    #[test]
    fn errors_carry_the_kind_and_the_input() {
        let err = "12".parse::<PostalCode>().unwrap_err();
        assert_eq!(err.kind(), ValueKind::PostalCode);
        assert_eq!(err.input(), "12");
        assert_eq!(err.to_string(), "Поштовий індекс має містити 5 цифр");
        assert_eq!(ValueKind::Katottg.label(), "Код за КАТОТТГ");
    }
}
