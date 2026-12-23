//! The business date and time: the accountant's calendar and clock, Europe/Kyiv.
//!
//! «Today» in the books, «10:12» in the change journal and «сформовано …» on a report are Kyiv time
//! regardless of the machine's time zone. A server or a container in UTC would otherwise still show
//! «yesterday» from 00:00 to 02:00 (03:00 in summer) Kyiv time. Kyiv has followed the EU rule since
//! 1996: UTC+2 in winter, UTC+3 from 01:00 UTC of the last Sunday of March to 01:00 UTC of the last
//! Sunday of October. The rules come from the IANA database (the crate `jiff`, which compiles in
//! this one zone), not from this code, so a change of the law is a dependency update.
//!
//! [`now`] and [`today`] are the only functions that read the clock; the rest are pure conversions
//! of a UTC moment, which is what the tests exercise. A test that needs a fixed «today» sets it on
//! the engine (`AppBuilder::today`), not here. Technical timestamps of the server's own files
//! (backup names, log files) stay in the machine's local time and do not use this module.

use chrono::{DateTime, Datelike as _, FixedOffset, NaiveDate, NaiveTime, Offset as _, Utc};
use jiff::{Timestamp, civil, tz::TimeZone};

/// The zone of the business calendar; its rules are read from the IANA database at compile time.
static ZONE: TimeZone = jiff::tz::get!("Europe/Kyiv");

/// The current business moment: the wall-clock time in Kyiv with its offset.
#[must_use]
pub fn now() -> DateTime<FixedOffset> {
    at(Utc::now())
}

/// The current business date (the date in Kyiv).
#[must_use]
pub fn today() -> NaiveDate {
    now().date_naive()
}

/// A UTC moment as the wall-clock time in Kyiv (`+02:00` or `+03:00`).
#[must_use]
pub fn at(utc: DateTime<Utc>) -> DateTime<FixedOffset> {
    let seconds = utc.timestamp();
    let edge = if seconds < 0 {
        Timestamp::MIN
    } else {
        Timestamp::MAX
    };
    // saturate: a moment outside the years −9999…9999 of jiff has the offset of its last year
    let moment = Timestamp::from_second(seconds).unwrap_or(edge);
    // saturate: no offset of a real time zone reaches a day, so chrono accepts every one
    let offset = FixedOffset::east_opt(ZONE.to_offset(moment).seconds()).unwrap_or(Utc.fix());
    utc.with_timezone(&offset)
}

/// The business date of a UTC moment.
#[must_use]
pub fn date_at(utc: DateTime<Utc>) -> NaiveDate {
    at(utc).date_naive()
}

/// The UTC moment at which the business day `date` starts (its midnight in Kyiv).
#[must_use]
pub fn day_start(date: NaiveDate) -> DateTime<Utc> {
    // saturate: a date outside the years −9999…9999 of jiff starts at its midnight in UTC
    midnight(date).unwrap_or(date.and_time(NaiveTime::MIN).and_utc())
}

