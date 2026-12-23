//! «Ставка» of the employment terms: the share of the full-time position the employee holds (1 —
//! повна ставка, 0,5 — половина). It is a value object: a rate is not a percent, an amount or
//! hours, and is never mixed with them. An order checks its range (0; max] ([`WorkRate::in_range`],
//! `documents::common::check_terms` with its text), so a stored value out of the range still reads
//! and the check reports it. The greatest rate is the program setting `hr.work_rate_max` (150 % of
//! the full rate by default, 1,5; the law names no bound).
//!
//! JSON: a decimal written as a string without trailing zeros (`"0.5"`, `"1"`), as the orders write
//! it; read leniently (a number, a string, a comma) by the rules of `Fields`.

use engine::meta::{FieldKind, FieldMeta};
use engine::prelude::{Decimal, Result, Value};
use engine::typed::FieldValue;
use kernel::Percent;
use rust_decimal_macros::dec;

/// The rate of a position: `1` is full time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(transparent)]
pub struct WorkRate(Decimal);

impl WorkRate {
    /// The full rate (the default of an order and of a card).
    pub const FULL: WorkRate = WorkRate(dec!(1));

    /// A rate from a decimal, not checked (see [`WorkRate::in_range`]).
    pub fn new(rate: Decimal) -> Self {
        WorkRate(rate)
    }

    /// The rate as a decimal.
    pub fn value(self) -> Decimal {
        self.0
    }

    /// Full time.
    pub fn is_full(self) -> bool {
        self == WorkRate::FULL
    }

    /// Within (0; `max`], `max` the greatest rate in percent of the full one (the setting
    /// `hr.work_rate_max`): the rule of an order («Ставка має бути більшою за 0 і не більшою за
    /// 1,5»).
    pub fn in_range(self, max: Percent) -> bool {
        self.0 > dec!(0) && self.0 <= max.fraction()
    }

    /// The greatest rate of `max` as the accountant writes a rate: `1,5`.
    pub fn max_text(max: Percent) -> String {
        WorkRate(max.fraction()).text().replace('.', ",")
    }

    /// The text written to a document or a record: `"0.5"`, `"1"`.
    pub fn text(self) -> String {
        self.0.normalize().to_string()
    }
}

impl Default for WorkRate {
    fn default() -> Self {
        WorkRate::FULL
    }
}

impl FieldValue for WorkRate {
    const KINDS: &'static [FieldKind] = &[FieldKind::Decimal];

    fn field_meta(name: &str, label: &str) -> FieldMeta {
        FieldMeta::decimal(name, label)
    }

    fn read_value(key: &str, v: Option<&Value>) -> Result<Option<Self>> {
        Ok(engine::fields::value::opt_decimal(key, v)?.map(WorkRate))
    }

    fn write_value(&self) -> Value {
        Value::String(self.text())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_leniently_and_writes_without_trailing_zeros() {
        let r = WorkRate::read_value("workRate", Some(&json!("0,50"))).unwrap();
        assert_eq!(r, Some(WorkRate::new(dec!(0.5))));
        assert_eq!(r.unwrap().write_value(), json!("0.5"));
        assert_eq!(
            WorkRate::read_value("workRate", Some(&json!(""))).unwrap(),
            None
        );
        assert_eq!(WorkRate::FULL.write_value(), json!("1"));
    }

    #[test]
    fn the_range_of_an_order() {
        let max = Percent::from_int(150);
        assert!(WorkRate::new(dec!(1.5)).in_range(max));
        assert!(!WorkRate::new(dec!(1.51)).in_range(max));
        assert!(!WorkRate::new(dec!(0)).in_range(max));
        assert!(WorkRate::new(dec!(2)).in_range(Percent::from_int(200)));
        assert_eq!(WorkRate::max_text(max), "1,5");
        assert_eq!(WorkRate::max_text(Percent::from_int(200)), "2");
    }
}
