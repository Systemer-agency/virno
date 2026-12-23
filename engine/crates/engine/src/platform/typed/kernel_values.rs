//! Makes `kernel` value objects usable as the types of fields, dimensions, resources and report
//! columns: [`FieldValue`], [`DimValue`], [`ResourceValue`], [`ColumnValue`].
//!
//! Each reads leniently, by the rules of [`crate::fields::Fields`] (blank is `None`; a number may
//! be a JSON number or a string, with a comma), and the type's own parsing then creates only valid
//! values: a code with a wrong check digit, a share over 1 or a discount over 100 % is not a value
//! but an error bound to the field, with the type's message (`kernel::ValueError`). The written
//! JSON is what `Fields::put` writes for the field: codes as strings, decimals as strings of their
//! digits, whole numbers (days, a year) as numbers.
//!
//! An amount in a currency ([`kernel::CurAmount`]) and a currency rate ([`kernel::FxRate`]) are not
//! here. Their currency is another field (`currency`, the contract, the money holder) or fixed by
//! the declaration, while [`FieldValue::read_value`] sees only one key. They implement
//! [`super::currency::InCurrency`] instead, and their fields take `currency_of = …`.

use std::fmt::Display;
use std::str::FromStr;

use kernel::values::unit_codes::UnitCodes;
use kernel::{
    Bic, Currency, DailyHours, DayOfMonth, Days, Discount, DocNumber, Edrpou, EdrpouOrRnokpp,
    Exact, Form, FormLine, Fraction, FractionalDays, GrossAmount, Hours, Iban, IpnVat, Katottg,
    Kspovo, Kved, Mfo, Month, Months, NetAmount, PayPercent, Percent, PostalCode, Rnokpp, Share,
    StaffUnits, TaxPeriod, VatCreditCoef, WorkingDays, Year,
};
use serde::Serialize;
use serde_json::Value;

use crate::error::{Error, Result};
use crate::fields::value;
use crate::meta::{FieldKind, FieldMeta, FieldSemantic};
use crate::platform::ledger::registers::{
    DimDef, DimFormat, RegMovement, RegRow, ResValue, ResourceKind,
};

use super::record::{ColumnValue, DimValue, ResourceValue};
use super::value::FieldValue;

/// The JSON of a value as `Fields::put` writes it (its `Serialize`).
fn json_of<T: Serialize>(v: &T) -> Value {
    // saturate: a kernel value always serializes (it holds only numbers, dates and strings)
    serde_json::to_value(v).unwrap_or(Value::Null)
}

/// A value of text parsed by its type; the error of the type bound to the field.
fn parse_text<T: FromStr>(key: &str, v: Option<&Value>) -> Result<Option<T>>
where
    T::Err: Display,
{
    match value::text(key, key, v)? {
        None => Ok(None),
        Some(s) => s
            .parse::<T>()
            .map(Some)
            .map_err(|e| Error::field(key, e.to_string())),
    }
}

/// A decimal value: read as `Fields::get_decimal` (the text of its error for a non-number), then
/// checked by its type (the range).
fn parse_decimal<T: FromStr>(key: &str, v: Option<&Value>) -> Result<Option<T>>
where
    T::Err: Display,
{
    match value::opt_decimal(key, v)? {
        None => Ok(None),
        Some(d) => d
            .normalize()
            .to_string()
            .parse::<T>()
            .map(Some)
            .map_err(|e| Error::field(key, e.to_string())),
    }
}

/// A whole value: read as `Fields::get_i64`, then checked by its type.
fn parse_int<T: FromStr>(key: &str, v: Option<&Value>) -> Result<Option<T>>
where
    T::Err: Display,
{
    match value::opt_i64(key, v)? {
        None => Ok(None),
        Some(n) => n
            .to_string()
            .parse::<T>()
            .map(Some)
            .map_err(|e| Error::field(key, e.to_string())),
    }
}

/// A code with a format: a text field, the semantic the type implies (the warning check and the
/// presentation of the client).
macro_rules! code_value {
    ($ty:ty, $semantic:expr) => {
        impl FieldValue for $ty {
            const KINDS: &'static [FieldKind] = &[FieldKind::String];
            fn field_meta(name: &str, label: &str) -> FieldMeta {
                let semantic: Option<FieldSemantic> = $semantic;
                match semantic {
                    Some(s) => FieldMeta::string(name, label).semantic(s),
                    None => FieldMeta::string(name, label),
                }
            }
            fn read_value(key: &str, v: Option<&Value>) -> Result<Option<Self>> {
                parse_text(key, v)
            }
            fn write_value(&self) -> Value {
                json_of(self)
            }
        }
        impl ColumnValue for $ty {
            const COL_TYPE: &'static str = "string";
        }
    };
}

