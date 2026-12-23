//! An annual tax paid by quarterly advance payments and accrued monthly: the tax on
//! real estate (пп. 266.10.1 «б» ПКУ) and the transport tax (пп. 267.8.1 «б»).
//!
//! ```text
//! квартал = round2(річна / місяців × місяці кварталу), останній — залишок
//! місяць  = round2(повна річна / 12), останній місяць кварталу — залишок кварталу
//! ```
//!
//! «Останній» квартал is the last one with months of ownership: after a sale during the year
//! the quarter of the sale takes the remainder (примітки 17, 18 до J0312208, 13 до J0303604).

use chrono::NaiveDate;
use engine::prelude::*;
use kernel::{Month, Year};

pub(crate) fn period(year: Year, month: Month) -> Period {
    Period::from_parts(year, month)
}

/// Months of a year an object is owned: from the month the right arose, until the beginning of
/// the month it ended (пп. 266.8.1, 267.6.5 ПКУ).
pub fn owned_months(from: NaiveDate, to: Option<NaiveDate>, year: Year) -> [bool; 12] {
    let mut out = [false; 12];
    for (owned, month) in out.iter_mut().zip(Month::all()) {
        let p = period(year, month);
        *owned = Period::of(from) <= p && to.is_none_or(|t| p < Period::of(t));
    }
    out
}

/// The owned months of each quarter.
pub fn quarter_months(months: &[bool; 12]) -> [u32; 4] {
    let mut q = [0u32; 4];
    for (i, owned) in months.iter().enumerate() {
        if *owned {
            q[i / 3] += 1;
        }
    }
    q
}

/// Splits `due` (the annual amount for `count` months) into quarters: I–III by their share of
/// months (`by_months`); the last quarter with months takes the remainder.
pub fn quarters_of(due: Amount, q: &[u32; 4], by_months: impl Fn(u32) -> Amount) -> [Amount; 4] {
    let mut out = [Amount::ZERO; 4];
    let Some(last) = q.iter().rposition(|n| *n > 0) else {
        return out;
    };
    let mut sum = Amount::ZERO;
    for i in 0..last {
        if q[i] > 0 {
            out[i] = by_months(q[i]);
            sum += out[i];
        }
    }
    out[last] = due - sum;
    out
}

/// Monthly accruals: `monthly` for each owned month, the last owned month of a quarter takes
/// the remainder of the quarter.
pub fn months_of(
    months: &[bool; 12],
    quarters: &[Amount; 4],
    monthly: &[Amount; 12],
) -> [Amount; 12] {
    let mut out = [Amount::ZERO; 12];
    for (q, quarter) in quarters.iter().enumerate() {
        let idx: Vec<usize> = (q * 3..q * 3 + 3).filter(|i| months[*i]).collect();
        let Some((&last, rest)) = idx.split_last() else {
            continue;
        };
        let mut sum = Amount::ZERO;
        for i in rest {
            out[*i] = monthly[*i];
            sum += out[*i];
        }
        out[last] = *quarter - sum;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn y2026() -> Year {
        Year::new(2026).unwrap()
    }
    use crate::domain::units::{exact_div, int};
    use kernel::Rounding;

    fn a(s: &str) -> Amount {
        s.parse().unwrap()
    }

    #[test]
    fn quarters_and_months_of_a_shop_bought_in_may() {
        // 38 911,50 на рік; травень–грудень: 8 місяців → 25 941,00
        let owned = owned_months(NaiveDate::from_ymd_opt(2026, 5, 20).unwrap(), None, y2026());
        let due = a("25941.00");
        let qm = quarter_months(&owned);
        assert_eq!(qm, [0, 2, 3, 3]);
        let q = quarters_of(due, &qm, |n| {
            (exact_div(due.exact(), int(8)) * int(i64::from(n))).round(Rounding::Kopeck)
        });
        // 25 941 / 8 × 2 = 6 485,25; × 3 = 9 727,875 → 9 727,88; quarter IV takes the remainder
        // 9 727,87.
        assert_eq!(q, [Amount::ZERO, a("6485.25"), a("9727.88"), a("9727.87")]);
        let m = months_of(&owned, &q, &[a("3242.63"); 12]);
        // червень: 6 485,25 − 3 242,63 = 3 242,62; вересень: 9 727,88 − 6 485,26 = 3 242,62
        assert_eq!(m[4], a("3242.63"));
        assert_eq!(m[5], a("3242.62"));
        assert_eq!(m[8], a("3242.62"));
        assert_eq!(m.iter().fold(Amount::ZERO, |s, v| s + *v), due);
    }

    #[test]
    fn the_month_the_right_ended_is_not_owned() {
        // Sold on 10.08: the owner pays until the beginning of August (пп. 266.8.1), that is
        // January–July.
        let owned = owned_months(
            NaiveDate::from_ymd_opt(2020, 1, 1).unwrap(),
            NaiveDate::from_ymd_opt(2026, 8, 10),
            y2026(),
        );
        assert_eq!(quarter_months(&owned), [3, 3, 1, 0]);
    }
}
