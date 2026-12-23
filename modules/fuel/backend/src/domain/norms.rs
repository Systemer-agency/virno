//! The norm of fuel consumption of one trip — a pure function of the vehicle's norms, the
//! correction coefficients in force and the route.
//!
//! **Norms.** Методичні рекомендації з нормування витрат палива, ДП «ДержавтотрансНДІпроект», ред.
//! 1 від 17.11.2023 (МР; a recommendation that replaced Норми № 43, cancelled by наказ Мінрозвитку
//! від 02.11.2023 № 1011). Every segment of the route is computed with its own total correction `K`
//! (п. 3.3: the sum of the increases and decreases in force on the segment):
//!
//! * formula (3), cars and buses (п. 4.1): `Q = 0,01 × Hs × S × (1 + 0,01 × K)`;
//! * formula (5), flatbed trucks with transport work (п. 4.4):
//!   `Q = 0,01 × (Hsап × S + Hw × W) × (1 + 0,01 × K)`, `Hsап = Hs + Hg × Gпр` (a trailer), `Hw`
//!   outside a city is the norm for outside a city when the order gives it (п. 1.3);
//! * formula (7), special vehicles working parked (п. 4.6.1): the mileage by (3) plus
//!   `Hоб × Tоб × (1 + 0,01 × Kс)`, where `Kс` sums only the coefficients of пп. 3.1.1, 3.1.2,
//!   3.1.9, 3.1.10 (п. 3.5.1);
//! * formula (4), an autonomous heater (п. 4.2): `Qон = Hон × 0,01 × KТ × τон`.
//!
//! Every row is computed exactly ([`Exact`]) and shown to 0,001 l; the total is the sum of the
//! exact rows rounded **once** to the decimals of the accounting policy (`fuel.normDecimals`, 2 by
//! default), half away from zero: rounding each row to 0,001 first would give 5,393 + 147,798 +
//! 9,324 = 162,515 → 162,52 l instead of 162,5148 → 162,51 l (the invariant «a total from its exact
//! parts»).
//!
//! **Units** ([`units`]). A distance, a reading of the odometer, transport work, a mass, a norm per
//! 100 km, per 100 t·km and per hour are each a type, so multiplying a norm per 100 t·km by
//! kilometres, or adding an odometer reading to a distance, does not compile. The coefficients and
//! the power of the heater are [`Percent`] (a decrease is negative: −15 % outside a city — not a
//! [`kernel::Share`]), the litres of a row and of the total are [`Exact`] until the total is
//! rounded to the policy decimals ([`NormPrecision::round`]); [`Qty`] is the litres shown.

use chrono::NaiveDate;
use engine::typed::FieldEnum;
use kernel::{Exact, Hours, Percent, Qty};
use rust_decimal::{Decimal, RoundingStrategy};

use crate::domain::coefficients::{CoefficientCode, Scope};
pub use units::{
    Celsius, Km, LitresPerHour, Number, Odometer, PerHundredKm, PerHundredTkm, Tkm, Tonnes,
};

/// The units of the trip and of its norm: newtypes of a decimal kept as given (the text a field is
/// written with is the text the code chose; it is normalized only where the code asks for it), read
/// and written as the decimals they replace (`FieldMeta::decimal`, the lenient reading of
/// `Fields`), with only the operations that the formulas of the МР need.
pub mod units {
    use std::fmt;
    use std::iter::Sum;
    use std::ops::{Add, AddAssign, Sub};

    use engine::error::Result;
    use engine::meta::{FieldKind, FieldMeta};
    use engine::typed::{ColumnValue, FieldValue};
    use kernel::{Exact, Hours, Percent, Qty};
    use rust_decimal::Decimal;
    use rust_decimal_macros::dec;
    use serde_json::Value;

    /// A value the texts of the module print as typed («120», «0,5»): [`super::plain`].
    pub trait Number {
        /// The decimal of the value.
        fn decimal(&self) -> Decimal;
    }

    impl Number for Qty {
        fn decimal(&self) -> Decimal {
            Qty::decimal(*self)
        }
    }

    impl Number for Percent {
        fn decimal(&self) -> Decimal {
            self.value()
        }
    }

    impl Number for Hours {
        fn decimal(&self) -> Decimal {
            self.value()
        }
    }

