//! The production calendar of the payroll module. It builds on the core calendar
//! ([`engine::calendar::NormCalendar`]): public holidays by the version of ст. 73 КЗпП in force on
//! their day (the norm-list `holidays`), the move of the day off when a holiday falls on a weekend
//! (ч. 3 ст. 67), and their suspension under martial law once Закон № 2136-IX is in force (ч. 6
//! ст. 6, from 24.03.2022: the switch `holidays_suspended` with `martial_law`). To it is added the
//! shortening of the day before a holiday (ст. 53 КЗпП), which does not apply under martial law
//! (the switch `hr.pre_holiday_shortening_suspended`).
//!
//! * While the holidays apply, a holiday is a day off; it is not counted in the length of annual
//!   vacations (Закон «Про відпустки», ст. 5) and is excluded from the days of the Order 100
//!   average.
//! * While they do not apply, holidays are ordinary days: every weekday is a working day, vacations
//!   are not extended and no days are excluded from the average.

use chrono::NaiveDate;
use engine::calendar::NormCalendar;
use engine::prelude::*;

use crate::domain::count::Tally;
use crate::hr::model::norms::keys::PRE_HOLIDAY_SHORTENING_SUSPENDED;

/// Norm of the legislation: `1` while martial law is in force.
pub const MARTIAL_LAW_NORM: &str = engine::norms::keys::MARTIAL_LAW.code();

/// One version of a switch: in force from `from` to `to` (both included).
#[derive(Debug, Clone, PartialEq, Eq)]
struct SwitchSpan {
    from: NaiveDate,
    to: Option<NaiveDate>,
    on: bool,
}

/// Calendar used by payroll calculations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Calendar {
    core: NormCalendar,
    /// The versions of `hr.pre_holiday_shortening_suspended`.
    pre_holiday_suspended: Vec<SwitchSpan>,
}

impl Calendar {
    /// The calendar built from the norms of the database.
    pub fn load(ctx: &dyn engine::BoundedReads) -> Result<Self> {
        let mut spans: Vec<SwitchSpan> = PRE_HOLIDAY_SHORTENING_SUSPENDED
            .versions(ctx)?
            .into_iter()
            .filter(|p| p.status.applies())
            .map(|p| SwitchSpan {
                from: p.valid_from,
                to: p.valid_to,
                on: p.value.trim() == "1",
            })
            .collect();
        spans.sort_by_key(|s| s.from);
        Ok(Calendar {
            core: NormCalendar::load(ctx)?,
            pre_holiday_suspended: spans,
        })
    }

    /// A calendar from the built-in norms of the core (martial law from 24.02.2022, the holidays
    /// not applied from 24.03.2022) that never shortens the day before a holiday (unit tests).
    pub fn martial() -> Self {
        Calendar {
            core: NormCalendar::builtin(),
            pre_holiday_suspended: vec![SwitchSpan {
                from: NaiveDate::MIN,
                to: None,
                on: true,
            }],
        }
    }

    /// Peacetime on every date: the holidays of the built-in versions of the law, transfers of days
    /// off and the shorter day before a holiday apply (for unit tests).
    pub fn peacetime() -> Self {
        Calendar {
            core: NormCalendar::builtin().without_martial_law(),
            pre_holiday_suspended: Vec::new(),
        }
    }

    /// The calendar of the core.
    pub fn core(&self) -> &NormCalendar {
        &self.core
    }

    /// Whether martial law is in force on a date.
    pub fn is_martial(&self, d: NaiveDate) -> bool {
        self.core.is_martial(d)
    }

    /// Whether the date is a public holiday by the redaction of ст. 73 КЗпП of the date
    /// (regardless of martial law).
    pub fn is_public_holiday(&self, d: NaiveDate) -> bool {
        self.core.is_public_holiday(d)
    }

    /// Whether a public holiday on this date is observed (not working, excluded from vacations
    /// and averages): only while the holidays apply (ч. 6 ст. 6 Закону № 2136-IX).
    pub fn is_observed_holiday(&self, d: NaiveDate) -> bool {
        self.core.is_observed_holiday(d)
    }

    /// Whether the date is a working day.
    pub fn is_working_day(&self, d: NaiveDate) -> bool {
        self.core.is_working_day(d)
    }

    /// Working days in `from..=to`.
    pub fn working_days(&self, from: NaiveDate, to: NaiveDate) -> u32 {
        self.core.working_days_between(from, to)
    }