code_value!(Edrpou, Some(FieldSemantic::Edrpou));
code_value!(Rnokpp, Some(FieldSemantic::Rnokpp));
code_value!(EdrpouOrRnokpp, Some(FieldSemantic::EdrpouOrRnokpp));
code_value!(IpnVat, Some(FieldSemantic::Ipn));
code_value!(Iban, Some(FieldSemantic::Iban));
code_value!(Bic, Some(FieldSemantic::Code));
code_value!(Mfo, None);
code_value!(Kved, None);
code_value!(Katottg, None);
// The code of a unit of measure by ДК 011-96 (КСПОВО): графа 5 розділу Б податкової накладної.
code_value!(Kspovo, Some(FieldSemantic::Code));
code_value!(PostalCode, None);
code_value!(Currency, None);
code_value!(DocNumber, None);
code_value!(TaxPeriod, None);
// The VIN codes or IMEI of the units in a goods row (пп. «е» п. 201.1 ПКУ).
code_value!(UnitCodes, None);
// A common fraction as a court writes it, `"1/3"` (ст. 183 СК): a text field where the accountant
// types «1/3»; a decimal is also read, exactly as written (`kernel::Fraction`).
code_value!(Fraction, None);

/// The code of a line of the form `F` (`"1010"`); a code that is not a line of the form is an
/// error.
impl<F: Form + 'static> FieldValue for FormLine<F> {
    const KINDS: &'static [FieldKind] = &[FieldKind::String];
    fn field_meta(name: &str, label: &str) -> FieldMeta {
        FieldMeta::string(name, label)
    }
    fn read_value(key: &str, v: Option<&Value>) -> Result<Option<Self>> {
        match value::text(key, key, v)? {
            None => Ok(None),
            Some(s) => FormLine::<F>::parse(&s)
                .map(Some)
                .map_err(|e| Error::field(key, e.to_string())),
        }
    }
    fn write_value(&self) -> Value {
        Value::String(self.to_string())
    }
}

/// A decimal with its rules (a percent, a share, hours): `FieldMeta::decimal`.
macro_rules! decimal_value {
    ($ty:ty, $semantic:expr) => {
        impl FieldValue for $ty {
            const KINDS: &'static [FieldKind] = &[FieldKind::Decimal];
            fn field_meta(name: &str, label: &str) -> FieldMeta {
                let semantic: Option<FieldSemantic> = $semantic;
                match semantic {
                    Some(s) => FieldMeta::decimal(name, label).semantic(s),
                    None => FieldMeta::decimal(name, label),
                }
            }
            fn read_value(key: &str, v: Option<&Value>) -> Result<Option<Self>> {
                parse_decimal(key, v)
            }
            fn write_value(&self) -> Value {
                json_of(self)
            }
        }
        impl ColumnValue for $ty {
            const COL_TYPE: &'static str = "decimal";
        }
    };
}

decimal_value!(Percent, Some(FieldSemantic::Percent));

/// графа 7 of a tax document: read as any decimal, written with at least 4 decimals
/// (`kernel::InvoicePrice::text`).
impl FieldValue for kernel::InvoicePrice {
    const KINDS: &'static [FieldKind] = &[FieldKind::Decimal];
    fn field_meta(name: &str, label: &str) -> FieldMeta {
        FieldMeta::decimal(name, label)
    }
    fn read_value(key: &str, v: Option<&Value>) -> Result<Option<Self>> {
        Ok(value::opt_decimal(key, v)?.map(kernel::InvoicePrice::of))
    }
    fn write_value(&self) -> Value {
        Value::String(self.text())
    }
}
decimal_value!(Discount, Some(FieldSemantic::Percent));
decimal_value!(PayPercent, Some(FieldSemantic::Percent));
decimal_value!(VatCreditCoef, Some(FieldSemantic::Percent));
decimal_value!(Share, None);
decimal_value!(Hours, None);
decimal_value!(DailyHours, None);

/// A decimal kept as given (calendar days with a fraction, staff units). It is read like
/// `Fields::get_decimal` without normalizing and written by the type's `Serialize`, which gives the
/// same JSON as a plain `Decimal` field.
macro_rules! plain_decimal_value {
    ($ty:ty) => {
        impl FieldValue for $ty {
            const KINDS: &'static [FieldKind] = &[FieldKind::Decimal];
            fn field_meta(name: &str, label: &str) -> FieldMeta {
                FieldMeta::decimal(name, label)
            }
            fn read_value(key: &str, v: Option<&Value>) -> Result<Option<Self>> {
                Ok(value::opt_decimal(key, v)?.map(<$ty>::new))
            }
            fn write_value(&self) -> Value {
                json_of(self)
            }
        }
        impl ColumnValue for $ty {
            const COL_TYPE: &'static str = "decimal";
        }
    };
}

plain_decimal_value!(FractionalDays);
plain_decimal_value!(StaffUnits);