    macro_rules! unit {
        ($(#[$m:meta])* $name:ident) => {
            $(#[$m])*
            #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
            #[repr(transparent)]
            pub struct $name(Decimal);

            impl $name {
                pub const ZERO: $name = $name(Decimal::ZERO);

                /// The value as given (its digits kept).
                pub fn new(value: Decimal) -> Self {
                    $name(value)
                }

                pub fn from_int(value: i64) -> Self {
                    $name(Decimal::from(value))
                }

                /// The number.
                pub fn value(self) -> Decimal {
                    self.0
                }

                /// The same value without trailing zeros (`120.000` → `120`).
                pub fn normalized(self) -> Self {
                    $name(self.0.normalize())
                }

                pub fn is_zero(self) -> bool {
                    self.0.is_zero()
                }

                /// Greater than zero.
                pub fn is_positive(self) -> bool {
                    self.0 > Decimal::ZERO
                }

                /// Less than zero.
                pub fn is_negative(self) -> bool {
                    self.0 < Decimal::ZERO
                }
            }

            impl Number for $name {
                fn decimal(&self) -> Decimal {
                    self.0
                }
            }

            impl fmt::Display for $name {
                fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                    fmt::Display::fmt(&self.0, f)
                }
            }

            impl fmt::Debug for $name {
                fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                    write!(f, "{}({})", stringify!($name), self.0)
                }
            }

            /// A decimal field (`FieldMeta::decimal`), read and written as the decimal it is.
            impl FieldValue for $name {
                const KINDS: &'static [FieldKind] = &[FieldKind::Decimal];
                fn field_meta(name: &str, label: &str) -> FieldMeta {
                    <Decimal as FieldValue>::field_meta(name, label)
                }
                fn read_value(key: &str, v: Option<&Value>) -> Result<Option<Self>> {
                    Ok(<Decimal as FieldValue>::read_value(key, v)?.map($name))
                }
                fn write_value(&self) -> Value {
                    <Decimal as FieldValue>::write_value(&self.0)
                }
            }

            impl ColumnValue for $name {
                const COL_TYPE: &'static str = "decimal";
            }

            impl serde::Serialize for $name {
                fn serialize<S: serde::Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
                    serde::Serialize::serialize(&self.0, s)
                }
            }
        };
    }

    unit!(
        /// A distance, km: the mileage of a trip, of a segment of the route.
        Km
    );
    unit!(
        /// A reading of the odometer, km: two readings give a distance ([`Odometer::distance_to`]).
        Odometer
    );
    unit!(
        /// Transport work, t·km.
        Tkm
    );
    unit!(
        /// A mass, t (of a trailer, Gпр).
        Tonnes
    );
    unit!(
        /// A norm per 100 km of mileage (Hs, Hsап), l / 100 km.
        PerHundredKm
    );
    unit!(
        /// A norm per 100 t·km of transport work or of the mass of a trailer (Hw, Hg),
        /// l / 100 t·km.
        PerHundredTkm
    );
    unit!(
        /// A norm per hour of work (Hоб of the special equipment, Hон of the heater), l / h.
        LitresPerHour
    );
    unit!(
        /// Air temperature, °C.
        Celsius
    );

    impl Add for Km {
        type Output = Km;
        fn add(self, rhs: Km) -> Km {
            Km(self.0 + rhs.0)
        }
    }

    impl AddAssign for Km {
        fn add_assign(&mut self, rhs: Km) {
            self.0 += rhs.0;
        }
    }

    impl Sub for Km {
        type Output = Km;
        fn sub(self, rhs: Km) -> Km {
            Km(self.0 - rhs.0)
        }
    }

    impl Sum for Km {
        fn sum<I: Iterator<Item = Km>>(iter: I) -> Km {
            iter.fold(Km::ZERO, |a, b| a + b)
        }
    }

    impl Add for Tkm {
        type Output = Tkm;
        fn add(self, rhs: Tkm) -> Tkm {
            Tkm(self.0 + rhs.0)
        }
    }

    impl AddAssign for Tkm {
        fn add_assign(&mut self, rhs: Tkm) {
            self.0 += rhs.0;
        }
    }

    impl Sum for Tkm {
        fn sum<I: Iterator<Item = Tkm>>(iter: I) -> Tkm {
            iter.fold(Tkm::ZERO, |a, b| a + b)
        }
    }

    impl Odometer {
        /// The distance from this reading to `later`: `later − self` (negative when `later` is
        /// below it).
        pub fn distance_to(self, later: Odometer) -> Km {
            Km(later.0 - self.0)
        }
    }

    impl Add for PerHundredKm {
        type Output = PerHundredKm;
        fn add(self, rhs: PerHundredKm) -> PerHundredKm {
            PerHundredKm(self.0 + rhs.0)
        }
    }

    impl PerHundredKm {
        /// `0,01 × H × S`, l, unrounded.
        pub fn litres(self, km: Km) -> Exact {
            // not-a-norm: algorithm: the unit of a norm «на 100 км» (Q = 0,01 × H × S)
            Exact::new(dec!(0.01)) * Exact::new(self.0) * Exact::new(km.0)
        }
    }

    impl PerHundredTkm {
        /// `0,01 × Hw × W`, l, unrounded.
        pub fn litres(self, work: Tkm) -> Exact {
            // not-a-norm: algorithm: the unit of a norm «на 100 т·км» (Q = 0,01 × H × W)
            Exact::new(dec!(0.01)) * Exact::new(self.0) * Exact::new(work.0)
        }

        /// The norm of the mass of a trailer expressed as a norm per 100 km: `Hg × Gпр` (п. 4.4).
        pub fn of_mass(self, mass: Tonnes) -> PerHundredKm {
            PerHundredKm(self.0 * mass.0)
        }
    }

    impl LitresPerHour {
        /// `H × T`, l, unrounded.
        pub fn litres(self, hours: Hours) -> Exact {
            Exact::new(self.0) * Exact::new(hours.value())
        }
    }

    /// The factor of a total correction `K`: `1 + 0,01 × K` (МР п. 3.3).
    pub fn factor(k: Percent) -> Exact {
        Exact::new(Decimal::ONE) + Exact::from(k)
    }
}

