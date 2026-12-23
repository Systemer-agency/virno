//! Typed values for the fields of the generated form structures, by the format of their XSD type
//! ([`FieldKind`]), and the plumbing between a structure and [`FormData`].
//!
//! | XSD | Type | How a module makes it |
//! |---|---|---|
//! | `DGdecimal0` | [`Dec0`] | [`Dec0::round_uah`], [`Dec0::thousands`], [`Dec0::exact`], from an integer |
//! | `DGdecimal1` | [`Dec1`] | [`Dec1::thousands`], [`Dec1::exact`] |
//! | `DGdecimal2`, `DGdecimal2_P` | [`Dec2`] | from [`Amount`], [`Dec2::exact`] |
//! | `DGdecimal3` … `DGdecimal8`, `DGpercentAlloc` | [`Fixed<N>`] | [`Fixed::round`], [`Fixed::exact`] |
//! | `xs:decimal` | [`Number`] | from `Qty`, `Price`, `Rate`, `Amount`, `Decimal` |
//! | integer built-ins | [`Int`] | from an integer; [`Int::code`] for a code of digits |
//! | `DGDate` | [`NaiveDate`] | |
//! | `DGchk` | `bool` | `true` writes `1`, `false` leaves the field out |
//! | anything else | `String` | |
//!
//! `regforms` itself never rounds: the constructors that round are named after their rule and
//! called by the module that computes the form. A value keeps the decimal the module gave it, so a
//! structure writes into [`FormData`] exactly what `data.set` would write (the same [`FieldValue`],
//! the same XML, the same JSON of the preview).

use std::collections::BTreeMap;
use std::marker::PhantomData;

use chrono::NaiveDate;
use kernel::{Amount, Price, Qty, Rate};
use rust_decimal::{Decimal, RoundingStrategy};

use crate::document::{FormData, Issue, IssueSource};
use crate::values::FieldValue;
use crate::xsd::FieldKind;

/// Digits after the decimal point of a value written as is (`1.50` → 1).
fn scale_of(d: Decimal) -> u32 {
    d.normalize().scale()
}

fn number_of(v: &FieldValue) -> Result<Decimal, String> {
    match v {
        FieldValue::Number(d) => Ok(*d),
        FieldValue::Text(t) => t
            .trim()
            .parse()
            .map_err(|_| format!("очікувалося число, а передано «{t}»")),
        FieldValue::Flag(_) | FieldValue::Date(_) => {
            Err(format!("очікувалося число, а передано {}", describe(v)))
        }
    }
}

fn describe(v: &FieldValue) -> String {
    match v {
        FieldValue::Text(t) => format!("«{t}»"),
        FieldValue::Number(d) => format!("«{d}»"),
        FieldValue::Date(d) => format!("дату {}", d.format("%d.%m.%Y")),
        FieldValue::Flag(b) => format!("відмітку {b}"),
    }
}

/// A value of a field of a form structure: how it is written into [`FormData`] and read back.
pub trait Value: Sized + Clone + Default {
    /// The value as a module would have put it with `FormData::set`.
    fn to_value(&self) -> FieldValue;
    /// The value of a field of [`FormData`] (the parsed file, the data of a module).
    fn from_value(v: &FieldValue) -> Result<Self, String>;
}

