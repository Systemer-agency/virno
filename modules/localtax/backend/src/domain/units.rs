//! Physical measures of the objects of local taxes: an area in square metres or hectares, a mass of
//! emissions in tonnes, a volume of water in cubic metres ([`Measure<U>`]), the rate of the water
//! rent per V м³ ([`WaterRate`]) and the НГО of a unit of area ([`Valuation`]). A measure in one
//! unit cannot be added to a measure in another, and a rate applies only to its own measure: a plot
//! area in hectares is never multiplied by an НГО per square metre without converting it with
//! [`Measure::to_sqm`] / [`Measure::to_ha`].
//!
//! The values are exact numbers ([`Exact`]) kept as given (the number from the card or the
//! document); the fields read and write them as decimals.
//!
//! ```
//! use kernel::Exact;
//! use mod_localtax::domain::units::{Hectares, PerTonne, SquareMeters, Tonnes};
//! use rust_decimal_macros::dec;
//! let plot = Hectares::new(Exact::new(dec!(1.5)));
//! assert_eq!(
//!     plot.to_sqm() + SquareMeters::new(Exact::new(dec!(500))),
//!     SquareMeters::new(Exact::new(dec!(15500)))
//! );
//! let tax = PerTonne::new(Exact::new(dec!(30))).of(Tonnes::new(Exact::new(dec!(2))));
//! assert_eq!(tax.decimal(), dec!(60));
//! ```
//!
//! An area in hectares cannot be added to one in square metres, and a rate per tonne cannot be
//! applied to cubic metres:
//!
//! ```compile_fail
//! use mod_localtax::domain::units::{Hectares, SquareMeters};
//! let _ = Hectares::ZERO + SquareMeters::ZERO;
//! ```
//!
//! ```compile_fail
//! use mod_localtax::domain::units::{CubicMeters, PerTonne};
//! let _ = PerTonne::new(kernel::Exact::ZERO).of(CubicMeters::ZERO);
//! ```

use std::cmp::Ordering;
use std::fmt;
use std::marker::PhantomData;
use std::ops::{Add, AddAssign, Sub};

use engine::fields::value;
use engine::meta::{FieldKind, FieldMeta};
use engine::typed::{ColumnValue, FieldValue};
use kernel::Exact;
use serde_json::Value;

/// A unit of a [`Measure`].
pub trait Unit: 'static {
    /// The unit's symbol in messages: «т», «м³».
    const SIGN: &'static str;
}

/// Square metres (кв. м).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Sqm {}
/// Hectares (га).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Ha {}
/// Tonnes (т): the emissions of the environmental tax.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Tonne {}
/// Cubic metres (м³): the water of the rent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CubicMeter {}

impl Unit for Sqm {
    const SIGN: &'static str = "кв. м";
}
impl Unit for Ha {
    const SIGN: &'static str = "га";
}
impl Unit for Tonne {
    const SIGN: &'static str = "т";
}
impl Unit for CubicMeter {
    const SIGN: &'static str = "м³";
}

/// A whole number as an exact value (a count of days or months).
pub fn int(n: i64) -> Exact {
    Exact::new(n.into())
}

/// `a / b`. The module divides only by counts and constants (days in a month, 12 months, months
/// held, 100), which are never zero where it divides; a zero divisor gives zero.
pub fn exact_div(a: Exact, b: Exact) -> Exact {
    // saturate: the divisor is a positive unit of measure
    a.checked_div(b).unwrap_or(Exact::ZERO)
}

/// Rounds an exact value to `dp` digits, half away from zero. This is the engine's rule
/// (`kernel::Rounding`), applied to the digits a form keeps for values that are not amounts: the
/// share of a month (4 digits), the НГО of a unit of area (2 digits), the area of a declarant (4
/// digits).
pub fn round_dp(e: Exact, dp: u32) -> Exact {
    Exact::new(
        e.decimal()
            .round_dp_with_strategy(dp, rust_decimal::RoundingStrategy::MidpointAwayFromZero),
    )
}

/// The metadata field kinds of a measure or rate field: a number with a decimal point (the kinds of
/// `kernel::Percent`, also a decimal field).
const NUMBER: &[FieldKind] = <kernel::Percent as FieldValue>::KINDS;

/// The value of a decimal field as an exact number, as `Fields::opt_decimal` reads it.
fn read_exact(key: &str, v: Option<&Value>) -> engine::Result<Option<Exact>> {
    Ok(value::opt_decimal(key, v)?.map(Exact::new))
}