/// An intermediate value with all its digits (an average headcount, a share before rounding). Its
/// metadata is `FieldMeta::decimal`, it is read like `Fields::get_decimal`, and its JSON is the
/// string of its digits, as a `Decimal` field writes it.
impl FieldValue for Exact {
    const KINDS: &'static [FieldKind] = &[FieldKind::Decimal];
    fn field_meta(name: &str, label: &str) -> FieldMeta {
        FieldMeta::decimal(name, label)
    }
    fn read_value(key: &str, v: Option<&Value>) -> Result<Option<Self>> {
        Ok(value::opt_decimal(key, v)?.map(Exact::new))
    }
    fn write_value(&self) -> Value {
        json_of(self)
    }
}

impl ColumnValue for Exact {
    const COL_TYPE: &'static str = "decimal";
}

/// A whole number with its meaning (days, a day of the month, a year, a month, a term in months):
/// `FieldMeta::int`.
macro_rules! int_value {
    ($ty:ty, $semantic:expr) => {
        impl FieldValue for $ty {
            const KINDS: &'static [FieldKind] = &[FieldKind::Int];
            fn field_meta(name: &str, label: &str) -> FieldMeta {
                let semantic: Option<FieldSemantic> = $semantic;
                match semantic {
                    Some(s) => FieldMeta::int(name, label).semantic(s),
                    None => FieldMeta::int(name, label),
                }
            }
            fn read_value(key: &str, v: Option<&Value>) -> Result<Option<Self>> {
                parse_int(key, v)
            }
            fn write_value(&self) -> Value {
                json_of(self)
            }
        }
        impl ColumnValue for $ty {
            const COL_TYPE: &'static str = "int";
        }
    };
}

int_value!(Days, None);
int_value!(WorkingDays, None);
int_value!(DayOfMonth, None);
int_value!(Year, Some(FieldSemantic::Year));
int_value!(Month, None);
int_value!(Months, None);

/// An amount on one side of VAT ([`NetAmount`] excludes it, [`GrossAmount`] includes it). It works
/// as an amount field, resource and column, and its JSON is that of [`Amount`].
macro_rules! vat_side_value {
    ($ty:ty) => {
        impl FieldValue for $ty {
            const KINDS: &'static [FieldKind] = &[FieldKind::Amount];
            fn field_meta(name: &str, label: &str) -> FieldMeta {
                FieldMeta::amount(name, label)
            }
            fn read_value(key: &str, v: Option<&Value>) -> Result<Option<Self>> {
                Ok(value::opt_amount(key, v)?.map(<$ty>::from_amount))
            }
            fn write_value(&self) -> Value {
                self.amount().write_value()
            }
        }
        impl ColumnValue for $ty {
            const COL_TYPE: &'static str = "amount";
            fn blank_in_flow(&self) -> bool {
                self.is_zero()
            }
        }
        impl ResourceValue for $ty {
            const KIND: ResourceKind = ResourceKind::Amount;
            fn put(&self, mv: RegMovement, name: &str) -> RegMovement {
                mv.amount(name, self.amount())
            }
            fn get(row: &RegRow, name: &str) -> crate::error::Result<Self> {
                Ok(<$ty>::from_amount(row.amount(name)?))
            }
        }
    };
}

vat_side_value!(NetAmount);
vat_side_value!(GrossAmount);

/// Days as a whole resource (a balance of vacation days, a count of days of a period).
macro_rules! days_resource {
    ($ty:ty) => {
        impl ResourceValue for $ty {
            const KIND: ResourceKind = ResourceKind::Int;
            fn put(&self, mv: RegMovement, name: &str) -> RegMovement {
                mv.int(name, self.get())
            }
            fn get(row: &RegRow, name: &str) -> crate::error::Result<Self> {
                Ok(<$ty>::new(row.int(name)?))
            }
        }
    };
}

days_resource!(Days);
days_resource!(WorkingDays);

/// Calendar days with a fraction as a quantity resource (scale 3: the balances of the vacation
/// rights, `hr.vacation_days`).
impl ResourceValue for FractionalDays {
    const KIND: ResourceKind = ResourceKind::Qty;
    fn put(&self, mv: RegMovement, name: &str) -> RegMovement {
        mv.qty(name, self.to_qty())
    }
    fn get(row: &RegRow, name: &str) -> crate::error::Result<Self> {
        Ok(FractionalDays::from_qty(row.qty(name)?))
    }
}

/// The value of a resource of a movement from the value objects it is kept as: the sides of VAT
/// as an amount, days as a whole number.
impl From<NetAmount> for ResValue {
    fn from(v: NetAmount) -> Self {
        ResValue::Amount(v.amount())
    }
}

impl From<GrossAmount> for ResValue {
    fn from(v: GrossAmount) -> Self {
        ResValue::Amount(v.amount())
    }
}