macro_rules! decimal_value {
    ($(#[$doc:meta])* $name:ident, $places:expr, $what:literal) => {
        $(#[$doc])*
        ///
        ///
        /// Serialized as the plain decimal. Sums, differences and negations of values in a format
        /// stay in that format (no rounding).
        #[derive(
            Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, serde::Serialize,
        )]
        #[serde(transparent)]
        #[repr(transparent)]
        pub struct $name(Decimal);

        impl $name {
            /// Zero.
            pub const ZERO: $name = $name(Decimal::ZERO);

            /// Whether the value is zero.
            pub fn is_zero(self) -> bool {
                self.0.is_zero()
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                self.0.fmt(f)
            }
        }

        impl std::ops::Add for $name {
            type Output = $name;
            fn add(self, rhs: $name) -> $name {
                $name(self.0 + rhs.0)
            }
        }

        impl std::ops::AddAssign for $name {
            fn add_assign(&mut self, rhs: $name) {
                self.0 += rhs.0;
            }
        }

        impl std::ops::SubAssign for $name {
            fn sub_assign(&mut self, rhs: $name) {
                self.0 -= rhs.0;
            }
        }

        impl std::ops::Sub for $name {
            type Output = $name;
            fn sub(self, rhs: $name) -> $name {
                $name(self.0 - rhs.0)
            }
        }

        impl std::ops::Neg for $name {
            type Output = $name;
            fn neg(self) -> $name {
                $name(-self.0)
            }
        }

        impl std::iter::Sum for $name {
            fn sum<I: Iterator<Item = $name>>(iter: I) -> $name {
                iter.fold($name::ZERO, |a, b| a + b)
            }
        }

        impl $name {
            /// Digits after the decimal point the format allows.
            pub const PLACES: u32 = $places;

            /// The value when it has no more than [`Self::PLACES`] decimals (no rounding).
            pub fn exact(value: Decimal) -> Option<Self> {
                (scale_of(value) <= Self::PLACES).then_some($name(value))
            }

            /// The decimal as the module gave it.
            pub fn decimal(self) -> Decimal {
                self.0
            }
        }

        impl Value for $name {
            fn to_value(&self) -> FieldValue {
                FieldValue::Number(self.0)
            }

            fn from_value(v: &FieldValue) -> Result<Self, String> {
                let d = number_of(v)?;
                Self::exact(d).ok_or_else(|| format!(concat!($what, " — значення {} має забагато знаків після крапки"), d))
            }
        }

        impl From<i64> for $name {
            fn from(v: i64) -> Self {
                $name(Decimal::from(v))
            }
        }

        impl From<i32> for $name {
            fn from(v: i32) -> Self {
                $name(Decimal::from(v))
            }
        }

        impl From<u32> for $name {
            fn from(v: u32) -> Self {
                $name(Decimal::from(v))
            }
        }
    };
}

decimal_value!(
    /// `DGdecimal0`: a whole number, that is, whole hryvnias in tax returns and whole thousands of
    /// hryvnias in the financial statements (forms 1–5).
    Dec0,
    0,
    "ціле число"
);

decimal_value!(
    /// `DGdecimal1`: one decimal place, for thousands of hryvnias in forms 1-м, 2-м, 1-мс, 2-мс.
    Dec1,
    1,
    "число з одним десятковим знаком"
);

decimal_value!(
    /// `DGdecimal2`, `DGdecimal2_P`: hryvnias with kopecks.
    Dec2,
    2,
    "сума в гривнях з копійками"
);

impl Dec0 {
    /// Whole hryvnias, half away from zero ([`crate::round_uah`]: п. 4 розд. III Порядку
    /// заповнення декларації з ПДВ, наказ МФУ № 21, «за загальними правилами округлення»).
    pub fn round_uah(value: impl Into<Decimal>) -> Self {
        Dec0(crate::rounding::round_uah(value.into()))
    }

    /// Whole thousands of hryvnias, half away from zero ([`crate::to_units`] with the step 1000:
    /// forms 1–5, НП(С)БО 1).
    pub fn thousands(value: Decimal) -> Self {
        Dec0(crate::rounding::to_units(value, crate::rounding::THOUSAND))
    }
}

impl Dec1 {
    /// Thousands of hryvnias with one decimal, half away from zero ([`crate::to_units`] with the
    /// step 100: forms 1-м, 2-м, 1-мс, 2-мс, НП(С)БО 25).
    pub fn thousands(value: Decimal) -> Self {
        Dec1(crate::rounding::to_units(value, Decimal::from(100)))
    }
}

impl From<Amount> for Dec2 {
    fn from(v: Amount) -> Self {
        Dec2(v.decimal())
    }
}

