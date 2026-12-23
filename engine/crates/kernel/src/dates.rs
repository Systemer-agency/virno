//! Total operations on dates: no `Option` to unwrap and no panic at run time.
//!
//! * [`date!`](crate::date) is a constant date checked by the compiler: `date!(2026, 2, 30)` does
//!   not compile (the check runs in a `const` block, where a failed check is a compile error);
//! * the first and last day of a date's month, quarter and year ([`first_day_of_month`],
//!   [`last_day_of_month`], [`first_day_of_quarter`], [`last_day_of_quarter`],
//!   [`first_day_of_year`], [`last_day_of_year`]) exist for every date, because chrono's range is
//!   made of whole years (1 January of its first year to 31 December of its last);
//! * steps: [`next_day`], [`prev_day`], [`add_days`], [`add_months`] (the day is cut to the end of
//!   a shorter month: 31.01 + 1 month = 28.02, or 29.02 in a leap year), [`add_years`],
//!   [`checked_add_years`]; the days of a range: [`days_through`];
//! * a year given by its number: [`year_last_day`], [`is_leap_year`].
//!
//! Calendar arithmetic uses these names, not a literal (`add_months(d, 12)`,
//! `from_ymd_opt(y, 12, 31)`), because the `law-literals` rule of `cargo xtask check-deps` treats a
//! literal date shift as a statutory term.
//!
//! A step saturates at [`Date::MIN`] / [`Date::MAX`] instead of failing. The engine accepts dates
//! of the years [`crate::MIN_YEAR`]..=[`crate::MAX_YEAR`] ([`crate::parse_date`]), and chrono's
//! range is ±262 000 years, so no accounting calculation reaches the saturation: that would take
//! steps of more than 260 000 years from an accepted date. The engine also uses [`Date::MAX`] for
//! the missing end of an open range.
//!
//! A year, a month and an accounting period have their own total helpers: [`crate::Year`]
//! (`first_day`, `last_day`), [`crate::Period`] (`first_day`, `last_day`, `of`),
//! [`crate::DayOfMonth::in_month`] (the day of a month, cut to a shorter month), and
//! [`crate::Days::between`] (the days of a range).
//!
//! ```
//! use kernel::{Date, date, dates};
//! const NEW_YEAR: Date = date!(2026, 1, 1);
//! let d = date!(2026, 1, 31);
//! assert_eq!(dates::add_months(d, 1), date!(2026, 2, 28));
//! assert_eq!(dates::add_months(date!(2028, 1, 31), 1), date!(2028, 2, 29));
//! assert_eq!(dates::last_day_of_quarter(d), date!(2026, 3, 31));
//! assert_eq!(dates::first_day_of_year(d), NEW_YEAR);
//! assert_eq!(dates::days_through(d, date!(2026, 2, 2)).count(), 3);
//! ```
//!
//! A date that does not exist does not compile:
//!
//! ```compile_fail,E0080
//! let _ = kernel::date!(2026, 2, 30);
//! ```
//!
//! ```compile_fail,E0080
//! let _ = kernel::date!(2026, 13, 1);
//! ```
//!
//! The parts must be constants. A date from values known only at run time is made by
//! [`crate::Year`], [`crate::Period`], [`crate::DayOfMonth`] or by parsing:
//!
//! ```compile_fail,E0435
//! let year = 2026;
//! let _ = kernel::date!(year, 1, 1);
//! ```

use chrono::{Datelike, Days as ChronoDays, Months as ChronoMonths};

use crate::Date;

/// A constant date `(year, month, day)`, checked at compile time: the parts must be constants,
/// and a date that does not exist (`date!(2026, 2, 30)`) is a compile error, not a panic.
///
/// ```
/// use kernel::{Date, date};
/// const EPOCH: Date = date!(1899, 12, 31);
/// assert_eq!(date!(2026, 3, 15).to_string(), "2026-03-15");
/// ```
#[macro_export]
macro_rules! date {
    ($year:expr, $month:expr, $day:expr $(,)?) => {
        // A `const` block: a date that does not exist stops the compilation, it never panics at run
        // time.
        const {
            match $crate::Date::from_ymd_opt($year, $month, $day) {
                ::core::option::Option::Some(date) => date,
                ::core::option::Option::None => {
                    ::core::panic!("date!: no such date in the calendar")
                }
            }
        }
    };
}

/// The open start of a date range stored as text `РРРР-ММ-ДД` (0001-01-01). It is a technical bound
/// that compares below every date, not a date set by law.
pub const OPEN_START: Date = crate::date!(1, 1, 1);

