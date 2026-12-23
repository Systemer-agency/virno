//! Calendar factors of the flows: the season of a month, the weight of a weekday and the spread of
//! a monthly count over the days of the month. Integers only (per mille), so the counts are exact
//! and the same on every machine.
//!
//! The production calendar of Ukraine (holidays, transferred days) belongs to the accounting core
//! (`engine::calendar::NormCalendar`, read from the norms in a database). The generators spread by
//! weekday (`kernel::dates::is_weekday`), because the demo dates fall under martial law, when every
//! weekday is a working day. A part passes this as the weight to [`spread`]:
//! `spread(n, date, |d| if kernel::dates::is_weekday(d) { 1000 } else { 0 })`.

use chrono::{Datelike, NaiveDate, Weekday};
use kernel::Period;

/// The season of trade by month in per mille (January 700 … December 1 350, peaks before Easter
/// and in November–December); the mean of the year is about 1 000.
pub const SEASON_PER_MILLE: [u32; 12] = [
    700, 800, 950, 1050, 1000, 950, 900, 950, 1050, 1100, 1250, 1350,
];

/// The season of month `month` (1–12) in per mille (1 000 outside 1–12).
pub fn season(month: u32) -> u32 {
    // A number outside 1–12 is not a month: the mean season (as documented above).
    kernel::Month::new(month)
        // saturate: the demo: a number outside 1–12 is not a month, so it gets the mean season
        .ok()
        .and_then(|m| SEASON_PER_MILLE.get(usize::from(m.index0())))
        .copied()
        // saturate: the demo: a number outside 1–12 is not a month, so it gets the mean season
        .unwrap_or(1000)
}

/// `per_month` at the season of `month`, rounded half up (at least 1 when `per_month` is not 0).
pub fn seasonal(per_month: u32, month: u32) -> u32 {
    if per_month == 0 {
        return 0;
    }
    let v = (u64::from(per_month) * u64::from(season(month)) + 500) / 1000;
    // saturate: the demo: a count above u32 is capped
    u32::try_from(v).unwrap_or(u32::MAX).max(1)
}

/// The sum of the weights of the days that `take` picks.
fn weighted(days: &[NaiveDate], weights: &[u64], take: impl Fn(NaiveDate) -> bool) -> u64 {
    days.iter()
        .zip(weights)
        .filter(|&(d, _)| take(*d))
        .map(|(_, w)| w)
        .sum()
}

/// The weight of a weekday in per mille: Monday–Thursday 1 000, Friday 1 100, Saturday 300,
/// Sunday 0.
pub fn weekday_per_mille(date: NaiveDate) -> u32 {
    match date.weekday() {
        Weekday::Fri => 1100,
        Weekday::Sat => 300,
        Weekday::Sun => 0,
        Weekday::Mon | Weekday::Tue | Weekday::Wed | Weekday::Thu => 1000,
    }
}

/// Saturday or Sunday.
pub fn is_weekend(date: NaiveDate) -> bool {
    matches!(date.weekday(), Weekday::Sat | Weekday::Sun)
}

/// Monday to Friday get 1 000, the weekend 0: the weight of office work without holidays.
pub fn weekdays_only(date: NaiveDate) -> u32 {
    if is_weekend(date) { 0 } else { 1000 }
}

/// How many of the `total` events in the month of `date` fall on `date`, with the days weighted by
/// `weight`. The daily counts of a month add up to exactly `total` (the cumulative share is rounded
/// down, day by day). A month whose weights are all zero puts everything on its last day.
pub fn spread(total: u32, date: NaiveDate, weight: impl Fn(NaiveDate) -> u32) -> u32 {
    let period = Period::of(date);
    let days: Vec<NaiveDate> = period
        .first_day()
        .iter_days()
        .take_while(|d| *d <= period.last_day())
        .collect();
    let weights: Vec<u64> = days.iter().map(|d| u64::from(weight(*d))).collect();
    let all: u64 = weights.iter().sum();
    if all == 0 {
        return if date == period.last_day() { total } else { 0 };
    }
    let before: u64 = weighted(&days, &weights, |d| d < date);
    let through: u64 = weighted(&days, &weights, |d| d <= date);
    let share = |w: u64| u64::from(total) * w / all;
    // saturate: the demo: a share of a count fits u32 (at most the total)
    u32::try_from(share(through) - share(before)).unwrap_or(0)
}

/// The Mondays of a month (hires, weekly orders).
pub fn mondays(period: Period) -> Vec<NaiveDate> {
    period
        .first_day()
        .iter_days()
        .take_while(|d| *d <= period.last_day())
        .filter(|d| d.weekday() == Weekday::Mon)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    #[test]
    fn factors() {
        assert_eq!(season(1), 700);
        assert_eq!(season(12), 1350);
        assert_eq!(season(0), 1000);
        assert_eq!(seasonal(130, 12), 176);
        assert_eq!(seasonal(1, 1), 1);
        // 17.11.2026 is a Tuesday
        assert_eq!(weekday_per_mille(d("2026-11-17")), 1000);
        assert_eq!(weekday_per_mille(d("2026-11-22")), 0);
        assert!(is_weekend(d("2026-11-21")));
        assert_eq!(mondays(Period::new(2026, 11).unwrap()).len(), 5);
    }

    #[test]
    fn spread_puts_nothing_on_sundays() {
        let p = Period::new(2026, 11).unwrap();
        let days: Vec<u32> = p
            .first_day()
            .iter_days()
            .take_while(|x| *x <= p.last_day())
            .map(|x| spread(130, x, weekday_per_mille))
            .collect();
        assert_eq!(days.iter().sum::<u32>(), 130);
        assert_eq!(days[21], 0, "22.11.2026 is a Sunday");
        assert_eq!(spread(5, d("2026-11-29"), |_| 0), 0);
        assert_eq!(spread(5, d("2026-11-30"), |_| 0), 5);
    }

    proptest! {
        // The daily counts of a month always add up to the total, whatever the weights.
        #[test]
        fn spread_is_exact(total in 0u32..10_000, y in 2025i32..2031, m in 1u32..=12, salt in 0u32..7) {
            let p = Period::new(y, m).unwrap();
            let sum: u32 = p.first_day().iter_days().take_while(|x| *x <= p.last_day())
                .map(|x| spread(total, x, |day| (day.day() * 37 + salt) % 5 * 250)).sum();
            prop_assert_eq!(sum, total);
        }
    }
}