/// `DGdecimal3` … `DGdecimal8` (exactly `N` decimals: areas in hectares, shares of a month,
/// rates of local taxes) and `DGpercentAlloc` (`N` = 2). The file shows `N` decimals.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
#[repr(transparent)]
pub struct Fixed<const N: u32>(Decimal);

impl<const N: u32> Fixed<N> {
    /// Rounds to `N` decimals, half away from zero.
    pub fn round(value: Decimal) -> Self {
        Fixed(value.round_dp_with_strategy(N, RoundingStrategy::MidpointAwayFromZero))
    }

    /// The value when it has no more than `N` decimals (no rounding).
    pub fn exact(value: Decimal) -> Option<Self> {
        (scale_of(value) <= N).then_some(Fixed(value))
    }

    pub fn decimal(self) -> Decimal {
        self.0
    }
}

impl<const N: u32> Value for Fixed<N> {
    fn to_value(&self) -> FieldValue {
        FieldValue::Number(self.0)
    }

    fn from_value(v: &FieldValue) -> Result<Self, String> {
        let d = number_of(v)?;
        Self::exact(d).ok_or_else(|| format!("число {d} має більше {N} знаків після крапки"))
    }
}

impl<const N: u32> From<i64> for Fixed<N> {
    fn from(v: i64) -> Self {
        Fixed(Decimal::from(v))
    }
}

/// `xs:decimal` without a format from `common_types.xsd`: quantities and prices (the package says
/// how many decimals: `FieldSpec::ty`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
#[repr(transparent)]
pub struct Number(Decimal);

impl Number {
    pub fn decimal(self) -> Decimal {
        self.0
    }
}

impl Value for Number {
    fn to_value(&self) -> FieldValue {
        FieldValue::Number(self.0)
    }

    fn from_value(v: &FieldValue) -> Result<Self, String> {
        number_of(v).map(Number)
    }
}

impl From<Decimal> for Number {
    fn from(v: Decimal) -> Self {
        Number(v)
    }
}

impl From<Qty> for Number {
    fn from(v: Qty) -> Self {
        Number(v.decimal())
    }
}

impl From<Price> for Number {
    fn from(v: Price) -> Self {
        Number(v.decimal())
    }
}

impl From<Rate> for Number {
    fn from(v: Rate) -> Self {
        Number(v.decimal())
    }
}

impl From<Amount> for Number {
    fn from(v: Amount) -> Self {
        Number(v.decimal())
    }
}

impl From<i64> for Number {
    fn from(v: i64) -> Self {
        Number(Decimal::from(v))
    }
}

/// An integer field (`xs:integer`, `xs:nonNegativeInteger`, `DGInom`, `DGHNPDV` …): a count or a
/// number, or a code of digits (ІПН, ZIP, КОАТУУ) that keeps its leading zeros.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Int {
    Num(i64),
    /// Written verbatim; that it holds only digits is checked when the file is written and by the
    /// XSD (a code comes from the card or a catalog, and its error names the field).
    Code(String),
}

impl Int {
    /// A code of digits as it is written in the card (`«01001»`).
    pub fn code(digits: impl Into<String>) -> Self {
        Int::Code(digits.into())
    }
}

impl Default for Int {
    fn default() -> Self {
        Int::Num(0)
    }
}

impl Value for Int {
    fn to_value(&self) -> FieldValue {
        match self {
            Int::Num(n) => FieldValue::Number(Decimal::from(*n)),
            Int::Code(s) => FieldValue::Text(s.clone()),
        }
    }

    fn from_value(v: &FieldValue) -> Result<Self, String> {
        match v {
            FieldValue::Text(t) => Ok(Int::Code(t.clone())),
            FieldValue::Number(d) if d.fract().is_zero() => Ok(i64::try_from(*d)
                .map(Int::Num)
                .unwrap_or_else(|_| Int::Code(d.normalize().to_string()))),
            other @ (FieldValue::Number(_) | FieldValue::Date(_) | FieldValue::Flag(_)) => Err(
                format!("очікувалося ціле число, а передано {}", describe(other)),
            ),
        }
    }
}