/// The open end of a date range (9999-12-31, the last date with a four-digit year): «no end» for a
/// range that includes everything from its start on. It is a technical bound, not a date set by
/// law.
pub const OPEN_END: Date = crate::date!(9999, 12, 31);

/// The first day of the first year the engine accepts from users ([`crate::MIN_YEAR`]): «початок
/// часу» of a check of input and of a range read from the beginning of the books.
pub const FIRST_ACCEPTED: Date = crate::date!(1900, 1, 1);

/// A constant month `(year, month)` as a [`crate::Period`], checked at compile time like [`date!`]:
/// `period!(2026, 13)` and non-constant parts do not compile. Use it for validity periods written
/// in code (the first and last reporting period of a form, an edition of an official form) instead
/// of `Period::new(y, m).ok()`, which silently drops an impossible month.
///
/// ```
/// use kernel::{Period, period};
/// const FIRST: Period = period!(2025, 3);
/// assert_eq!(FIRST, Period::new(2025, 3).unwrap());
/// ```
///
/// ```compile_fail,E0080
/// let _ = kernel::period!(2026, 13);
/// ```
#[macro_export]
macro_rules! period {
    ($year:expr, $month:expr $(,)?) => {
        // A `const` block: a month that does not exist stops the compilation.
        const {
            match $crate::Period::checked($year, $month) {
                ::core::option::Option::Some(period) => period,
                ::core::option::Option::None => {
                    ::core::panic!("period!: no such month (1..=12, years 1..=9999)")
                }
            }
        }
    };
}

/// A date that exists by construction: the first or last day of a month, quarter or year of an
/// existing date (chrono's range is made of whole years), or of a [`crate::Year`] /
/// [`crate::Period`] whose year is within chrono's range. This is the only place where the kernel
/// turns such parts into a `Date`. Callers state why the date exists, and the property tests of
/// this module cover chrono's whole range up to its ends.
#[expect(
    clippy::expect_used,
    reason = "the callers pass the parts of a date that exists by construction (see the doc)"
)]
pub(crate) fn existing(date: Option<Date>) -> Date {
    date.expect("the date exists by construction (kernel::dates::existing)")
}

/// The first day of the month of `date`.
#[must_use]
pub fn first_day_of_month(date: Date) -> Date {
    // Day 1 of an existing month exists.
    existing(date.with_day(1))
}

/// The last day of the month of `date` (28, 29, 30 or 31).
#[must_use]
pub fn last_day_of_month(date: Date) -> Date {
    crate::Period::of(date).last_day()
}

/// The first day of the quarter of `date` (1 January, 1 April, 1 July, 1 October).
#[must_use]
pub fn first_day_of_quarter(date: Date) -> Date {
    crate::Period::of(date).quarter_start().first_day()
}

/// The last day of the quarter of `date` (31 March, 30 June, 30 September, 31 December).
#[must_use]
pub fn last_day_of_quarter(date: Date) -> Date {
    crate::Period::of(date)
        .quarter_start()
        .add_months(2)
        .last_day()
}

/// 1 January of the year of `date`.
#[must_use]
pub fn first_day_of_year(date: Date) -> Date {
    // chrono's range starts on 1 January, so the first day of each of its years exists
    existing(Date::from_ymd_opt(date.year(), 1, 1))
}

/// 31 December of the year of `date`.
#[must_use]
pub fn last_day_of_year(date: Date) -> Date {
    // chrono's range ends on 31 December, so the last day of each of its years exists
    existing(Date::from_ymd_opt(date.year(), 12, 31))
}

/// The end of an open date range in the books: the last day of the last year the engine accepts
/// ([`crate::MAX_YEAR`]). Used where a query needs a bound but any later date counts (for example,
/// the turnovers of the accruals for a month of action recorded at any time after it). It is not
/// [`Date::MAX`], because the books store dates as `YYYY-MM-DD` text, which cannot hold chrono's
/// largest year.
pub const fn open_end() -> Date {
    crate::date!(crate::MAX_YEAR, 12, 31)
}

/// The day after `date`; [`Date::MAX`] stays unchanged (see the module doc). To loop over the days
/// of a range use [`days_through`], which always ends at `to`.
#[must_use]
pub fn next_day(date: Date) -> Date {
    // saturate: at chrono's last day, 260 000 years past the dates of the books
    date.succ_opt().unwrap_or(Date::MAX)
}

