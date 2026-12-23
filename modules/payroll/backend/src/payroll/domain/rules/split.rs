//! The rules that split an amount into parts that add up to it: the withholdings by settlement
//! accounts, a payment by an average by months and a civil-law fee by months.

use engine::prelude::*;
use kernel::trace::{Calc, Source, Val};

/// Splits withholdings between settlement accounts proportionally to the taxable income on each
/// account. Returns shares in the order of `weights`; all goes to the first account when the
/// weights are zero.
pub fn split_by_weights(total: Amount, weights: &[Amount]) -> Vec<Amount> {
    if weights.is_empty() {
        return Vec::new();
    }
    let w: Vec<Decimal> = weights.iter().map(|a| a.decimal()).collect();
    match Amount::allocate(total, &w) {
        Ok(shares) => shares,
        Err(_) => {
            let mut out = vec![Amount::ZERO; weights.len()];
            out[0] = total;
            out
        }
    }
}

/// Splits a total into month parts, one per entry of `days`, so that they add up to the total:
/// every month except the last gets `daily × days`, and the last gets the rest.
pub fn split_by_days(total: Amount, daily: Decimal, days: &[u32]) -> Vec<Amount> {
    let mut c = Calc::off();
    let total = c.amount("total", total, Source::Input);
    let daily = c.operand(
        "average",
        daily,
        kernel::trace::Unit::MoneyExact,
        Source::Input,
    );
    let days: Vec<Val> = days
        .iter()
        .map(|d| c.days("days", i64::from(*d), Source::Input))
        .collect();
    super::average::split_by_days_t(&mut c, &total, &daily, &days)
        .iter()
        .map(Val::amount)
        .collect()
}

/// Splits an amount by calendar days of month parts proportionally, the last part taking the
/// rest (civil-law acts over several months).
pub fn split_proportionally(total: Amount, days: &[u32]) -> Vec<Amount> {
    let mut c = Calc::off();
    let total = c.amount("fee", total, Source::Input);
    let weights: Vec<Val> = days
        .iter()
        .map(|d| c.count("weight", i64::from(*d), Source::Input))
        .collect();
    let all = c.count(
        "weights",
        days.iter().map(|d| i64::from(*d)).sum(),
        Source::Input,
    );
    split_proportionally_t(&mut c, &total, &weights, &all)
        .iter()
        .map(Val::amount)
        .collect()
}

/// [`split_proportionally`] with its trace: every part except the last is
/// `round2(total × weight / all)` (a weight of one is not multiplied, since `total × 1` is
/// `total`), and the last is `total − sum(the other parts)`; `all` is the sum of the weights.
pub fn split_proportionally_t(c: &mut Calc, total: &Val, weights: &[Val], all: &Val) -> Vec<Val> {
    if all.is_zero() || weights.is_empty() {
        return vec![total.clone()];
    }
    let mut out: Vec<Val> = Vec::with_capacity(weights.len());
    for (i, w) in weights.iter().enumerate() {
        if i + 1 == weights.len() {
            let last = if out.is_empty() {
                total.clone()
            } else {
                let used = c.sum(&out);
                c.sub(total, &used)
            };
            out.push(last);
        } else {
            let share = if w.decimal() == Decimal::ONE {
                total.clone()
            } else {
                c.mul(total, w)
            };
            let part = match c.div(&share, all) {
                Some(q) => c.money(&q),
                None => total.clone(),
            };
            out.push(part);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;
    use rust_decimal_macros::dec;

    use crate::payroll::domain::rules::average_pay;

    fn a(s: &str) -> Amount {
        s.parse().unwrap()
    }

    #[test]
    fn a_fee_by_months_is_traced() {
        // ч. 2 ст. 7 Закону № 2464-VI: the fee divided by the number of months
        let mut c = Calc::on();
        let fee = c.amount("fee", a("10000"), Source::Input);
        let w: Vec<Val> = (0..3)
            .map(|_| c.constant("monthShare", Decimal::ONE, kernel::trace::Unit::Count))
            .collect();
        let all = c.count("months", 3, Source::Input);
        let parts = split_proportionally_t(&mut c, &fee, &w, &all);
        let got: Vec<Amount> = parts.iter().map(Val::amount).collect();
        // 10 000 / 3 = 3 333,33 twice, the rest 3 333,34
        assert_eq!(got, vec![a("3333.33"), a("3333.33"), a("3333.34")]);
        assert_eq!(got, split_proportionally(a("10000"), &[1, 1, 1]));
        let trace = c.finish("payroll.gph_fee", &parts[2]).unwrap();
        assert!(trace.verify().is_ok());
    }

    #[test]
    fn withholding_split() {
        // 3 600 split by 15 000 / 5 000 → 2 700 / 900
        assert_eq!(
            split_by_weights(a("3600"), &[a("15000"), a("5000")]),
            vec![a("2700.00"), a("900.00")]
        );
        // Remainder to the largest weight: 100 / 3 parts.
        let parts = split_by_weights(a("100"), &[a("1"), a("1"), a("1")]);
        assert_eq!(parts.iter().copied().sum::<Amount>(), a("100.00"));
        // Zero weights → everything to the first account.
        assert_eq!(
            split_by_weights(a("10"), &[Amount::ZERO, Amount::ZERO]),
            vec![a("10.00"), Amount::ZERO]
        );
    }

    #[test]
    fn maternity_split_adds_up() {
        // G5: 657.53 × 126 = 82 848.78 by months 27/30/31/31/7
        let total = average_pay(a("657.53"), 126, dec!(100));
        assert_eq!(total, a("82848.78"));
        let parts = split_by_days(total, a("657.53").decimal(), &[27, 30, 31, 31, 7]);
        assert_eq!(
            parts,
            vec![
                a("17753.31"),
                a("19725.90"),
                a("20383.43"),
                a("20383.43"),
                a("4602.71")
            ]
        );
        // ESV by months: 3 905.73 + 4 339.70 + 4 484.35 + 4 484.35 + 1 012.60 = 18 226.73
        let esv: Amount = parts.iter().map(|p| p.mul_dec(dec!(0.22))).sum();
        assert_eq!(esv, a("18226.73"));
        // An act for 01.09–31.10 of 12 000: 30 / 61 and the rest.
        assert_eq!(
            split_proportionally(a("12000"), &[30, 31]),
            vec![a("5901.64"), a("6098.36")]
        );
    }
}