    /// Working days of a month (the monthly norm of a five-day week).
    /// [`Calendar::working_days`] as working days of the calendar ([`kernel::WorkingDays`]: not to be
    /// added to calendar days).
    pub fn working(&self, from: NaiveDate, to: NaiveDate) -> kernel::WorkingDays {
        kernel::WorkingDays::new(i64::from(self.working_days(from, to)))
    }

    /// [`Calendar::month_norm`] as working days of the calendar.
    pub fn month_working(&self, period: Period) -> kernel::WorkingDays {
        kernel::WorkingDays::new(i64::from(self.month_norm(period)))
    }

    pub fn month_norm(&self, period: Period) -> u32 {
        self.working_days(period.first_day(), period.last_day())
    }

    /// Whether the shortening of the day before a holiday (ст. 53 КЗпП) does not apply on `d`:
    /// under martial law while the switch `hr.pre_holiday_shortening_suspended` is in force.
    fn pre_holiday_suspended(&self, d: NaiveDate) -> bool {
        self.is_martial(d)
            && self
                .pre_holiday_suspended
                .iter()
                .rev()
                .find(|s| s.from <= d && s.to.is_none_or(|to| d <= to))
                .is_some_and(|s| s.on)
    }

    /// The working day right before a public holiday, one hour shorter (ч. 1 ст. 53 КЗпП:
    /// «напередодні святкових і неробочих днів (стаття 73)», so the next calendar day is the
    /// holiday). A holiday on a Monday does not shorten the preceding Friday (the day before it is
    /// a Sunday), while a holiday on a Saturday shortens the Friday (the Мінсоцполітики letters on
    /// working time norms for 2017, 2019 and 2020 count this way: 1 986, 1 993, 2 002 hours). Under
    /// martial law the article does not apply (ч. 6 ст. 6 Закону № 2136-IX), and the holidays
    /// themselves are working days.
    pub fn is_pre_holiday(&self, d: NaiveDate) -> bool {
        if self.pre_holiday_suspended(d) || !self.is_working_day(d) {
            return false;
        }
        d.succ_opt()
            .is_some_and(|next| self.is_observed_holiday(next))
    }

    /// Observed holidays in `from..=to`.
    pub fn observed_holidays(&self, from: NaiveDate, to: NaiveDate) -> u32 {
        days(from, to)
            .filter(|d| self.is_observed_holiday(*d))
            .day_count()
    }

    /// Calendar days in `from..=to` without observed holidays (length of a vacation, days of the
    /// Order 100 average).
    pub fn days_without_holidays(&self, from: NaiveDate, to: NaiveDate) -> u32 {
        calendar_days(from, to) - self.observed_holidays(from, to)
    }
}

/// Iterator over `from..=to` (empty when `to < from`).
pub fn days(from: NaiveDate, to: NaiveDate) -> impl Iterator<Item = NaiveDate> {
    from.iter_days().take_while(move |d| *d <= to)
}

/// Calendar days in `from..=to` (0 when `to < from`) as `u32`, the type that the average earnings,
/// the vacation and the sick leave use; [`calendar_span`] returns the same count as
/// [`kernel::Days`].
#[expect(
    clippy::expect_used,
    reason = "the days of a range of dates are 0..2^28 (chrono's whole calendar), within u32"
)]
pub fn calendar_days(from: NaiveDate, to: NaiveDate) -> u32 {
    u32::try_from(kernel::Days::between(from, to).get())
        .expect("the days of a range of dates fit u32")
}

/// [`calendar_days`] as calendar days ([`kernel::Days`]: not to be added to working days).
pub fn calendar_span(from: NaiveDate, to: NaiveDate) -> kernel::Days {
    kernel::Days::between(from, to)
}