/// The day before `date`; [`Date::MIN`] stays unchanged (see the module doc).
#[must_use]
pub fn prev_day(date: Date) -> Date {
    // saturate: at chrono's first day, 260 000 years before the dates of the books
    date.pred_opt().unwrap_or(Date::MIN)
}

/// `date` moved by `days` (back if negative), saturating at the ends of chrono's range.
#[must_use]
pub fn add_days(date: Date, days: i64) -> Date {
    let moved = if days >= 0 {
        date.checked_add_days(ChronoDays::new(days.unsigned_abs()))
    } else {
        date.checked_sub_days(ChronoDays::new(days.unsigned_abs()))
    };
    // saturate: at the ends of chrono's range, far from the dates of the books
    moved.unwrap_or(if days >= 0 { Date::MAX } else { Date::MIN })
}

/// `date` moved by `months` (back if negative), with the day cut to the end of a shorter month
/// (31.01 + 1 = 28.02, 29.02 in a leap year; 31.03 − 1 = 28.02), saturating at the ends of chrono's
/// range.
#[must_use]
pub fn add_months(date: Date, months: i32) -> Date {
    let n = ChronoMonths::new(months.unsigned_abs());
    let moved = if months >= 0 {
        date.checked_add_months(n)
    } else {
        date.checked_sub_months(n)
    };
    // saturate: at the ends of chrono's range, far from the dates of the books
    moved.unwrap_or(if months >= 0 { Date::MAX } else { Date::MIN })
}

/// `date` moved by whole years (back if negative): [`add_months`] with twelve months per year, so
/// 29.02 becomes 28.02 in a common year. Saturates at the ends of chrono's range.
#[must_use]
pub fn add_years(date: Date, years: i32) -> Date {
    add_months(date, years.saturating_mul(12))
}

/// `date` moved forward by whole years, `None` past the end of chrono's range: the checked form
/// of [`add_years`] (`date.checked_add_months(Months::new(12 * years))`).
#[must_use]
pub fn checked_add_years(date: Date, years: u32) -> Option<Date> {
    date.checked_add_months(ChronoMonths::new(years.checked_mul(12)?))
}

/// 31 December of `year`; `None` for a year outside chrono's range.
#[must_use]
pub fn year_last_day(year: i32) -> Option<Date> {
    Date::from_ymd_opt(year, 12, 31)
}

/// Whether `year` has 366 days (29 February exists).
#[must_use]
pub fn is_leap_year(year: i32) -> bool {
    Date::from_ymd_opt(year, 2, 29).is_some()
}

/// Whether `date` is Monday to Friday. This is not the Ukrainian production calendar, whose
/// holidays and transferred days off are core norms (`engine::calendar::NormCalendar`); the demo
/// data generators use it to spread their documents over weekdays.
#[must_use]
pub fn is_weekday(date: Date) -> bool {
    !matches!(date.weekday(), chrono::Weekday::Sat | chrono::Weekday::Sun)
}

/// Orthodox Easter of `year` as a Gregorian date: the Julian computus (Meeus), shifted by the
/// difference between the Julian and Gregorian calendars in that century (13 days in 1900–2099).
/// This is an algorithm, not a norm: the core norm `holidays` lists which movable feasts are public
/// holidays (ст. 73 КЗпП).
#[must_use]
pub fn orthodox_easter(year: crate::Year) -> Date {
    let y = year.get();
    let a = y.rem_euclid(4);
    let b = y.rem_euclid(7);
    let c = y.rem_euclid(19);
    let d = (19 * c + 15).rem_euclid(30);
    let e = (2 * a + 4 * b - d + 34).rem_euclid(7);
    // Julian Easter is 22 March + (d + e) days in the Julian calendar; the Gregorian date is later
    // by the number of days the Julian calendar lags in that century
    let lag = y.div_euclid(100) - y.div_euclid(400) - 2;
    let march_22 = crate::DayOfMonth::of(22).in_month(year.first_period().add_months(2));
    add_days(march_22, i64::from(d + e + lag))
}

/// Orthodox Trinity (Pentecost) of `year`: the 50th day of Easter, Easter + 49 days.
#[must_use]
pub fn orthodox_trinity(year: crate::Year) -> Date {
    add_days(orthodox_easter(year), 49)
}

