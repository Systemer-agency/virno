//! Staff numbers: [`StaffUnits`] (the units of a position in the staffing table) and
//! [`AvgHeadcount`] (the average number of staff in a month). Neither is a quantity of goods or a
//! count of people: staff units go in quarters (0,75 of a position), and the average number is the
//! person-days on the list divided by the calendar days of the month, with its own rule for
//! rounding to a whole number.
//!
//! ```
//! use kernel::{AvgHeadcount, Days, StaffUnits};
//! use rust_decimal_macros::dec;
//! // two holders at 0,5 and 0,6 of a rate: 1,1 → 1,25 units
//! assert_eq!(StaffUnits::ceil_quarter(dec!(1.1)).text(), "1.25");
//! // 75 person-days over 30 days: 2,5 → 2 (the even digit), shown 2,50
//! let avg = AvgHeadcount::of(75, Days::new(30)).unwrap();
//! assert_eq!(avg.whole(), 2);
//! assert_eq!(avg.format_ua(), "2,5");
//! ```
//!
//! ```compile_fail,E0308
//! use kernel::{Qty, StaffUnits};
//! let _: StaffUnits = Qty::from_int(1); // a quantity of goods is not a staff unit
//! ```

use std::fmt;
use std::iter::Sum;
use std::ops::{Add, AddAssign};
use std::str::FromStr;

use rust_decimal::Decimal;
use rust_decimal::prelude::ToPrimitive;
use serde::de::{self, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use super::arith::Exact;
use super::time::Days;
use super::{ValueError, ValueKind};

/// The step of the staff units: a quarter of a position.
const QUARTERS: Decimal = Decimal::from_parts(4, 0, 0, false, 0);

/// The number of staff units of a position in the staffing table (`1`, `1,5`, `0,75`): a decimal in
/// steps of 0,25, not an employee's rate or a quantity of goods.
///
/// [`StaffUnits::is_valid`] checks the rule of the table (more than zero and a multiple of 0,25).
/// The document's check has its own message, so a stored value that breaks the rule can still be
/// read.
///
/// In JSON it is a decimal string without trailing zeros (`"1.5"`), as «Заповнити» and the totals
/// of «Штатний розпис» write it ([`StaffUnits::text`]); it is read from a string (also with a
/// comma) or a number.
#[must_use]
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
#[repr(transparent)]
pub struct StaffUnits(Decimal);

impl StaffUnits {
    /// No units.
    pub const ZERO: StaffUnits = StaffUnits(Decimal::ZERO);

    /// Staff units from a decimal (unchecked; see [`StaffUnits::is_valid`]).
    pub fn new(units: Decimal) -> Self {
        StaffUnits(units)
    }

    /// The rates of a position's holders, summed and rounded up to a multiple of 0,25.
    pub fn ceil_quarter(rates: Decimal) -> Self {
        StaffUnits((rates * QUARTERS).ceil() / QUARTERS)
    }

    /// The units as a decimal.
    #[must_use]
    pub fn value(self) -> Decimal {
        self.0
    }

    /// More than zero and a multiple of 0,25.
    #[must_use]
    pub fn is_valid(self) -> bool {
        self.0 > Decimal::ZERO && (self.0 * QUARTERS).fract().is_zero()
    }

    /// The text written to a row or a total: `"1.5"`.
    #[must_use]
    pub fn text(self) -> String {
        self.0.normalize().to_string()
    }

    /// The text for the accountant: «1,5», «0,75».
    #[must_use]
    pub fn format_ua(self) -> String {
        crate::format_trimmed_ua(&self.text())
    }
}

impl fmt::Display for StaffUnits {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.text())
    }
}

impl fmt::Debug for StaffUnits {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "StaffUnits({})", self.text())
    }
}

impl FromStr for StaffUnits {
    type Err = ValueError;
    /// The units as the accountant types them: `1`, `0,75`, `1.5` (the step is not checked).
    fn from_str(input: &str) -> Result<Self, ValueError> {
        Decimal::from_str_exact(&crate::number::normalize_input(input))
            .map(StaffUnits)
            .map_err(|_| {
                ValueError::new(
                    ValueKind::StaffUnits,
                    input,
                    format!(
                        "Некоректна кількість штатних одиниць «{input}»: очікується число, наприклад 0,75"
                    ),
                )
            })
    }
}

