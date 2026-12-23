//! Rounding helpers for the values that modules put into DPS forms.
//!
//! The module that computes a form rounds values in whole hryvnias (VAT declaration: every «leaf»
//! line separately, totals from the rounded lines). The values in thousands of a form with
//! arithmetic controls are presented by algorithm R of the kernel with the formulas of the controls
//! ([`crate::presented`]); [`to_units`] rounds a single value.

use kernel::Amount;
use rust_decimal::{Decimal, RoundingStrategy};

/// Rounds to whole hryvnias, half away from zero (п. 4 розд. III Порядку заповнення декларації з
/// ПДВ, наказ МФУ № 21: «з відповідним округленням за загальновстановленими правилами»; for
/// negative values the absolute value is rounded: −0,50 → −1).
pub fn round_uah(value: Decimal) -> Decimal {
    value.round_dp_with_strategy(0, RoundingStrategy::MidpointAwayFromZero)
}

/// [`round_uah`] for an [`Amount`].
pub fn round_amount_uah(value: Amount) -> Decimal {
    round_uah(value.decimal())
}

/// Converts hryvnias into thousands of hryvnias rounded to `step` hryvnias, half away from
/// zero: `step = 100` gives thousands with one decimal (forms 1-м, 2-м, 1-мс, 2-мс), `step =
/// 1000` whole thousands (forms 1–5) (НП(С)БО 25 і 1).
///
/// `850 520,00` → `850.5` (step 100) or `851` (step 1000). A non-positive `step` returns the
/// value in thousands unrounded.
pub fn to_units(value: Decimal, step: Decimal) -> Decimal {
    if step <= Decimal::ZERO {
        return value / THOUSAND;
    }
    let steps = (value / step).round_dp_with_strategy(0, RoundingStrategy::MidpointAwayFromZero);
    (steps * step / THOUSAND).normalize()
}

/// The unit of the forms in thousands of hryvnias («тис. грн») and the step for whole thousands.
// not-a-norm: form: the units of a form, «тис. грн» (÷ 1000), come from the form's structure, not
// from the law
pub const THOUSAND: Decimal = Decimal::from_parts(1000, 0, 0, false, 0);

/// Thousands of hryvnias with `decimals` decimal places (0 or 1 in the DPS forms).
pub fn to_thousands(value: Decimal, decimals: u32) -> Decimal {
    (value / THOUSAND)
        .round_dp_with_strategy(decimals, RoundingStrategy::MidpointAwayFromZero)
        .normalize()
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal_macros::dec;

    #[test]
    fn round_uah_is_half_away_from_zero() {
        // 100 123,45 → 100 123; 20 024,69 → 20 025
        assert_eq!(round_uah(dec!(100123.45)), dec!(100123));
        assert_eq!(round_uah(dec!(20024.69)), dec!(20025));
        assert_eq!(round_uah(dec!(0.50)), dec!(1));
        assert_eq!(round_uah(dec!(-0.50)), dec!(-1));
        assert_eq!(round_uah(dec!(-48.49)), dec!(-48));
        assert_eq!(round_amount_uah(Amount::new(dec!(60000.40))), dec!(60000));
    }

    #[test]
    fn thousands_for_statements() {
        // The financial statements, example 5.
        assert_eq!(to_units(dec!(850520.00), dec!(100)), dec!(850.5));
        assert_eq!(to_units(dec!(850520.00), dec!(1000)), dec!(851));
        assert_eq!(to_units(dec!(229980.40), dec!(100)), dec!(230.0));
        assert_eq!(to_units(dec!(650480.40), dec!(100)), dec!(650.5));
        assert_eq!(to_units(dec!(650480.40), dec!(1000)), dec!(650));
        assert_eq!(to_units(dec!(-50), dec!(100)), dec!(-0.1));
        assert_eq!(to_thousands(dec!(1200500.40), 1), dec!(1200.5));
        assert_eq!(to_thousands(dec!(1200500.40), 0), dec!(1201));
    }
}