/// The days `from..=to`, in order; none when `to` is before `from`.
pub fn days_through(from: Date, to: Date) -> impl Iterator<Item = Date> {
    std::iter::successors((from <= to).then_some(from), move |d| {
        d.succ_opt().filter(|next| *next <= to)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn d(y: i32, m: u32, day: u32) -> Date {
        Date::from_ymd_opt(y, m, day).unwrap()
    }

    #[test]
    fn orthodox_easter_and_trinity() {
        let y = |y| crate::Year::new(y).unwrap();
        // Known dates of Orthodox Easter.
        for (year, m, day) in [
            (2000, 4, 30),
            (2014, 4, 20),
            (2015, 4, 12),
            (2017, 4, 16),
            (2021, 5, 2),
            (2022, 4, 24),
            (2023, 4, 16),
            (2024, 5, 5),
            (2025, 4, 20),
            (2026, 4, 12),
            (2027, 5, 2),
            (2100, 5, 2),
        ] {
            assert_eq!(orthodox_easter(y(year)), d(year, m, day), "{year}");
        }
        // Trinity = Easter + 49: 12.04.2026 → 31.05.2026; 24.04.2022 → 12.06.2022
        assert_eq!(orthodox_trinity(y(2026)), d(2026, 5, 31));
        assert_eq!(orthodox_trinity(y(2022)), d(2022, 6, 12));
    }

    #[test]
    fn constant_dates() {
        const D: Date = crate::date!(2026, 2, 28);
        assert_eq!(D, d(2026, 2, 28));
        assert_eq!(crate::date!(2028, 2, 29), d(2028, 2, 29));
        assert_eq!(crate::date!(9999, 12, 31,), d(9999, 12, 31));
    }

    #[test]
    fn bounds_of_month_quarter_year() {
        let x = d(2026, 5, 17);
        assert_eq!(first_day_of_month(x), d(2026, 5, 1));
        assert_eq!(last_day_of_month(x), d(2026, 5, 31));
        assert_eq!(last_day_of_month(d(2026, 2, 3)), d(2026, 2, 28));
        assert_eq!(last_day_of_month(d(2028, 2, 3)), d(2028, 2, 29));
        assert_eq!(first_day_of_quarter(x), d(2026, 4, 1));
        assert_eq!(last_day_of_quarter(x), d(2026, 6, 30));
        assert_eq!(last_day_of_quarter(d(2026, 11, 1)), d(2026, 12, 31));
        assert_eq!(first_day_of_year(x), d(2026, 1, 1));
        assert_eq!(last_day_of_year(x), d(2026, 12, 31));
    }

    #[test]
    fn the_ends_of_chrono_are_whole_years() {
        // what `existing` relies on
        assert_eq!((Date::MIN.month(), Date::MIN.day()), (1, 1));
        assert_eq!((Date::MAX.month(), Date::MAX.day()), (12, 31));
        for x in [Date::MIN, Date::MAX] {
            assert_eq!(first_day_of_year(x).year(), x.year());
            assert_eq!(last_day_of_year(x).year(), x.year());
            assert_eq!(first_day_of_month(x).month(), x.month());
            assert_eq!(last_day_of_month(x).month(), x.month());
            assert_eq!(first_day_of_quarter(x).year(), x.year());
            assert_eq!(last_day_of_quarter(x).year(), x.year());
        }
    }

    #[test]
    fn steps() {
        assert_eq!(next_day(d(2026, 12, 31)), d(2027, 1, 1));
        assert_eq!(prev_day(d(2026, 3, 1)), d(2026, 2, 28));
        assert_eq!(add_days(d(2026, 1, 1), 59), d(2026, 3, 1));
        assert_eq!(add_days(d(2026, 3, 1), -1), d(2026, 2, 28));
        assert_eq!(add_months(d(2026, 1, 31), 1), d(2026, 2, 28));
        assert_eq!(add_months(d(2028, 1, 31), 1), d(2028, 2, 29));
        assert_eq!(add_months(d(2026, 3, 31), -1), d(2026, 2, 28));
        assert_eq!(add_months(d(2026, 3, 15), -15), d(2024, 12, 15));
        assert_eq!(add_months(d(2026, 3, 15), 0), d(2026, 3, 15));
        // The saturation at the ends of chrono's range.
        assert_eq!(next_day(Date::MAX), Date::MAX);
        assert_eq!(prev_day(Date::MIN), Date::MIN);
        assert_eq!(add_days(Date::MAX, 1), Date::MAX);
        assert_eq!(add_days(Date::MIN, -1), Date::MIN);
        assert_eq!(add_days(d(2026, 1, 1), i64::MAX), Date::MAX);
        assert_eq!(add_days(d(2026, 1, 1), i64::MIN), Date::MIN);
        assert_eq!(add_months(d(2026, 1, 1), i32::MAX), Date::MAX);
        assert_eq!(add_months(d(2026, 1, 1), i32::MIN), Date::MIN);
    }

    #[test]
    fn whole_years() {
        assert_eq!(add_years(d(2028, 2, 29), 1), d(2029, 2, 28));
        assert_eq!(add_years(d(2026, 3, 15), -1), d(2025, 3, 15));
        assert_eq!(add_years(d(2026, 12, 31), 1), d(2027, 12, 31));
        assert_eq!(add_years(Date::MAX, 1), Date::MAX);
        assert_eq!(add_years(d(2026, 1, 1), i32::MIN), Date::MIN);
        assert_eq!(checked_add_years(d(2028, 2, 29), 18), Some(d(2046, 2, 28)));
        assert_eq!(checked_add_years(Date::MAX, 1), None);
        assert_eq!(checked_add_years(d(2026, 1, 1), u32::MAX), None);
        assert_eq!(year_last_day(2026), Some(d(2026, 12, 31)));
        assert_eq!(year_last_day(Date::MAX.year() + 1), None);
        assert!(is_leap_year(2028) && is_leap_year(2000));
        assert!(!is_leap_year(2026) && !is_leap_year(1900));
    }

    #[test]
    fn ranges_of_days() {
        let days: Vec<Date> = days_through(d(2026, 2, 27), d(2026, 3, 1)).collect();
        assert_eq!(days, vec![d(2026, 2, 27), d(2026, 2, 28), d(2026, 3, 1)]);
        assert_eq!(days_through(d(2026, 3, 1), d(2026, 2, 28)).count(), 0);
        assert_eq!(days_through(d(2026, 3, 1), d(2026, 3, 1)).count(), 1);
        // The last day of chrono's range ends the range, without a panic.
        let last: Vec<Date> = days_through(prev_day(Date::MAX), Date::MAX).collect();
        assert_eq!(last, vec![prev_day(Date::MAX), Date::MAX]);
    }

    fn any_date() -> impl Strategy<Value = Date> {
        let (min, max) = (Date::MIN.num_days_from_ce(), Date::MAX.num_days_from_ce());
        prop_oneof![
            (min..=max).prop_map(|n| Date::from_num_days_from_ce_opt(n).unwrap()),
            (min..=min + 400).prop_map(|n| Date::from_num_days_from_ce_opt(n).unwrap()),
            (max - 400..=max).prop_map(|n| Date::from_num_days_from_ce_opt(n).unwrap()),
        ]
    }

    proptest! {
        #[test]
        fn bounds_contain_the_date(x in any_date()) {
            prop_assert!(first_day_of_month(x) <= x && x <= last_day_of_month(x));
            prop_assert!(first_day_of_quarter(x) <= first_day_of_month(x));
            prop_assert!(last_day_of_month(x) <= last_day_of_quarter(x));
            prop_assert!(first_day_of_year(x) <= first_day_of_quarter(x));
            prop_assert!(last_day_of_quarter(x) <= last_day_of_year(x));
            prop_assert_eq!(first_day_of_month(x).day(), 1);
            prop_assert_eq!(last_day_of_month(x).month(), next_day(last_day_of_month(x)).pred_opt().unwrap().month());
            prop_assert_eq!(first_day_of_quarter(x).month() % 3, 1);
            prop_assert_eq!(last_day_of_quarter(x).month() % 3, 0);
        }

        #[test]
        fn years_are_twelve_months(x in any_date(), n in -200i32..=200) {
            prop_assert_eq!(add_years(x, n), add_months(x, n * 12));
            if let Ok(k) = u32::try_from(n) {
                prop_assert_eq!(checked_add_years(x, k), x.checked_add_months(ChronoMonths::new(k * 12)));
            }
        }

        #[test]
        fn months_are_cut_to_the_end(x in any_date(), n in -2400i32..=2400) {
            let moved = add_months(x, n);
            if moved != Date::MAX && moved != Date::MIN {
                let month = |d: Date| i32::try_from(d.month()).unwrap();
                let months = (moved.year() - x.year()) * 12 + month(moved) - month(x);
                prop_assert_eq!(months, n);
                prop_assert_eq!(moved.day(), x.day().min(last_day_of_month(moved).day()));
            }
        }
    }
}