impl Add for StaffUnits {
    type Output = StaffUnits;
    fn add(self, other: StaffUnits) -> StaffUnits {
        StaffUnits(self.0 + other.0)
    }
}

impl AddAssign for StaffUnits {
    fn add_assign(&mut self, other: StaffUnits) {
        self.0 += other.0;
    }
}

impl Sum for StaffUnits {
    fn sum<I: Iterator<Item = StaffUnits>>(iter: I) -> StaffUnits {
        StaffUnits(iter.map(|u| u.0).sum())
    }
}

impl<'a> Sum<&'a StaffUnits> for StaffUnits {
    fn sum<I: Iterator<Item = &'a StaffUnits>>(iter: I) -> StaffUnits {
        StaffUnits(iter.map(|u| u.0).sum())
    }
}

impl Serialize for StaffUnits {
    /// [`StaffUnits::text`]: `"1.5"`.
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.text())
    }
}

impl<'de> Deserialize<'de> for StaffUnits {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct V;
        impl Visitor<'_> for V {
            type Value = StaffUnits;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("кількість штатних одиниць (рядок або число)")
            }
            fn visit_str<E: de::Error>(self, v: &str) -> Result<StaffUnits, E> {
                v.parse().map_err(E::custom)
            }
            fn visit_i64<E: de::Error>(self, v: i64) -> Result<StaffUnits, E> {
                Ok(StaffUnits(Decimal::from(v)))
            }
            fn visit_u64<E: de::Error>(self, v: u64) -> Result<StaffUnits, E> {
                Ok(StaffUnits(Decimal::from(v)))
            }
            fn visit_f64<E: de::Error>(self, v: f64) -> Result<StaffUnits, E> {
                v.to_string().parse().map_err(E::custom)
            }
        }
        deserializer.deserialize_any(V)
    }
}

#[cfg(feature = "schema")]
impl schemars::JsonSchema for StaffUnits {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "StaffUnits".into()
    }
    fn schema_id() -> std::borrow::Cow<'static, str> {
        "kernel::StaffUnits".into()
    }
    fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({
            "type": "string",
            "title": "Штатні одиниці",
            "description": "Кількість штатних одиниць десятковим числом рядком із крапкою, крок 0,25 (1.5, 0.75); сервер приймає й число та кому",
            "pattern": "^-?\\d+(\\.\\d+)?$",
            "examples": ["1", "0.75"],
        })
    }
}

/// The average number of staff in a month (середньооблікова кількість штатних працівників,
/// Інструкція зі статистики кількості працівників, наказ Держкомстату від 28.09.2005 № 286,
/// п. 3.2): the staff on the list for each calendar day of the month, summed (the person-days),
/// divided by the calendar days of the month, unrounded.
///
/// * [`AvgHeadcount::whole`]: rounded to a whole number by the even digit (додаток, п. 3: 2,5 → 2,
///   3,5 → 4), for рядок 091 of J0500111 and the category of the enterprise.
/// * [`AvgHeadcount::hundredths`]: the average shown with two decimals (reports, messages);
///   chekchek rounds it by the same even digit (the rule of the labour forms).
///
/// It is built from the person-days ([`AvgHeadcount::of`]), not by adding averages: the staff and
/// the gig specialists of Дія Сіті form one average of their combined person-days, so no sum of two
/// averages can introduce a difference in the last of the 28 digits.
///
/// In JSON it is [`AvgHeadcount::hundredths`] as a decimal string (`"8.06"`), as the reports return
/// it.
#[must_use]
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
#[repr(transparent)]
pub struct AvgHeadcount(Decimal);

impl AvgHeadcount {
    /// No staff.
    pub const ZERO: AvgHeadcount = AvgHeadcount(Decimal::ZERO);

    /// `person_days / days`; `None` for a month of no days.
    pub fn of(person_days: i64, days: Days) -> Option<Self> {
        (!days.is_zero())
            .then(|| AvgHeadcount(Decimal::from(person_days) / Decimal::from(days.get())))
    }

    /// The average, unrounded.
    pub fn exact(self) -> Exact {
        Exact::new(self.0)
    }

    /// The average as a decimal, unrounded.
    #[must_use]
    pub fn decimal(self) -> Decimal {
        self.0
    }

    /// The average with two decimals, rounded by the even digit (see the type).
    #[must_use]
    pub fn hundredths(self) -> Decimal {
        crate::Rounding::even_digit(self.0, 2)
    }

