//! The straight-line method of an operating lease (closing step 14 `finance.lease_straight_line`;
//! НП(С)БО 14 розд. II, III): the payments of the term are recognised evenly by months, an
//! incomplete month by the number of days of the term in it.

use chrono::NaiveDate;
use kernel::{Amount, Exact, Period, Rounding};

/// Straight-line share of a month in a term `[start, end]` (closing step 14): 1 if the term covers
/// the month fully, otherwise the days of the term in it over its days.
pub fn month_share(start: NaiveDate, end: NaiveDate, month: Period) -> Exact {
    let whole = |n: i64| Exact::from(Amount::from_int(n));
    let first = month.first_day();
    let last = month.last_day();
    let from = first.max(start);
    let to = last.min(end);
    if to < from {
        return Exact::ZERO;
    }
    if from == first && to == last {
        return whole(1);
    }
    let covered = (to - from).num_days() + 1;
    let all = (last - first).num_days() + 1;
    whole(covered)
        .checked_div(whole(all))
        // saturate: the term has at least one day
        .unwrap_or(Exact::ZERO)
}

/// Months of the term `[start, end]` with the shares of the incomplete months.
pub fn term_months(start: NaiveDate, end: NaiveDate) -> Exact {
    let mut total = Exact::ZERO;
    let mut month = Period::of(start);
    let last = Period::of(end);
    loop {
        total += month_share(start, end, month);
        if month >= last {
            break;
        }
        month = month.next();
    }
    total
}

/// Straight-line amount recognised through the end of a month: `round2(total × months elapsed
/// / months of the term)` (cumulative rounding: the months add up to the total exactly).
pub fn straight_line_through(
    total: Amount,
    start: NaiveDate,
    end: NaiveDate,
    through: NaiveDate,
) -> Amount {
    if through < start {
        return Amount::ZERO;
    }
    if through >= end {
        return total;
    }
    let all = term_months(start, end);
    if all.is_zero() {
        return total;
    }
    let elapsed = term_months(start, through.min(end));
    // The month of `through` counts with its days up to `through` only when the term ends inside
    // it; a month end inside the term counts the full share of the month.
    (Exact::from(total) * elapsed)
        .checked_div(all)
        // saturate: the term has at least one day
        .unwrap_or(Exact::ZERO)
        .round(Rounding::Kopeck)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::test_util::{a, d};

    fn whole(n: i64) -> Exact {
        Exact::from(Amount::from_int(n))
    }

    #[test]
    fn straight_line_by_months() {
        let (s, e) = (d("2026-03-01"), d("2027-02-28"));
        assert_eq!(term_months(s, e), whole(12));
        assert_eq!(
            straight_line_through(a("120000"), s, e, d("2026-03-31")),
            a("10000")
        );
        assert_eq!(
            straight_line_through(a("120000"), s, e, d("2026-12-31")),
            a("100000")
        );
        // Half of March: 16 of 31 days.
        let s2 = d("2026-03-16");
        assert_eq!(
            month_share(s2, e, Period::new(2026, 3).unwrap()),
            whole(16).checked_div(whole(31)).unwrap()
        );
    }

    /// A term 16.03.2026–15.03.2027: March 2026 counts 16/31, April–February 11 months, March
    /// 2027 15/31 — 12 months in all; 120 000 over 12 months is 10 000 a month.
    #[test]
    fn incomplete_months_by_days() {
        let (s, e) = (d("2026-03-16"), d("2027-03-15"));
        assert_eq!(term_months(s, e), whole(12));
        // March: 120 000 × (16/31) / 12 = 5 161,290… → 5 161,29
        assert_eq!(
            straight_line_through(a("120000"), s, e, d("2026-03-31")),
            a("5161.29")
        );
        // Through April: 120 000 × (1 + 16/31) / 12 = 15 161,290… → 15 161,29.
        assert_eq!(
            straight_line_through(a("120000"), s, e, d("2026-04-30")),
            a("15161.29")
        );
        // Before the start nothing is recognized; from the end on, the whole amount is.
        assert_eq!(
            straight_line_through(a("120000"), s, e, d("2026-03-15")),
            Amount::ZERO
        );
        assert_eq!(
            straight_line_through(a("120000"), s, e, d("2027-03-15")),
            a("120000")
        );
        // A month outside the term has no share.
        assert_eq!(
            month_share(s, e, Period::new(2026, 2).unwrap()),
            Exact::ZERO
        );
    }
}