/// The JSON of an exact number in a decimal field (as `Fields::put` writes a decimal).
fn write_exact(e: Exact) -> Value {
    e.decimal().write_value()
}

/// Square metres in a hectare.
fn sqm_per_ha() -> Exact {
    int(10_000)
}

/// A quantity of the unit `U`.
#[repr(transparent)]
pub struct Measure<U> {
    value: Exact,
    _u: PhantomData<fn() -> U>,
}

pub type SquareMeters = Measure<Sqm>;
pub type Hectares = Measure<Ha>;
pub type Tonnes = Measure<Tonne>;
pub type CubicMeters = Measure<CubicMeter>;

impl<U> Measure<U> {
    pub const ZERO: Self = Measure {
        value: Exact::ZERO,
        _u: PhantomData,
    };

    pub fn new(value: Exact) -> Self {
        Measure {
            value,
            _u: PhantomData,
        }
    }

    /// The number of units.
    pub fn value(self) -> Exact {
        self.value
    }

    pub fn is_zero(self) -> bool {
        self.value.is_zero()
    }

    /// Above zero.
    pub fn is_positive(self) -> bool {
        self.value > Exact::ZERO
    }

    pub fn min(self, other: Self) -> Self {
        self.value.min_of(other.value).into()
    }

    pub fn max(self, other: Self) -> Self {
        self.value.max_of(other.value).into()
    }

    /// The number as the accountant reads it in a message (`570`, `0.85`).
    pub fn normalize(self) -> Exact {
        Exact::new(self.value.decimal().normalize())
    }
}

impl<U> From<Exact> for Measure<U> {
    fn from(value: Exact) -> Self {
        Measure::new(value)
    }
}

impl Measure<Ha> {
    /// The area in square metres (1 га = 10 000 кв. м).
    pub fn to_sqm(self) -> Measure<Sqm> {
        (self.value * sqm_per_ha()).into()
    }
}

impl Measure<Sqm> {
    /// The area in hectares (1 га = 10 000 кв. м).
    pub fn to_ha(self) -> Measure<Ha> {
        exact_div(self.value, sqm_per_ha()).into()
    }
}

impl<U> Clone for Measure<U> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<U> Copy for Measure<U> {}
impl<U> Default for Measure<U> {
    fn default() -> Self {
        Self::ZERO
    }
}
impl<U> PartialEq for Measure<U> {
    fn eq(&self, other: &Self) -> bool {
        self.value == other.value
    }
}
impl<U> Eq for Measure<U> {}
impl<U> PartialOrd for Measure<U> {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl<U> Ord for Measure<U> {
    fn cmp(&self, other: &Self) -> Ordering {
        self.value.cmp(&other.value)
    }
}
impl<U: Unit> fmt::Debug for Measure<U> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {}", self.value, U::SIGN)
    }
}
impl<U> fmt::Display for Measure<U> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.value, f)
    }
}
impl<U> Add for Measure<U> {
    type Output = Self;
    fn add(self, rhs: Self) -> Self {
        (self.value + rhs.value).into()
    }
}
impl<U> AddAssign for Measure<U> {
    fn add_assign(&mut self, rhs: Self) {
        self.value += rhs.value;
    }
}
impl<U> Sub for Measure<U> {
    type Output = Self;
    fn sub(self, rhs: Self) -> Self {
        (self.value - rhs.value).into()
    }
}
impl<U> std::iter::Sum for Measure<U> {
    fn sum<I: Iterator<Item = Self>>(iter: I) -> Self {
        iter.fold(Self::ZERO, |a, b| a + b)
    }
}

/// A field of a measure: a decimal field, read and written as `Fields` reads a decimal.
impl<U: Unit> FieldValue for Measure<U> {
    const KINDS: &'static [FieldKind] = NUMBER;
    fn field_meta(name: &str, label: &str) -> FieldMeta {
        FieldMeta::decimal(name, label)
    }
    fn read_value(key: &str, v: Option<&Value>) -> engine::Result<Option<Self>> {
        Ok(read_exact(key, v)?.map(Measure::new))
    }
    fn write_value(&self) -> Value {
        write_exact(self.value)
    }
}

impl<U: Unit> ColumnValue for Measure<U> {
    const COL_TYPE: &'static str = "decimal";
}

/// The rate of the rent for the special use of water, грн за 100 м³ (пп. 255.5.2 ПКУ).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
#[repr(transparent)]
pub struct WaterRate(Exact);