    /// The average rounded to a whole number by the even digit (Інструкція № 286, додаток, п. 3:
    /// 2,5 → 2, 3,5 → 4).
    #[must_use]
    pub fn whole(self) -> i64 {
        let rounded = crate::Rounding::even_digit(self.0, 0);
        // saturate: the average never exceeds its person-days, which are an `i64`
        // ([`AvgHeadcount::of`])
        rounded.to_i64().unwrap_or(i64::MAX)
    }

    #[must_use]
    pub fn is_zero(self) -> bool {
        self.0.is_zero()
    }

    #[must_use]
    pub fn is_positive(self) -> bool {
        self.0 > Decimal::ZERO
    }

    /// The text for the accountant: «8,06», «9» ([`AvgHeadcount::hundredths`] without trailing
    /// zeros).
    #[must_use]
    pub fn format_ua(self) -> String {
        self.hundredths().normalize().to_string().replace('.', ",")
    }
}

impl fmt::Display for AvgHeadcount {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.hundredths(), f)
    }
}

impl fmt::Debug for AvgHeadcount {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "AvgHeadcount({})", self.0)
    }
}

impl Serialize for AvgHeadcount {
    /// [`AvgHeadcount::hundredths`], as a decimal is serialized (`"8.06"`).
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        Serialize::serialize(&self.hundredths(), serializer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal_macros::dec;
    use serde_json::json;

    #[test]
    fn staff_units_step() {
        assert_eq!(StaffUnits::ceil_quarter(dec!(1.1)).text(), "1.25");
        assert_eq!(StaffUnits::ceil_quarter(dec!(1)).text(), "1");
        assert!(StaffUnits::new(dec!(0.75)).is_valid());
        assert!(!StaffUnits::new(dec!(0.3)).is_valid());
        assert!(!StaffUnits::ZERO.is_valid());
        assert!(!StaffUnits::new(dec!(-1)).is_valid());
    }

    #[test]
    fn staff_units_json_and_text() {
        let u: StaffUnits = serde_json::from_value(json!("1,50")).unwrap();
        assert_eq!(serde_json::to_value(u).unwrap(), json!("1.5"));
        let n: StaffUnits = serde_json::from_value(json!(2)).unwrap();
        assert_eq!(n.text(), "2");
        assert_eq!(StaffUnits::new(dec!(0.75)).format_ua(), "0,75");
        assert_eq!(
            [StaffUnits::new(dec!(0.5)), StaffUnits::new(dec!(0.25))]
                .iter()
                .sum::<StaffUnits>()
                .text(),
            "0.75"
        );
        let err = "п'ять".parse::<StaffUnits>().unwrap_err();
        assert_eq!(err.kind(), ValueKind::StaffUnits);
    }

    #[test]
    fn average_headcount_rounds_to_the_even_digit() {
        // Інструкція № 286, додаток, п. 3: 2,5 → 2, 3,5 → 4
        assert_eq!(AvgHeadcount::of(75, Days::new(30)).unwrap().whole(), 2);
        assert_eq!(AvgHeadcount::of(105, Days::new(30)).unwrap().whole(), 4);
        // 10 / 30 = 0,33 → 0; 27 / 30 = 0,9 → 1
        assert_eq!(AvgHeadcount::of(10, Days::new(30)).unwrap().whole(), 0);
        assert_eq!(AvgHeadcount::of(27, Days::new(30)).unwrap().whole(), 1);
        assert_eq!(AvgHeadcount::of(1, Days::ZERO), None);
    }

    #[test]
    fn average_headcount_shown_with_two_decimals() {
        let avg = AvgHeadcount::of(250, Days::new(31)).unwrap();
        assert_eq!(avg.hundredths(), dec!(8.06));
        assert_eq!(avg.format_ua(), "8,06");
        assert_eq!(serde_json::to_value(avg).unwrap(), json!("8.06"));
        assert_eq!(
            AvgHeadcount::of(270, Days::new(30)).unwrap().format_ua(),
            "9"
        );
        // Gives the same digits as rounding the division to 2 decimals by the even digit.
        let d = Decimal::from(250) / Decimal::from(31);
        assert_eq!(
            avg.hundredths().to_string(),
            d.round_dp_with_strategy(2, rust_decimal::RoundingStrategy::MidpointNearestEven)
                .to_string()
        );
    }
}