/// Splits `from..=to` into month parts: `(period, part_from, part_to)`.
pub fn split_by_month(from: NaiveDate, to: NaiveDate) -> Vec<(Period, NaiveDate, NaiveDate)> {
    let mut out = Vec::new();
    if to < from {
        return out;
    }
    let mut start = from;
    loop {
        let p = Period::of(start);
        let end = p.last_day().min(to);
        out.push((p, start, end));
        if end >= to {
            break;
        }
        start = kernel::dates::next_day(end);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    fn d(s: &str) -> NaiveDate {
        kernel::parse_date(s).unwrap()
    }

    #[test]
    fn the_holidays_of_a_year_follow_the_redaction_of_the_article() {
        let cal = Calendar::peacetime();
        // 2026: 11 holidays (Easter 12.04, Trinity 31.05 among them)
        assert_eq!(cal.observed_holidays(d("2026-01-01"), d("2026-12-31")), 11);
        assert!(cal.is_public_holiday(d("2026-05-31")));
        // 2014: 10 holidays by the version of 08.02.2000 (7 January, 1 and 2 May, 9 May).
        assert_eq!(cal.observed_holidays(d("2014-01-01"), d("2014-12-31")), 10);
        assert!(cal.is_public_holiday(d("2014-05-02")));
        assert!(!cal.is_public_holiday(d("2014-10-14")));
    }

    #[test]
    fn martial_law_makes_every_weekday_working() {
        let cal = Calendar::martial();
        // March 2026: 31 days, 1 March is Sunday → weekends 1,7,8,14,15,21,22,28,29 → 22 weekdays.
        assert_eq!(cal.month_norm("2026-03".parse().unwrap()), 22);
        // 9 March 2026 is Monday; 8 March (Sunday) would be transferred in peacetime only.
        assert!(cal.is_working_day(d("2026-03-09")));
        // 24 August 2026 is Monday: working day under martial law.
        assert!(cal.is_working_day(d("2026-08-24")));
        assert_eq!(cal.observed_holidays(d("2026-01-01"), d("2026-12-31")), 0);
        assert_eq!(
            cal.days_without_holidays(d("2026-08-20"), d("2026-08-31")),
            12
        );
    }

    #[test]
    fn peacetime_excludes_holidays_and_transfers_weekend_ones() {
        let cal = Calendar::peacetime();
        // March 2026: 22 weekdays; 8 March is Sunday → Monday 9 March is a day off → 21.
        assert_eq!(cal.month_norm("2026-03".parse().unwrap()), 21);
        assert!(!cal.is_working_day(d("2026-03-09")));
        // April 2026: 1 April is Wednesday; weekdays = 22; Easter 12 April (Sunday) → Monday
        // 13 April off → 21.
        assert_eq!(cal.month_norm("2026-04".parse().unwrap()), 21);
        // August 2026: 21 weekdays; 24 August (Monday) is a holiday → 20.
        assert_eq!(cal.month_norm("2026-08".parse().unwrap()), 20);
        // 11 holidays in 2026, all dates counted for vacations regardless of the weekday.
        assert_eq!(cal.observed_holidays(d("2026-01-01"), d("2026-12-31")), 11);
        // Vacation 20.08–31.08.2026: 12 calendar days − 24 August = 11.
        assert_eq!(
            cal.days_without_holidays(d("2026-08-20"), d("2026-08-31")),
            11
        );
    }

    #[test]
    fn martial_law_and_the_switches_of_the_core() {
        let cal = Calendar::martial();
        // Martial law from 24.02.2022; the holidays apply until 23.03.2022 (Закон № 2136-IX).
        assert!(!cal.is_martial(d("2022-02-23")));
        assert!(cal.is_martial(d("2022-03-08")));
        assert!(cal.is_observed_holiday(d("2022-03-08")));
        assert_eq!(cal.month_norm("2022-03".parse().unwrap()), 22);
        assert!(cal.is_working_day(d("2026-08-24")));
        // peacetime: 1 October 2026 (Thursday) is a holiday, 30 September is shorter
        let peace = Calendar::peacetime();
        assert!(!peace.is_working_day(d("2026-10-01")));
        assert!(peace.is_pre_holiday(d("2026-09-30")));
        assert!(!cal.is_pre_holiday(d("2026-09-30")));
    }

    #[test]
    fn month_split() {
        let parts = split_by_month(d("2026-03-28"), d("2026-05-02"));
        assert_eq!(
            parts,
            vec![
                ("2026-03".parse().unwrap(), d("2026-03-28"), d("2026-03-31")),
                ("2026-04".parse().unwrap(), d("2026-04-01"), d("2026-04-30")),
                ("2026-05".parse().unwrap(), d("2026-05-01"), d("2026-05-02")),
            ]
        );
        assert!(split_by_month(d("2026-03-02"), d("2026-03-01")).is_empty());
        assert_eq!(calendar_days(d("2026-03-28"), d("2026-04-08")), 12);
        assert_eq!(calendar_days(d("2026-03-28"), d("2026-03-27")), 0);
    }
}