/// Kind of a route segment (`routes[].kind`, `normCalc[].kind`).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SegmentKind {
    #[value(code = "CITY", label = "Місто")]
    City,
    #[value(code = "OUTSIDE", label = "За містом")]
    Outside,
    #[value(code = "OFFROAD", label = "Бездоріжжя, кар'єр, поле")]
    Offroad,
}

impl SegmentKind {
    /// The label in the print forms (a column of the route and of the norm calculation).
    pub fn print_label(self) -> &'static str {
        match self {
            Self::City => "Місто",
            Self::Outside => "За містом",
            Self::Offroad => "Бездоріжжя, кар'єр",
        }
    }
}

/// Which formula of the МР a vehicle type uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Formula {
    /// Cars and buses — formula (3).
    Mileage,
    /// Trucks: (5) with transport work, (3) without.
    Transport,
    /// Special vehicles: mileage by (3) and equipment by (7).
    Special,
}

impl Formula {
    /// The formula of a type of vehicle (`vehicle.vehicleType`; a card without it is a car).
    pub fn of_vehicle_type(t: Option<engine::core_catalogs::VehicleType>) -> Self {
        use engine::core_catalogs::VehicleType;
        match t {
            Some(VehicleType::Truck | VehicleType::DumpTruck) => Self::Transport,
            Some(VehicleType::Special) => Self::Special,
            Some(VehicleType::Car | VehicleType::Bus) | None => Self::Mileage,
        }
    }
}

/// The precision of the norm of a trip (`fuel.normDecimals`): the total is rounded to it, half away
/// from zero.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NormPrecision {
    #[value(code = "2", label = "0,01 л")]
    Hundredths,
    #[value(code = "3", label = "0,001 л")]
    Thousandths,
}

impl NormPrecision {
    /// The decimals of the total.
    pub fn decimals(self) -> u32 {
        match self {
            Self::Hundredths => 2,
            Self::Thousandths => 3,
        }
    }

    /// The total of the norm (the exact sum of its rows) rounded to the precision, half away from
    /// zero; this is the only rounding of the norm.
    pub fn round(self, total: Exact) -> Qty {
        Qty::new(
            total
                .decimal()
                .round_dp_with_strategy(self.decimals(), RoundingStrategy::MidpointAwayFromZero),
        )
    }
}

/// The norms of one vehicle from an order.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct VehicleNorm {
    /// Hs, l / 100 km.
    pub base: PerHundredKm,
    /// Hw, l / 100 t·km.
    pub transport: Option<PerHundredTkm>,
    /// Hw outside a city.
    pub transport_outside: Option<PerHundredTkm>,
    /// Gпр, t (trailer mass) and Hg, l / 100 t·km.
    pub trailer_mass: Option<Tonnes>,
    pub trailer_norm: Option<PerHundredTkm>,
    /// Hоб, l / h.
    pub equipment: Option<LitresPerHour>,
    /// Hон, l / h.
    pub heater: Option<LitresPerHour>,
}

impl VehicleNorm {
    /// The part that a trailer adds to the norm per 100 km: `Hg × Gпр` (МР п. 4.4), when both are
    /// given and not zero.
    pub fn trailer(&self) -> Option<PerHundredKm> {
        trailer_part(self.trailer_mass, self.trailer_norm)
    }
}

