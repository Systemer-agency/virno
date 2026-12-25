//! The depreciation of one object of an entrepreneur on the general system: the straight-line
//! method (пп. 177.4.7 ПКУ) over the term the entrepreneur set, not shorter than the minimum of
//! пп. 177.4.9 ПКУ. Порядок № 261 розд. III пп. 8–10: the amount of a month is a twelfth of the
//! annual one, the amount of a period is the amount of a month times the months.

use engine::prelude::*;
use kernel::{Exact, Months, Rounding};

/// The amount of `period` for an object of the initial cost `cost` put into use in `start`: the
/// first month is the one after it, the last month takes the rest of the cost.
pub fn month_amount(cost: Amount, term: Months, start: Period, period: Period) -> Amount {
    let Ok(n) = u32::try_from(start.months_until(period)) else {
        return Amount::ZERO;
    };
    if n == 0 || n > term.get() {
        return Amount::ZERO;
    }
    let month = Exact::from(cost)
        .checked_div(term.exact())
        // saturate: a term of zero months does not get here (n is at least 1)
        .unwrap_or(Exact::ZERO)
        .round(Rounding::Kopeck);
    if n < term.get() {
        month
    } else {
        cost - (Exact::from(month) * Months::new(n - 1).exact()).round(Rounding::Kopeck)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a(s: &str) -> Amount {
        s.parse().expect("an amount")
    }

    fn p(year: i32, month: u32) -> Period {
        Period::new(year, month).expect("a period")
    }

    /// The truck of the answer: 112 550,77 / 60 = 1 875,85; February–December 2026 — 20 634,35.
    #[test]
    fn the_first_month_is_the_one_after_the_use_starts() {
        let cost = a("112550.77");
        let of = |x: Period| month_amount(cost, Months::new(60), p(2026, 1), x);
        assert_eq!(of(p(2025, 12)), Amount::ZERO);
        assert_eq!(of(p(2026, 1)), Amount::ZERO);
        assert_eq!(of(p(2026, 2)), a("1875.85"));
        let year = (2..=12).fold(Amount::ZERO, |s, m| s + of(p(2026, m)));
        assert_eq!(year, a("20634.35"));
    }

    /// 1 000,00 over 3 months: 333,33 + 333,33 + 333,34, then nothing.
    #[test]
    fn the_last_month_takes_the_rest() {
        let cost = a("1000");
        let of = |x: Period| month_amount(cost, Months::new(3), p(2026, 1), x);
        assert_eq!(of(p(2026, 3)), a("333.33"));
        assert_eq!(of(p(2026, 4)), a("333.34"));
        assert_eq!(of(p(2026, 5)), Amount::ZERO);
    }
}
