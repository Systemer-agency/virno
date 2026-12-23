//! Annuity math: the equal monthly payment that repays a principal with its interest, and the
//! present value of equal lease payments at the end of each month (НП(С)БО 14 розд. II п. 1). Exact
//! decimals, no floats.

use kernel::{Amount, Exact, Percent, Rounding};

use super::interest::monthly_rate;

/// One.
fn one() -> Exact {
    Exact::from(Amount::from_int(1))
}

/// A whole number as an exact value.
fn whole(n: u32) -> Exact {
    Exact::from(Amount::from_int(i64::from(n)))
}

/// `(1 + i)^n` by repeated multiplication (exact decimals, no floats).
fn growth(i: Exact, n: u32) -> Exact {
    let mut g = one();
    for _ in 0..n {
        g = g * (one() + i);
    }
    g
}

/// Annuity payment `round2(P · i / (1 − (1 + i)^−n))`, or `P / n` without interest, to the kopeck
/// (the practice of the banks, (unverified)).
pub fn annuity_payment(principal: Amount, rate: Percent, n: u32) -> Amount {
    if n == 0 {
        return principal;
    }
    let i = monthly_rate(rate);
    let p = Exact::from(principal);
    if i.is_zero() {
        return p
            .checked_div(whole(n))
            // saturate: n is a positive count of payments: the division does not fail
            .unwrap_or(Exact::ZERO)
            .round(Rounding::Kopeck);
    }
    let g = growth(i, n);
    // P · i / (1 − 1/g) = P · i · g / (g − 1)
    (p * i * g)
        .checked_div(g - one())
        // saturate: the divisor g − 1 is positive: a zero rate returned above
        .unwrap_or(Exact::ZERO)
        .round(Rounding::Kopeck)
}

/// Present value of `n` equal month-end payments at the monthly rate of `rate`:
/// `payment × (1 − (1 + i)^−n) / i` (НП(С)БО 14 розд. II п. 1), to the kopeck.
pub fn present_value(payment: Amount, rate: Percent, n: u32) -> Amount {
    let i = monthly_rate(rate);
    let pay = Exact::from(payment);
    if i.is_zero() {
        return (pay * whole(n)).round(Rounding::Kopeck);
    }
    let g = growth(i, n);
    // saturate: the growth factor g = (1 + i)^n is at least one
    let discount = one() - one().checked_div(g).unwrap_or(Exact::ZERO);
    (pay * discount)
        .checked_div(i)
        // saturate: the rate is not zero: a zero rate returned above
        .unwrap_or(Exact::ZERO)
        .round(Rounding::Kopeck)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::test_util::a;

    fn pct(n: i64) -> Percent {
        Percent::from_int(n)
    }

    #[test]
    fn annuity_of_a_two_year_loan_of_240_000() {
        // 240 000 · 0,015 / (1 − 1,015^−24) = 11 981,778… → 11 981,78
        assert_eq!(annuity_payment(a("240000"), pct(18), 24), a("11981.78"));
    }

    #[test]
    fn annuity_of_a_year_at_one_percent_a_month() {
        // I = 12 / 1200 = 0,01; 1,01^12 = 1,126 825 030…; 100 000 · 0,01 · 1,126 825 03 / 0,126 825
        // 03 = 8 884,878 8… → 8 884,88.
        assert_eq!(annuity_payment(a("100000"), pct(12), 12), a("8884.88"));
    }

    #[test]
    fn annuity_without_interest_or_payments() {
        // No interest: equal parts 1 200 / 12 = 100,00; no payments: the principal itself.
        assert_eq!(annuity_payment(a("1200"), Percent::ZERO, 12), a("100.00"));
        assert_eq!(annuity_payment(a("1200"), pct(18), 0), a("1200"));
    }

    #[test]
    fn present_value_of_the_case_fin_ls1() {
        // 10 000 × (1 − 1,01^−36) / 0,01 = 301 075,05
        assert_eq!(present_value(a("10000"), pct(12), 36), a("301075.05"));
    }

    #[test]
    fn present_value_without_a_rate_is_the_sum_of_the_payments() {
        // 12 × 1 000,00 = 12 000,00: there is nothing to discount.
        assert_eq!(present_value(a("1000"), Percent::ZERO, 12), a("12000"));
    }
}