/// `Hg × Gпр` (МР п. 4.4, `Hsап = Hs + Hg × Gпр`) of a trailer whose mass and norm are both given
/// and not zero: the single place the order, its print and the waybill take it from.
pub fn trailer_part(mass: Option<Tonnes>, norm: Option<PerHundredTkm>) -> Option<PerHundredKm> {
    match (mass, norm) {
        (Some(m), Some(g)) if !m.is_zero() && !g.is_zero() => Some(g.of_mass(m)),
        _ => None,
    }
}

/// The norm of a road train and how it is made, for the print forms: «Hsап = 23,0 + 1,3 × 7 =
/// 32,1 л/100 км» (МР п. 4.4).
pub fn road_train_text(base: PerHundredKm, mass: Tonnes, norm: PerHundredTkm) -> String {
    format!(
        "Hsап = {} + {} × {} = {} л/100 км",
        norm_text(base),
        norm_text(norm),
        plain(mass),
        norm_text(base + norm.of_mass(mass))
    )
}

/// A correction coefficient of an order: a code, its value (an increase is positive, a decrease
/// negative — МР п. 3.3) and its season.
#[derive(Debug, Clone, PartialEq)]
pub struct Coefficient {
    pub code: CoefficientCode,
    pub percent: Percent,
    pub from: Option<NaiveDate>,
    pub to: Option<NaiveDate>,
}

impl Coefficient {
    /// Whether the coefficient is in force on `date` (its season, if any).
    pub fn in_force(&self, date: NaiveDate) -> bool {
        self.from.is_none_or(|f| f <= date) && self.to.is_none_or(|t| date <= t)
    }
}

/// A segment of the route.
#[derive(Debug, Clone, PartialEq)]
pub struct Segment {
    pub kind: SegmentKind,
    pub km: Km,
    pub tkm: Tkm,
    /// The coefficient of the segment (`routes[].extraCode`).
    pub extra: Option<CoefficientCode>,
}

/// Everything the norm of a trip depends on.
#[derive(Debug, Clone, PartialEq)]
pub struct NormInput {
    pub formula: Formula,
    pub norm: VehicleNorm,
    /// Coefficients of the order for the vehicle, already filtered by the date of departure.
    pub coefficients: Vec<Coefficient>,
    pub segments: Vec<Segment>,
    pub equipment_hours: Hours,
    pub heater_hours: Hours,
    /// KТ, % of the heater's power (п. 1.8).
    pub heater_percent: Percent,
}

/// Part of the norm a row computes (`normCalc[].part`).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Part {
    #[value(code = "ROUTE", label = "Пробіг")]
    Route,
    #[value(code = "EQUIPMENT", label = "Спецобладнання")]
    Equipment,
    #[value(code = "HEATER", label = "Обігрівач")]
    Heater,
}

/// One row of the calculation (`normCalc`).
#[derive(Debug, Clone, PartialEq)]
pub struct CalcRow {
    pub part: Part,
    pub kind: Option<SegmentKind>,
    pub km: Km,
    pub tkm: Tkm,
    /// K (or Kс) of the row; `None` for the heater.
    pub percent: Option<Percent>,
    /// The formula with the numbers and the exact litres: «0,01 × 32,1 × 15 × (1 + 0,01 × 12) =
    /// 5,3928».
    pub formula: String,
    /// Litres, exact: the total is rounded from their sum.
    pub exact: Exact,
    /// Litres shown, to 0,001 (the column of the form); never summed.
    pub qty: Qty,
}

/// The norm of a trip.
#[derive(Debug, Clone, PartialEq)]
pub struct NormResult {
    pub rows: Vec<CalcRow>,
    /// Σ of the exact rows, unrounded.
    pub raw: Exact,
    /// `raw` rounded once to the policy decimals.
    pub total: Qty,
}

/// The sum of the coefficients: the total correction (МР п. 3.3).
fn total<'a>(coefficients: impl Iterator<Item = &'a Coefficient>) -> Percent {
    Percent::new(coefficients.map(|c| c.percent.value()).sum())
}

/// K of a segment: the coefficients of the whole trip, of the segment's kind and its extra code.
pub fn segment_percent(coefficients: &[Coefficient], segment: &Segment) -> Percent {
    total(
        coefficients
            .iter()
            .filter(|c| applies_to_segment(c.code, segment)),
    )
}

fn applies_to_segment(code: CoefficientCode, segment: &Segment) -> bool {
    let extra = segment.extra == Some(code);
    match code.kind().scope {
        Scope::Whole => true,
        Scope::City => segment.kind == SegmentKind::City,
        Scope::Outside => segment.kind == SegmentKind::Outside,
        Scope::Offroad => segment.kind == SegmentKind::Offroad || extra,
        Scope::Extra => extra,
    }
}