/// Midnight of `date` in Kyiv. Kyiv switches the clock at 03:00/04:00, so midnight always exists
/// and is never repeated. If a clock change skipped it, jiff would take the moment after the gap,
/// and of a repeated midnight the first one. `None` for a date jiff does not hold.
fn midnight(date: NaiveDate) -> Option<DateTime<Utc>> {
    let day = civil::Date::new(
        i16::try_from(date.year()).ok()?,
        i8::try_from(date.month()).ok()?,
        i8::try_from(date.day()).ok()?,
    )
    .ok()?;
    let start = ZONE.to_timestamp(day.at(0, 0, 0, 0)).ok()?;
    DateTime::from_timestamp(start.as_second(), 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn utc(s: &str) -> DateTime<Utc> {
        s.parse().unwrap()
    }

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    #[test]
    fn new_year_eve_in_utc_is_new_year_in_kyiv() {
        // 23:30 UTC on 31.12 is 01:30 on 01.01 in Kyiv (winter, UTC+2)
        let t = utc("2025-12-31T23:30:00Z");
        assert_eq!(date_at(t), d(2026, 1, 1));
        assert_eq!(at(t).to_rfc3339(), "2026-01-01T01:30:00+02:00");
        // And 21:59 UTC is still the old year.
        assert_eq!(date_at(utc("2025-12-31T21:59:59Z")), d(2025, 12, 31));
        assert_eq!(date_at(utc("2025-12-31T22:00:00Z")), d(2026, 1, 1));
    }

    #[test]
    fn summer_day_boundary_is_21_utc() {
        // UTC+3 in summer: the day changes at 21:00 UTC
        assert_eq!(date_at(utc("2026-07-14T20:59:59Z")), d(2026, 7, 14));
        assert_eq!(date_at(utc("2026-07-14T21:00:00Z")), d(2026, 7, 15));
        assert_eq!(
            at(utc("2026-07-14T21:00:00Z")).to_rfc3339(),
            "2026-07-15T00:00:00+03:00"
        );
    }

    #[test]
    fn spring_forward_on_the_last_sunday_of_march() {
        // 29.03.2026 is the last Sunday of March: 03:00 → 04:00 at 01:00 UTC
        assert_eq!(
            at(utc("2026-03-29T00:59:59Z")).to_rfc3339(),
            "2026-03-29T02:59:59+02:00"
        );
        assert_eq!(
            at(utc("2026-03-29T01:00:00Z")).to_rfc3339(),
            "2026-03-29T04:00:00+03:00"
        );
        // The Sunday before is still winter time.
        assert_eq!(
            at(utc("2026-03-22T12:00:00Z")).to_rfc3339(),
            "2026-03-22T14:00:00+02:00"
        );
    }

    #[test]
    fn fall_back_on_the_last_sunday_of_october() {
        // 25.10.2026 is the last Sunday of October: 04:00 → 03:00 at 01:00 UTC
        assert_eq!(
            at(utc("2026-10-25T00:59:59Z")).to_rfc3339(),
            "2026-10-25T03:59:59+03:00"
        );
        assert_eq!(
            at(utc("2026-10-25T01:00:00Z")).to_rfc3339(),
            "2026-10-25T03:00:00+02:00"
        );
        // A week later the day changes at 22:00 UTC again.
        assert_eq!(date_at(utc("2026-10-31T21:30:00Z")), d(2026, 10, 31));
        assert_eq!(date_at(utc("2026-10-31T22:00:00Z")), d(2026, 11, 1));
    }

    #[test]
    fn day_start_is_kyiv_midnight_in_utc() {
        assert_eq!(day_start(d(2026, 1, 1)), utc("2025-12-31T22:00:00Z"));
        assert_eq!(day_start(d(2026, 7, 15)), utc("2026-07-14T21:00:00Z"));
        // On the days of a clock change the day still starts at midnight, in the offset in force at
        // that moment.
        assert_eq!(day_start(d(2026, 3, 29)), utc("2026-03-28T22:00:00Z"));
        assert_eq!(day_start(d(2026, 3, 30)), utc("2026-03-29T21:00:00Z"));
        assert_eq!(day_start(d(2026, 10, 25)), utc("2026-10-24T21:00:00Z"));
        assert_eq!(day_start(d(2026, 10, 26)), utc("2026-10-25T22:00:00Z"));
        // The 25-hour day of October and the 23-hour day of March.
        let hours = |a: NaiveDate, b: NaiveDate| (day_start(b) - day_start(a)).num_hours();
        assert_eq!(hours(d(2026, 10, 25), d(2026, 10, 26)), 25);
        assert_eq!(hours(d(2026, 3, 29), d(2026, 3, 30)), 23);
    }

    #[test]
    fn day_start_round_trips_through_the_business_date() {
        let mut day = d(2026, 1, 1);
        while day <= d(2026, 12, 31) {
            let start = day_start(day);
            assert_eq!(date_at(start), day, "{day}");
            assert_eq!(
                date_at(start - chrono::Duration::seconds(1)),
                day.pred_opt().unwrap()
            );
            day = day.succ_opt().unwrap();
        }
    }

    #[test]
    fn the_rule_holds_after_the_listed_shifts_of_the_database() {
        // The database lists the shifts up to 2037, later ones follow its rule: summer time still.
        assert_eq!(
            at(utc("2110-07-01T12:00:00Z")).to_rfc3339(),
            "2110-07-01T15:00:00+03:00"
        );
        assert_eq!(day_start(d(2110, 7, 1)), utc("2110-06-30T21:00:00Z"));
        assert_eq!(day_start(d(2110, 1, 1)), utc("2109-12-31T22:00:00Z"));
    }

    #[test]
    fn the_extreme_dates_of_chrono_do_not_panic() {
        assert_eq!(
            day_start(NaiveDate::MAX),
            NaiveDate::MAX.and_time(NaiveTime::MIN).and_utc()
        );
        assert_eq!(
            day_start(NaiveDate::MIN),
            NaiveDate::MIN.and_time(NaiveTime::MIN).and_utc()
        );
        // A moment outside the years of jiff keeps the instant.
        let far = d(12_000, 7, 1).and_time(NaiveTime::MIN).and_utc();
        assert_eq!(at(far).to_utc(), far);
    }

    #[test]
    fn now_is_kyiv_whatever_the_machine_zone() {
        // Run also under TZ=UTC and TZ=America/New_York: the answer must not follow the machine.
        let before = Utc::now();
        let n = now();
        let after = Utc::now();
        assert!(n >= before && n <= after);
        let offset = n.offset().local_minus_utc();
        assert!(offset == 2 * 3600 || offset == 3 * 3600, "{offset}");
        let today = today();
        assert!(today == date_at(before) || today == date_at(after));
    }
}