macro_rules! int_from {
    ($($t:ty),*) => {$(
        impl From<$t> for Int {
            fn from(v: $t) -> Self {
                Int::Num(i64::from(v))
            }
        }
    )*};
}
int_from!(u8, u16, u32, i32, i64);

impl From<usize> for Int {
    fn from(v: usize) -> Self {
        i64::try_from(v)
            .map(Int::Num)
            .unwrap_or_else(|_| Int::Code(v.to_string()))
    }
}

impl Value for String {
    fn to_value(&self) -> FieldValue {
        FieldValue::Text(self.clone())
    }

    fn from_value(v: &FieldValue) -> Result<Self, String> {
        // The way `values::format` writes a value into a text field.
        Ok(match v {
            FieldValue::Text(s) => s.clone(),
            FieldValue::Number(d) => d.normalize().to_string(),
            FieldValue::Date(d) => d.format("%d%m%Y").to_string(),
            FieldValue::Flag(true) => "1".into(),
            FieldValue::Flag(false) => String::new(),
        })
    }
}

impl Value for NaiveDate {
    fn to_value(&self) -> FieldValue {
        FieldValue::Date(*self)
    }

    fn from_value(v: &FieldValue) -> Result<Self, String> {
        match v {
            FieldValue::Date(d) => Ok(*d),
            FieldValue::Text(s) => NaiveDate::parse_from_str(s, "%d%m%Y")
                .map_err(|_| format!("очікувалася дата ддммрррр, а передано «{s}»")),
            other @ (FieldValue::Number(_) | FieldValue::Flag(_)) => {
                Err(format!("очікувалася дата, а передано {}", describe(other)))
            }
        }
    }
}

impl Value for bool {
    fn to_value(&self) -> FieldValue {
        FieldValue::Flag(*self)
    }

    fn from_value(v: &FieldValue) -> Result<Self, String> {
        match v {
            FieldValue::Flag(b) => Ok(*b),
            FieldValue::Number(d) if *d == Decimal::ONE => Ok(true),
            FieldValue::Text(s) if s == "1" => Ok(true),
            FieldValue::Text(s) if s.is_empty() => Ok(false),
            other @ (FieldValue::Number(_) | FieldValue::Text(_) | FieldValue::Date(_)) => Err(
                format!("відмітка має значення 1, а передано {}", describe(other)),
            ),
        }
    }
}

/// A column of a table of the form (an element with the attribute `ROWNUM`): the values by
/// row number, from 1. Rows may be sparse, as in the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Column<T>(BTreeMap<u32, T>);

impl<T> Default for Column<T> {
    fn default() -> Self {
        Column(BTreeMap::new())
    }
}

impl<T> Column<T> {
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets the cell of row `row` (from 1).
    pub fn set(&mut self, row: u32, value: impl Into<T>) -> &mut Self {
        self.0.insert(row, value.into());
        self
    }

    pub fn get(&self, row: u32) -> Option<&T> {
        self.0.get(&row)
    }

    /// The cells in the order of rows.
    pub fn iter(&self) -> impl Iterator<Item = (u32, &T)> {
        self.0.iter().map(|(r, v)| (*r, v))
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Number of filled cells.
    pub fn len(&self) -> usize {
        self.0.len()
    }
}

impl<T> FromIterator<(u32, T)> for Column<T> {
    fn from_iter<I: IntoIterator<Item = (u32, T)>>(iter: I) -> Self {
        Column(iter.into_iter().collect())
    }
}

/// How a field of a form structure goes into [`FormData`] and back: an optional field
/// (`Option`), a required one (the value itself), a mark (`bool`) or a column ([`Column`]).
pub trait Slot: Sized + Default {
    fn write(&self, data: &mut FormData, tag: &str);
    /// `Ok(None)` if a required field is absent.
    fn read(data: &FormData, tag: &str) -> Result<Option<Self>, String>;
}

fn single<'a>(data: &'a FormData, tag: &str) -> Result<Option<&'a FieldValue>, String> {
    if data.rows.contains_key(tag) {
        return Err(format!(
            "Поле {tag} не є колонкою таблиці: рядки для нього не заповнюються"
        ));
    }
    Ok(data.values.get(tag))
}