impl WaterRate {
    pub fn new(rate: Exact) -> Self {
        WaterRate(rate)
    }

    /// The rate as a number, грн за `divisor` м³: 100 for abstraction and mine water, 1 for
    /// beverages, 10 000 for fish farming.
    pub fn value(self) -> Exact {
        self.0
    }

    /// The rent of a volume at the rate with the coefficient of р. 10.1–10.3 додатка 5, unrounded:
    /// `volume × rate × coefficient / V`.
    pub fn of(self, volume: CubicMeters, coefficient: Exact, divisor: Exact) -> Exact {
        exact_div(volume.value() * self.0 * coefficient, divisor)
    }

    /// The rent of `within` м³ at the rate and `over` м³ at the rate times `multiplier`, with the
    /// coefficient, unrounded: `(within × rate + over × rate × multiplier) × coefficient / V`
    /// (р. 11 додатка 5 до J0800108).
    pub fn rent(
        self,
        within: CubicMeters,
        over: CubicMeters,
        multiplier: Exact,
        coefficient: Exact,
        divisor: Exact,
    ) -> Exact {
        exact_div(
            (within.value() * self.0 + over.value() * self.0 * multiplier) * coefficient,
            divisor,
        )
    }
}

impl fmt::Debug for WaterRate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} грн", self.0)
    }
}

impl FieldValue for WaterRate {
    const KINDS: &'static [FieldKind] = NUMBER;
    fn field_meta(name: &str, label: &str) -> FieldMeta {
        FieldMeta::decimal(name, label)
    }
    fn read_value(key: &str, v: Option<&Value>) -> engine::Result<Option<Self>> {
        Ok(read_exact(key, v)?.map(WaterRate))
    }
    fn write_value(&self) -> Value {
        write_exact(self.0)
    }
}

/// A rate in hryvnias for one unit of `U`: the environmental tax, грн за 1 т (п. 243.1 ПКУ).
#[repr(transparent)]
pub struct PerUnit<U> {
    rate: Exact,
    _u: PhantomData<fn() -> U>,
}

/// грн за 1 т.
pub type PerTonne = PerUnit<Tonne>;

impl<U> PerUnit<U> {
    pub fn new(rate: Exact) -> Self {
        PerUnit {
            rate,
            _u: PhantomData,
        }
    }

    /// The rate as a number.
    pub fn value(self) -> Exact {
        self.rate
    }

    /// The unrounded amount for a quantity at this rate: `quantity × rate`.
    pub fn of(self, quantity: Measure<U>) -> Exact {
        quantity.value() * self.rate
    }
}

impl<U> Clone for PerUnit<U> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<U> Copy for PerUnit<U> {}
impl<U> PartialEq for PerUnit<U> {
    fn eq(&self, other: &Self) -> bool {
        self.rate == other.rate
    }
}
impl<U: Unit> fmt::Debug for PerUnit<U> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} грн / {}", self.rate, U::SIGN)
    }
}

impl<U: Unit> FieldValue for PerUnit<U> {
    const KINDS: &'static [FieldKind] = NUMBER;
    fn field_meta(name: &str, label: &str) -> FieldMeta {
        FieldMeta::decimal(name, label)
    }
    fn read_value(key: &str, v: Option<&Value>) -> engine::Result<Option<Self>> {
        Ok(read_exact(key, v)?.map(PerUnit::new))
    }
    fn write_value(&self) -> Value {
        write_exact(self.rate)
    }
}

/// The normative monetary valuation (НГО) of a unit of a plot's area, грн: per square metre or per
/// hectare, as the extract states it (`ngoUnit`, ст. 271, 289 ПКУ); also the НГО of a hectare of
/// arable land of the region (ст. 277 ПКУ).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
#[repr(transparent)]
pub struct Valuation(Exact);

impl Valuation {
    pub fn new(value: Exact) -> Self {
        Valuation(value)
    }

    /// The НГО, грн.
    pub fn value(self) -> Exact {
        self.0
    }
}

impl fmt::Debug for Valuation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "НГО {}", self.0)
    }
}

impl FieldValue for Valuation {
    const KINDS: &'static [FieldKind] = NUMBER;
    fn field_meta(name: &str, label: &str) -> FieldMeta {
        FieldMeta::decimal(name, label)
    }
    fn read_value(key: &str, v: Option<&Value>) -> engine::Result<Option<Self>> {
        Ok(read_exact(key, v)?.map(Valuation))
    }
    fn write_value(&self) -> Value {
        write_exact(self.0)
    }
}
