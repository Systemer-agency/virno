//! The Ukrainian notation of dates and amounts in the messages, the warnings and the reports of
//! both areas.

/// `12345.6` → `12 345,60` with no-break spaces (the core's `engine::format::amount_nbsp`).
pub use engine::format::amount_nbsp as fmt_amount;

use chrono::NaiveDate;

/// A date as `08.11.2026`.
pub(crate) fn fmt_date(d: NaiveDate) -> String {
    kernel::format_date_ua(d)
}

/// Formats an unrounded intermediate amount, such as the daily (average monthly) earnings that a
/// payment is computed from, with enough digits that multiplying it by the days gives the rounded
/// payment: six decimals, cut off and followed by «…» (`657,534246…`). A whole number of kopecks
/// (up to the noise of the division) is formatted as by [`fmt_amount`] (`23 000,00`). This is the
/// core's shared rule ([`kernel::format_amount_exact_ua`]), the same one the calculation in one
/// line uses (`engine::explain::text`), with no-break spaces.
pub use engine::format::amount_exact_nbsp as fmt_exact;

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal_macros::dec;

    #[test]
    fn exact_amounts_show_six_decimals_with_no_break_spaces() {
        assert_eq!(fmt_exact(dec!(240000) / dec!(365)), "657,534246…");
        assert_eq!(fmt_exact(dec!(44000) / dec!(43)), "1\u{a0}023,255813…");
        assert_eq!(
            fmt_exact(dec!(46000) / dec!(43) * dec!(43) / dec!(2)),
            "23\u{a0}000,00"
        );
    }
}