impl<T: Value> Slot for Option<T> {
    fn write(&self, data: &mut FormData, tag: &str) {
        if let Some(v) = self {
            data.set(tag, v.to_value());
        }
    }

    fn read(data: &FormData, tag: &str) -> Result<Option<Self>, String> {
        match single(data, tag)? {
            Some(v) => T::from_value(v).map(|v| Some(Some(v))),
            None => Ok(Some(None)),
        }
    }
}

impl Slot for bool {
    fn write(&self, data: &mut FormData, tag: &str) {
        if *self {
            data.set(tag, true);
        }
    }

    fn read(data: &FormData, tag: &str) -> Result<Option<Self>, String> {
        match single(data, tag)? {
            Some(v) => bool::from_value(v).map(Some),
            None => Ok(Some(false)),
        }
    }
}

impl<T: Value> Slot for Column<T> {
    fn write(&self, data: &mut FormData, tag: &str) {
        for (r, v) in &self.0 {
            data.cell(tag, *r, v.to_value());
        }
    }

    fn read(data: &FormData, tag: &str) -> Result<Option<Self>, String> {
        if data.values.contains_key(tag) {
            return Err(format!(
                "Поле {tag} — колонка таблиці: заповнюйте його в рядках"
            ));
        }
        let Some(rows) = data.rows.get(tag) else {
            return Ok(Some(Column::default()));
        };
        rows.iter()
            .map(|(r, v)| {
                T::from_value(v)
                    .map(|v| (*r, v))
                    .map_err(|e| format!("рядок таблиці {r}: {e}"))
            })
            .collect::<Result<Column<T>, String>>()
            .map(Some)
    }
}

macro_rules! required_slot {
    ($($t:ty),*) => {$(
        impl Slot for $t {
            fn write(&self, data: &mut FormData, tag: &str) {
                data.set(tag, self.to_value());
            }

            fn read(data: &FormData, tag: &str) -> Result<Option<Self>, String> {
                single(data, tag)?.map(<$t>::from_value).transpose()
            }
        }
    )*};
}
required_slot!(String, NaiveDate, Int, Dec0, Dec1, Dec2, Number);

impl<const N: u32> Slot for Fixed<N> {
    fn write(&self, data: &mut FormData, tag: &str) {
        data.set(tag, self.to_value());
    }

    fn read(data: &FormData, tag: &str) -> Result<Option<Self>, String> {
        single(data, tag)?.map(Self::from_value).transpose()
    }
}

/// A field of the generated description of a form ([`Form::FIELDS`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FieldDesc {
    pub tag: &'static str,
    pub kind: FieldKind,
    /// `minOccurs ≥ 1` along the whole path, not in a choice.
    pub required: bool,
    /// A column of a table (`ROWNUM`).
    pub column: bool,
}

/// The codes of the forms that one structure serves (the J… editions for legal entities and the F…
/// editions for individuals have the same body, as do some editions of an annex).
pub trait FormCode: Copy + 'static {
    const ALL: &'static [Self];
    fn as_str(self) -> &'static str;

    fn parse(code: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|c| c.as_str() == code)
    }
}

/// A form structure generated from its XSD.
pub trait Form: Sized {
    type Code: FormCode;
    /// The body fields in XSD order.
    const FIELDS: &'static [FieldDesc];

    /// Writes the fields into `data`: `None`, an empty column and a `false` mark are left out
    /// (the standard fields among them are then filled from the card, [`crate::autofill`]).
    fn write(&self, data: &mut FormData);

    /// Reads the structure from `data` of one of its codes: every tag must belong to the form,
    /// every required field must be present, every value must fit its type.
    fn read(data: &FormData) -> Result<Self, Vec<Issue>>;

