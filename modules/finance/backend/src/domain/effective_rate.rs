//! The effective interest rate (НП(С)БО 12 п. 3; НП(С)БО 13 п. 29, 31): the rate that discounts the
//! cash flows of a schedule to the amount at which the liability was first recognised (the
//! principal less the fee for granting the loan). The present value of the remaining flows at this
//! rate is the amortised cost of the liability on a date.
//!
//! The rate is per day of the contract's day count base (30/360: a month has 30 days), compounded:
//! `(1 + i)^n` for `n` days. A monthly schedule under 30/360 has the monthly rate `(1 + i)^30 − 1`
//! (1,550216 % for the principal at the end of the term, 1,591358 % for equal parts).

use kernel::{Amount, Exact};

/// A whole number as an exact value.
fn whole(n: i64) -> Exact {
    Exact::from(Amount::from_int(n))
}

/// `base^n` by squaring.
pub fn pow(base: Exact, mut n: u32) -> Exact {
    let mut result = whole(1);
    let mut b = base;
    while n > 0 {
        if n & 1 == 1 {
            result = result * b;
        }
        n >>= 1;
        if n > 0 {
            b = b * b;
        }
    }
    result
}

/// A cash flow of the schedule: its position, in days of the base from the start, and its amount.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Flow {
    pub day: u32,
    pub amount: Amount,
}

/// The value at the position `at` of the flows after it at the daily rate `rate` (unrounded).
pub fn present_value(flows: &[Flow], rate: Exact, at: u32) -> Exact {
    let factor = whole(1) + rate;
    flows
        .iter()
        .filter(|f| f.day >= at)
        .map(|f| {
            Exact::from(f.amount)
                .checked_div(pow(factor, f.day - at))
                // saturate: the discount factor is positive: the division does not fail
                .unwrap_or(Exact::ZERO)
        })
        .sum()
}

/// The daily rate at which the flows are worth `target` at the start; `None` if no rate in [0; 1 %]
/// gives that (the flows are worth less than the target even without interest, or there are none).
pub fn daily_rate(flows: &[Flow], target: Amount) -> Option<Exact> {
    if flows.is_empty() || !target.is_positive() {
        return None;
    }
    let target = Exact::from(target);
    // 0,01 a day
    let (mut lo, mut hi) = (Exact::ZERO, Exact::from(Amount::from_scaled(1)));
    if present_value(flows, lo, 0) < target || present_value(flows, hi, 0) > target {
        return None;
    }
    // The value falls as the rate grows: bisection to 1e-16 per day.
    let two = whole(2);
    for _ in 0..60 {
        // saturate: the divisor is two
        let mid = (lo + hi).checked_div(two).unwrap_or(lo);
        if present_value(flows, mid, 0) > target {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    (lo + hi).checked_div(two)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::test_util::a;
    use kernel::Rounding;

    /// 240 000,00 for 24 months at 18 % (30/360, 3 600,00 a month) with a fee of 2 400,00: the
    /// liability starts at 237 600,00.
    fn bullet() -> Vec<Flow> {
        (1..=24)
            .map(|k| Flow {
                day: k * 30,
                amount: if k == 24 { a("243600") } else { a("3600") },
            })
            .collect()
    }

    #[test]
    fn the_monthly_effective_rate_of_the_audit() {
        let flows = bullet();
        let i = daily_rate(&flows, a("237600")).expect("rate");
        // The monthly rate, % to six decimals: (1 + i)^30 − 1.
        let monthly = (pow(whole(1) + i, 30) - whole(1)) * whole(100);
        assert_eq!(
            monthly
                .decimal()
                .round_dp_with_strategy(6, kernel::ROUNDING)
                .to_string(),
            "1.550216"
        );
        // The first month: 237 600 × 1,550216 % − 3 600 = 83,31 of the fee after the first payment:
        // the flows from the second one on.
        let after = present_value(&flows[1..], i, 30);
        assert_eq!(
            (Exact::from(a("240000")) - after).round(Rounding::Kopeck),
            a("2316.69")
        );
        // Nothing is left after the last payment.
        assert_eq!(present_value(&flows, i, 721), Exact::ZERO);
        // The flows (326 400,00) are worth less than the target even without interest.
        assert!(daily_rate(&flows, a("400000")).is_none());
        assert!(daily_rate(&[], a("1")).is_none());
    }

    #[test]
    fn powers() {
        assert_eq!(pow(whole(2), 10), whole(1024));
        assert_eq!(pow(Exact::from(a("1.5")), 0), whole(1));
    }
}