/// Kс of the equipment (п. 3.5.1): only 3.1.1 (winter), 3.1.2 (mountain — when the route has a
/// mountain segment), 3.1.9 (new or repaired), 3.1.10 (age).
pub fn equipment_percent(coefficients: &[Coefficient], segments: &[Segment]) -> Percent {
    let mountain = segments
        .iter()
        .any(|s| s.extra == Some(CoefficientCode::Mountain));
    total(
        coefficients.iter().filter(|c| {
            c.code.kind().equipment && (c.code != CoefficientCode::Mountain || mountain)
        }),
    )
}

/// Computes the norm of a trip; the total is rounded to `precision`.
pub fn compute(input: &NormInput, precision: NormPrecision) -> NormResult {
    let mut rows = Vec::new();
    let n = &input.norm;
    let trailer = n.trailer();
    for s in &input.segments {
        let k = segment_percent(&input.coefficients, s);
        let factor = units::factor(k);
        let hw = match s.kind {
            SegmentKind::Outside => n.transport_outside.or(n.transport),
            SegmentKind::City | SegmentKind::Offroad => n.transport,
        };
        let (exact, text) = match hw {
            Some(hw) if input.formula == Formula::Transport && !s.tkm.is_zero() => {
                // saturate: a vehicle without a trailer adds no norm of it
                let hsap = n.base + trailer.unwrap_or_default();
                let exact = (hsap.litres(s.km) + hw.litres(s.tkm)) * factor;
                let text = format!(
                    "0,01 × ({} × {} + {} × {}) × {} = {}",
                    norm_text(hsap),
                    plain(s.km),
                    norm_text(hw),
                    plain(s.tkm),
                    factor_text(k),
                    exact_litres(exact)
                );
                (exact, text)
            }
            _ => {
                let hs = match input.formula {
                    // saturate: a vehicle without a trailer adds no norm of it
                    Formula::Transport => n.base + trailer.unwrap_or_default(),
                    Formula::Mileage | Formula::Special => n.base,
                };
                let exact = hs.litres(s.km) * factor;
                let text = format!(
                    "0,01 × {} × {} × {} = {}",
                    norm_text(hs),
                    plain(s.km),
                    factor_text(k),
                    exact_litres(exact)
                );
                (exact, text)
            }
        };
        rows.push(CalcRow {
            part: Part::Route,
            kind: Some(s.kind),
            km: s.km,
            tkm: s.tkm,
            percent: Some(k),
            formula: text,
            exact,
            qty: exact.to_qty(),
        });
    }
    if let Some(hob) = n.equipment
        && input.equipment_hours.is_positive()
    {
        let k = equipment_percent(&input.coefficients, &input.segments);
        let exact = hob.litres(input.equipment_hours) * units::factor(k);
        rows.push(CalcRow {
            part: Part::Equipment,
            kind: None,
            km: Km::ZERO,
            tkm: Tkm::ZERO,
            percent: Some(k),
            formula: format!(
                "{} × {} × {} = {}",
                norm_text(hob),
                plain(input.equipment_hours),
                factor_text(k),
                exact_litres(exact)
            ),
            exact,
            qty: exact.to_qty(),
        });
    }
    if let Some(hon) = n.heater
        && input.heater_hours.is_positive()
    {
        // Qон = Hон × 0,01 × KТ × τон (п. 4.2)
        let exact = hon.litres(input.heater_hours) * input.heater_percent;
        rows.push(CalcRow {
            part: Part::Heater,
            kind: None,
            km: Km::ZERO,
            tkm: Tkm::ZERO,
            percent: None,
            formula: format!(
                "{} × 0,01 × {} × {} = {}",
                norm_text(hon),
                plain(input.heater_percent),
                plain(input.heater_hours),
                exact_litres(exact)
            ),
            exact,
            qty: exact.to_qty(),
        });
    }
    let raw = rows.iter().fold(Exact::ZERO, |sum, r| sum + r.exact);
    NormResult {
        total: precision.round(raw),
        raw,
        rows,
    }
}

/// «(1 + 0,01 × 15)», «(1 − 0,01 × 10)», «(1 + 0)».
fn factor_text(k: Percent) -> String {
    if k.is_zero() {
        "(1 + 0)".to_string()
    } else if k.is_negative() {
        format!("(1 − 0,01 × {})", decimal_text(-k.value()))
    } else {
        format!("(1 + 0,01 × {})", decimal_text(k.value()))
    }
}