impl From<Days> for ResValue {
    fn from(v: Days) -> Self {
        ResValue::Int(v.get())
    }
}

impl From<WorkingDays> for ResValue {
    fn from(v: WorkingDays) -> Self {
        ResValue::Int(v.get())
    }
}

/// The currency of a dimension (`DimFormat::Currency`: the letter code of ISO 4217).
impl DimValue for Currency {
    fn dim_def(name: &str, label: &str) -> DimDef {
        DimDef::code(name, label, DimFormat::Currency)
    }
    fn dim_text(&self) -> String {
        self.to_string()
    }
    fn from_dim(key: &str, text: Option<&str>) -> Result<Option<Self>> {
        match text.filter(|t| !t.is_empty()) {
            None => Ok(None),
            Some(t) => Currency::parse(t)
                .map(Some)
                .map_err(|e| Error::field(key, e.to_string())),
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn codes_are_parsed_by_their_type() {
        assert_eq!(
            Edrpou::read_value("edrpou", Some(&json!(""))).unwrap(),
            None
        );
        let err = Edrpou::read_value("edrpou", Some(&json!("1234")))
            .unwrap_err()
            .to_string();
        assert!(!err.is_empty());
        let c = Currency::read_value("currency", Some(&json!("usd")))
            .unwrap()
            .unwrap();
        assert_eq!(c, Currency::USD);
        assert_eq!(c.write_value(), json!("USD"));
        assert_eq!(
            Edrpou::field_meta("code", "Код").semantic,
            Some(FieldSemantic::Edrpou)
        );
    }

    #[test]
    fn numbers_are_read_as_fields_read_them_and_checked_by_their_type() {
        let p = Percent::read_value("rate", Some(&json!("1,5")))
            .unwrap()
            .unwrap();
        assert_eq!(p, "1.5".parse().unwrap());
        assert_eq!(
            Percent::read_value("rate", Some(&json!(true)))
                .unwrap_err()
                .to_string(),
            "Поле «rate»: очікується число"
        );
        assert!(Discount::read_value("discount", Some(&json!(150))).is_err());
        assert!(
            Share::read_value("share", Some(&json!("0,25")))
                .unwrap()
                .is_some()
        );
        assert!(Share::read_value("share", Some(&json!("2"))).is_err());
        // A deduction share as a common fraction; a decimal is read exactly
        let third = Fraction::read_value("share", Some(&json!("1/3")))
            .unwrap()
            .unwrap();
        assert_eq!(third.write_value(), json!("1/3"));
        assert_eq!(
            Fraction::read_value("share", Some(&json!(0.25)))
                .unwrap()
                .unwrap()
                .write_value(),
            json!("1/4")
        );
        assert!(Fraction::read_value("share", Some(&json!("4/3"))).is_err());
        assert_eq!(
            Fraction::read_value("share", Some(&json!(""))).unwrap(),
            None
        );
        let d = Days::read_value("days", Some(&json!("14")))
            .unwrap()
            .unwrap();
        assert_eq!(d.write_value(), json!(14));
        assert!(DayOfMonth::read_value("day", Some(&json!(32))).is_err());
        let net = NetAmount::read_value("amount", Some(&json!("100,5")))
            .unwrap()
            .unwrap();
        assert_eq!(net.write_value(), json!("100.50"));
    }

    #[test]
    fn plain_decimals_keep_the_json_of_a_decimal_field() {
        // The days stay as given (`-3.50` stays), the staff units lose trailing zeros.
        let d = FractionalDays::read_value("days", Some(&json!("-3,50")))
            .unwrap()
            .unwrap();
        assert_eq!(d.write_value(), json!("-3.50"));
        assert_eq!(
            FractionalDays::read_value("days", Some(&json!(""))).unwrap(),
            None
        );
        let u = StaffUnits::read_value("units", Some(&json!(1.50)))
            .unwrap()
            .unwrap();
        assert_eq!(u.write_value(), json!("1.5"));
        assert!(StaffUnits::read_value("units", Some(&json!("x"))).is_err());
    }
}

/// The two values of a fixed asset (`kernel::TaxCost`, `kernel::BookCost`) as amount resources of a
/// register. The fixed asset tax register keeps both for an asset held for sale, and the types keep
/// them from being swapped on the way in or out.
macro_rules! asset_value_resource {
    ($ty:ty) => {
        impl ResourceValue for $ty {
            const KIND: ResourceKind = ResourceKind::Amount;
            fn put(&self, mv: RegMovement, name: &str) -> RegMovement {
                mv.amount(name, self.amount())
            }
            fn get(row: &RegRow, name: &str) -> crate::error::Result<Self> {
                Ok(<$ty>::new(row.amount(name)?))
            }
        }
    };
}

asset_value_resource!(kernel::TaxCost);
asset_value_resource!(kernel::BookCost);
