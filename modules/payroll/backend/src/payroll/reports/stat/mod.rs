//! The data of the Держстат forms made from the payroll: the staff list and the average numbers
//! ([`staff`]), the accruals by component of the wage fund with their withholdings ([`fund`]), the
//! hours of the timesheet ([`hours`]), the overdue wages ([`arrears`]) and the editions of the
//! forms as data ([`editions`]). The reports are `payroll.stat_1pv`, `payroll.stat_1pv_quarterly`
//! and `payroll.stat_3borg` ([`crate::payroll::reports`]).

pub mod arrears;
pub mod editions;
pub mod forms;
pub mod fund;
pub mod hours;
pub mod staff;

use engine::prelude::*;
use engine::typed::{ColumnValue, FieldValue};
use kernel::Exact;
use rust_decimal_macros::dec;

/// The value of a cell of a Держстат form as a report shows it: money in thousands of hryvnias with
/// one decimal ([`thousands`]), or a number of persons or of hours. It is a number of the form, not
/// an amount of the books. The cell is the plain JSON number of the value (a column `decimal`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[repr(transparent)]
pub struct StatValue(Exact);

impl StatValue {
    pub fn exact(self) -> Exact {
        self.0
    }
}

impl From<Exact> for StatValue {
    fn from(v: Exact) -> Self {
        StatValue(v)
    }
}

impl FieldValue for StatValue {
    const KINDS: &'static [FieldKind] = &[FieldKind::Decimal];
    fn field_meta(name: &str, label: &str) -> FieldMeta {
        FieldMeta::decimal(name, label)
    }
    fn read_value(key: &str, v: Option<&Value>) -> Result<Option<Self>> {
        Ok(engine::fields::value::opt_decimal(key, v)?.map(|d| StatValue(Exact::new(d))))
    }
    fn write_value(&self) -> Value {
        // saturate: the JSON of a plain struct of strings, numbers and ids: serializing it cannot fail
        serde_json::to_value(self.0).unwrap_or(Value::Null)
    }
}

impl ColumnValue for StatValue {
    const COL_TYPE: &'static str = "decimal";
}

/// An amount in thousands of hryvnias with one decimal (the forms: «тис.грн (з одним десятковим
/// знаком)»), rounded by the even-digit rule of the forms on labour (Інструкція зі статистики
/// кількості працівників № 286, додаток, п. 3). Negative sums are not shown (Роз'яснення до 1-ПВ
/// розд. І п. 7): 0.
pub fn thousands(a: Amount) -> Decimal {
    let v = kernel::Rounding::even_digit(a.decimal() / Decimal::ONE_THOUSAND, 1);
    if v.is_sign_negative() { dec!(0) } else { v }
}

/// A calculation result shown in a form on labour (or in its explanations) with `dp` decimals,
/// rounded by the even-digit rule of these forms: «Якщо остання значуща цифра "5", то …
/// збільшується на одиницю, якщо вона непарна, а парна залишається без змін» (Інструкція зі
/// статистики кількості працівників № 286, додаток, п. 3). This is not the rule for amounts in the
/// books (`kernel::Rounding`, half away from zero).
pub fn even_digit(v: Exact, dp: u32) -> Exact {
    Exact::new(kernel::Rounding::even_digit(v.decimal(), dp))
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;
    use rust_decimal_macros::dec;

    #[test]
    fn thousands_by_the_even_digit() {
        // П-5 (а): 12 345,00 → 12,3; 12 350,00 → 12,4 (3 is odd); 12 250,00 → 12,2 (2 is even).
        assert_eq!(thousands(Amount::new(dec!(12345.00))), dec!(12.3));
        assert_eq!(thousands(Amount::new(dec!(12350.00))), dec!(12.4));
        assert_eq!(thousands(Amount::new(dec!(12250.00))), dec!(12.2));
        assert_eq!(thousands(Amount::new(dec!(263609.08))), dec!(263.6));
        assert_eq!(thousands(Amount::new(dec!(-100))), dec!(0));
    }
}