    /// The data of the form `code`.
    fn into_data(self, code: Self::Code) -> FormData {
        let mut d = FormData::new(code.as_str());
        self.write(&mut d);
        d
    }
}

/// Collects the problems of [`Form::read`] (generated code).
#[doc(hidden)]
pub struct Reader<'a> {
    data: &'a FormData,
    pub issues: Vec<Issue>,
}

impl<'a> Reader<'a> {
    pub fn new<C: FormCode>(data: &'a FormData, fields: &[FieldDesc]) -> Self {
        let mut issues = Vec::new();
        let code = data.code.as_str();
        if C::parse(code).is_none() {
            let codes: Vec<&str> = C::ALL.iter().map(|c| c.as_str()).collect();
            issues.push(Issue::error(
                IssueSource::Data,
                code,
                format!(
                    "Дані форми {code} не відповідають структурі форм {}",
                    codes.join(", ")
                ),
            ));
        }
        let tags: std::collections::BTreeSet<&String> =
            data.values.keys().chain(data.rows.keys()).collect();
        for tag in tags {
            if !fields.iter().any(|f| f.tag == tag.as_str()) {
                issues.push(
                    Issue::error(
                        IssueSource::Data,
                        code,
                        format!("Поле {tag} не передбачене формою {code} (XSD)"),
                    )
                    .at(tag),
                );
            }
        }
        // A required column (`minOccurs ≥ 1`) has at least one row.
        for f in fields.iter().filter(|f| f.required && f.column) {
            if data.rows.get(f.tag).is_none_or(|r| r.is_empty()) && !data.values.contains_key(f.tag)
            {
                issues.push(
                    Issue::error(
                        IssueSource::Data,
                        code,
                        format!(
                            "Поле {} обов'язкове у формі {code}, але не заповнене в жодному рядку",
                            f.tag
                        ),
                    )
                    .at(f.tag),
                );
            }
        }
        Reader { data, issues }
    }

    pub fn field<S: Slot>(&mut self, tag: &str) -> S {
        let code = self.data.code.as_str();
        match S::read(self.data, tag) {
            Ok(Some(v)) => v,
            Ok(None) => {
                self.issues.push(
                    Issue::error(
                        IssueSource::Data,
                        code,
                        format!("Поле {tag} обов'язкове у формі {code}, але не заповнене"),
                    )
                    .at(tag),
                );
                S::default()
            }
            Err(e) => {
                self.issues.push(
                    Issue::error(IssueSource::Data, code, format!("Поле {tag}: {e}")).at(tag),
                );
                S::default()
            }
        }
    }

    pub fn finish<T>(self, value: T) -> Result<T, Vec<Issue>> {
        if self.issues.is_empty() {
            Ok(value)
        } else {
            Err(self.issues)
        }
    }
}

/// An XSD tag of a field common to many forms (the standard fields of [`crate::autofill`]) with the
/// type of its value: the generator checks that every XSD with the tag gives it this type.
#[repr(transparent)]
pub struct Tag<T> {
    name: &'static str,
    ty: PhantomData<fn() -> T>,
}

impl<T> Clone for Tag<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> Copy for Tag<T> {}

impl<T> PartialEq for Tag<T> {
    fn eq(&self, other: &Self) -> bool {
        self.name == other.name
    }
}

impl<T> Eq for Tag<T> {}

impl<T> std::fmt::Debug for Tag<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Tag({})", self.name)
    }
}

impl<T> Tag<T> {
    pub const fn new(name: &'static str) -> Self {
        Tag {
            name,
            ty: PhantomData,
        }
    }

    pub const fn name(self) -> &'static str {
        self.name
    }
}

impl FormData {
    /// Sets the standard field `tag` (typed: [`Tag`]).
    pub fn put<T: Value>(&mut self, tag: Tag<T>, value: T) -> &mut Self {
        self.set(tag.name(), value.to_value())
    }

    /// The standard field `tag` is set (any value, even an empty one).
    pub fn has<T>(&self, tag: Tag<T>) -> bool {
        self.is_set(tag.name())
    }
}