/// A decimal as typed: «120», «0,5», «8,25» (decimal comma, no trailing zeros).
fn decimal_text(d: Decimal) -> String {
    let s = d.normalize().to_string();
    let s = if s == "-0" { "0".to_string() } else { s };
    s.replace('.', ",")
}

/// A number as typed: «120», «0,5», «8,25» (decimal comma, no trailing zeros).
pub fn plain(v: impl Number) -> String {
    decimal_text(v.decimal())
}

/// A norm with at least one decimal: «8,0», «1,3», «8,25».
pub fn norm_text(v: impl Number) -> String {
    let n = v.decimal().normalize();
    if n.scale() == 0 {
        format!("{},0", n)
    } else {
        decimal_text(n)
    }
}

/// Exact litres of a row of the calculation, as computed: at least two decimals and at most six
/// (cut with «…» beyond them), for example «11,04», «5,3928», «147,798».
pub fn exact_litres(e: Exact) -> String {
    let mut n = e.decimal().normalize();
    let cut = n.scale() > 6;
    if cut {
        n = n.trunc_with_scale(6).normalize();
    }
    n.rescale(n.scale().max(2));
    let text = n.to_string().replace('.', ",");
    if cut { format!("{text}…") } else { text }
}

/// Litres with at least two decimals: «11,04», «14,364», «0,88».
pub fn litres(q: Qty) -> String {
    let mut n = q.decimal().normalize();
    // At least two decimals: `rescale` pads with zeros, never cuts (the scale only grows).
    n.rescale(n.scale().max(2));
    n.to_string().replace('.', ",")
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use rust_decimal_macros::dec;

    fn c(code: CoefficientCode, percent: i64) -> Coefficient {
        Coefficient {
            code,
            percent: Percent::from_int(percent),
            from: None,
            to: None,
        }
    }

    fn seg(kind: SegmentKind, km: i64, tkm: i64) -> Segment {
        Segment {
            kind,
            km: Km::from_int(km),
            tkm: Tkm::from_int(tkm),
            extra: None,
        }
    }

    fn q(s: &str) -> Qty {
        s.parse().unwrap()
    }

    fn per_km(d: Decimal) -> PerHundredKm {
        PerHundredKm::new(d)
    }

    fn per_tkm(d: Decimal) -> PerHundredTkm {
        PerHundredTkm::new(d)
    }

    fn input(
        formula: Formula,
        norm: VehicleNorm,
        cs: Vec<Coefficient>,
        segs: Vec<Segment>,
    ) -> NormInput {
        NormInput {
            formula,
            norm,
            coefficients: cs,
            segments: segs,
            equipment_hours: Hours::ZERO,
            heater_hours: Hours::ZERO,
            heater_percent: Percent::ZERO,
        }
    }

    use CoefficientCode as C;

    #[test]
    fn car_city_and_outside_in_summer() {
        // Hs 8,0; city +10, outside −15, climate +5
        let r = compute(
            &input(
                Formula::Mileage,
                VehicleNorm {
                    base: per_km(dec!(8.0)),
                    ..Default::default()
                },
                vec![c(C::City, 10), c(C::Outside, -15), c(C::Climate, 5)],
                vec![
                    seg(SegmentKind::City, 120, 0),
                    seg(SegmentKind::Outside, 200, 0),
                ],
            ),
            NormPrecision::Hundredths,
        );
        // 0,01 × 8 × 120 × 1,15 = 11,04; 0,01 × 8 × 200 × 0,90 = 14,40
        assert_eq!(r.rows[0].qty, q("11.04"));
        assert_eq!(r.rows[0].percent, Some(Percent::from_int(15)));
        assert_eq!(r.rows[1].qty, q("14.4"));
        assert_eq!(r.rows[1].percent, Some(Percent::from_int(-10)));
        assert_eq!(r.total, q("25.44"));
        assert_eq!(
            r.rows[0].formula,
            "0,01 × 8,0 × 120 × (1 + 0,01 × 15) = 11,04"
        );
        assert_eq!(
            r.rows[1].formula,
            "0,01 × 8,0 × 200 × (1 − 0,01 × 10) = 14,40"
        );
    }

    #[test]
    fn truck_with_transport_work() {
        // Hs 25, Hw 1,3 (0,9 outside); winter 4, age 5, city 5, outside −5
        let norm = VehicleNorm {
            base: per_km(dec!(25.0)),
            transport: Some(per_tkm(dec!(1.3))),
            transport_outside: Some(per_tkm(dec!(0.9))),
            ..Default::default()
        };
        let cs = vec![
            c(C::Winter, 4),
            c(C::Age, 5),
            c(C::City, 5),
            c(C::Outside, -5),
        ];
        let r = compute(
            &input(
                Formula::Transport,
                norm.clone(),
                cs.clone(),
                vec![
                    seg(SegmentKind::City, 40, 200),
                    seg(SegmentKind::Outside, 160, 800),
                ],
            ),
            NormPrecision::Hundredths,
        );
        // 0,01 × (25 × 40 + 1,3 × 200) × 1,14 = 14,364; 0,01 × (25 × 160 + 0,9 × 800) × 1,04 = 49,088
        assert_eq!(r.rows[0].qty, q("14.364"));
        assert_eq!(r.rows[1].qty, q("49.088"));
        assert_eq!(r.raw, Exact::new(dec!(63.452)));
        assert_eq!(r.total, q("63.45"));
        assert_eq!(
            compute(
                &input(
                    Formula::Transport,
                    norm,
                    cs,
                    vec![seg(SegmentKind::City, 40, 200)]
                ),
                NormPrecision::Thousandths
            )
            .total,
            q("14.364")
        );
        assert_eq!(
            r.rows[0].formula,
            "0,01 × (25,0 × 40 + 1,3 × 200) × (1 + 0,01 × 14) = 14,364"
        );
    }

    #[test]
    fn tractor_with_a_trailer_is_rounded_once() {
        // Hsап = 23 + 1,3 × 7 = 32,1; winter 7, city 5, outside −5
        let norm = VehicleNorm {
            base: per_km(dec!(23.0)),
            transport: Some(per_tkm(dec!(1.3))),
            transport_outside: Some(per_tkm(dec!(0.9))),
            trailer_mass: Some(Tonnes::from_int(7)),
            trailer_norm: Some(per_tkm(dec!(1.3))),
            ..Default::default()
        };
        let r = compute(
            &input(
                Formula::Transport,
                norm,
                vec![c(C::Winter, 7), c(C::City, 5), c(C::Outside, -5)],
                vec![
                    seg(SegmentKind::City, 15, 0),
                    seg(SegmentKind::Outside, 300, 5400),
                    seg(SegmentKind::City, 15, 270),
                ],
            ),
            NormPrecision::Hundredths,
        );
        // 0,01 × 32,1 × 15 × 1,12 = 5,3928; 0,01 × (32,1 × 300 + 0,9 × 5 400) × 1,02 = 147,798;
        // 0,01 × (32,1 × 15 + 1,3 × 270) × 1,12 = 9,324
        assert_eq!(r.rows[0].exact, Exact::new(dec!(5.3928)));
        assert_eq!(r.rows[0].qty, q("5.393"));
        assert_eq!(r.rows[1].exact, Exact::new(dec!(147.798)));
        assert_eq!(r.rows[2].exact, Exact::new(dec!(9.324)));
        // 162,5148 → 162,51 (the rows rounded first would give 162,515 → 162,52)
        assert_eq!(r.raw, Exact::new(dec!(162.5148)));
        assert_eq!(r.total, q("162.51"));
        assert_eq!(
            r.rows[0].formula,
            "0,01 × 32,1 × 15 × (1 + 0,01 × 12) = 5,3928"
        );
        assert_eq!(
            r.rows[1].formula,
            "0,01 × (32,1 × 300 + 0,9 × 5400) × (1 + 0,01 × 2) = 147,798"
        );
        assert_eq!(exact_litres(Exact::new(dec!(11.0400))), "11,04");
        assert_eq!(exact_litres(Exact::new(dec!(1.123456789))), "1,123456…");
    }

    #[test]
    fn special_vehicle_equipment_and_heater() {
        // Hs 40, Hоб 8, Hон 0,5; winter 6, age 3, city 10
        let mut i = input(
            Formula::Special,
            VehicleNorm {
                base: per_km(dec!(40)),
                equipment: Some(LitresPerHour::new(dec!(8))),
                heater: Some(LitresPerHour::new(dec!(0.5))),
                ..Default::default()
            },
            vec![c(C::Winter, 6), c(C::Age, 3), c(C::City, 10)],
            vec![seg(SegmentKind::City, 30, 0)],
        );
        i.equipment_hours = Hours::from_int(5);
        i.heater_hours = Hours::from_int(4);
        i.heater_percent = Percent::from_int(60);
        let r = compute(&i, NormPrecision::Hundredths);
        assert_eq!(r.rows[0].qty, q("14.28"));
        assert_eq!(r.rows[1].percent, Some(Percent::from_int(9)));
        assert_eq!(r.rows[1].qty, q("43.6"));
        assert_eq!(r.rows[2].qty, q("1.2"));
        assert_eq!(r.total, q("59.08"));
        assert_eq!(r.rows[1].formula, "8,0 × 5 × (1 + 0,01 × 9) = 43,60");
        assert_eq!(r.rows[2].formula, "0,5 × 0,01 × 60 × 4 = 1,20");
    }

    #[test]
    fn extra_codes_apply_only_on_their_segment() {
        let mut mountain = seg(SegmentKind::Outside, 100, 0);
        mountain.extra = Some(C::Mountain);
        let cs = vec![c(C::Mountain, 10), c(C::Outside, -5)];
        assert_eq!(segment_percent(&cs, &mountain), Percent::from_int(5));
        assert_eq!(
            segment_percent(&cs, &seg(SegmentKind::Outside, 1, 0)),
            Percent::from_int(-5)
        );
        assert_eq!(
            segment_percent(&cs, &seg(SegmentKind::City, 1, 0)),
            Percent::ZERO
        );
        // Hard road works on offroad segments without a code.
        assert_eq!(
            segment_percent(&[c(C::HardRoad, 35)], &seg(SegmentKind::Offroad, 1, 0)),
            Percent::from_int(35)
        );
        assert_eq!(
            equipment_percent(&cs, &[mountain.clone()]),
            Percent::from_int(10)
        );
        assert_eq!(
            equipment_percent(&cs, &[seg(SegmentKind::City, 1, 0)]),
            Percent::ZERO
        );
    }

    #[test]
    fn seasons() {
        let w = Coefficient {
            code: C::Winter,
            percent: Percent::from_int(4),
            from: NaiveDate::from_ymd_opt(2026, 12, 1),
            to: NaiveDate::from_ymd_opt(2027, 2, 28),
        };
        assert!(!w.in_force(NaiveDate::from_ymd_opt(2026, 11, 30).unwrap()));
        assert!(w.in_force(NaiveDate::from_ymd_opt(2026, 12, 1).unwrap()));
        assert!(w.in_force(NaiveDate::from_ymd_opt(2027, 2, 28).unwrap()));
        assert!(!w.in_force(NaiveDate::from_ymd_opt(2027, 3, 1).unwrap()));
    }

    #[test]
    fn texts() {
        assert_eq!(plain(Km::new(dec!(120.000))), "120");
        assert_eq!(plain(Km::new(dec!(0.50))), "0,5");
        assert_eq!(norm_text(PerHundredKm::from_int(8)), "8,0");
        assert_eq!(norm_text(PerHundredKm::new(dec!(8.25))), "8,25");
        assert_eq!(litres(q("4.4")), "4,40");
        assert_eq!(litres(q("49.088")), "49,088");
        assert_eq!(factor_text(Percent::ZERO), "(1 + 0)");
        // An odometer reading is not a distance: two of them give one.
        assert_eq!(
            Odometer::from_int(45000).distance_to(Odometer::from_int(45320)),
            Km::from_int(320)
        );
    }

    proptest! {
        // The sum of the rows is the unrounded norm; the rounded total is within half a unit of
        // the policy decimals from it («чого YAML не покриває»).
        #[test]
        fn total_is_the_rounded_sum_of_the_rows(
            base in 1u32..60_000u32, kms in proptest::collection::vec((1u32..500_000u32, 0u32..3u32), 1..6),
            city in -30i64..30, outside in -30i64..30, thousandths in proptest::bool::ANY,
        ) {
            let segments: Vec<Segment> = kms.iter().map(|(km, k)| Segment {
                kind: [SegmentKind::City, SegmentKind::Outside, SegmentKind::Offroad][*k as usize],
                km: Km::new(Decimal::new(i64::from(*km), 1)),
                tkm: Tkm::ZERO,
                extra: None,
            }).collect();
            let precision = if thousandths { NormPrecision::Thousandths } else { NormPrecision::Hundredths };
            let r = compute(&input(
                Formula::Mileage,
                VehicleNorm { base: per_km(Decimal::new(i64::from(base), 3)), ..Default::default() },
                vec![c(C::City, city), c(C::Outside, outside)],
                segments,
            ), precision);
            // The total is the exact sum of the rows rounded once, never a sum of rounded rows.
            let sum = r.rows.iter().fold(Exact::ZERO, |s, r| s + r.exact);
            prop_assert_eq!(sum, r.raw);
            prop_assert_eq!(r.total, precision.round(sum));
            let half = Decimal::new(5, precision.decimals() + 1);
            prop_assert!((r.total.decimal() - r.raw.decimal()).abs() <= half);
            // Each shown row is its exact litres to 0,001.
            for row in &r.rows {
                prop_assert_eq!(row.qty, row.exact.to_qty());
            }
        }
    }
}
