//! Dated facts: a [`Timeline<T>`] of versions, each in force from its date, and its only reader,
//! [`Timeline::on`], which returns an [`OnDate<T>`]: the value in force on a date, with that date
//! and the date the version took effect. The timelines of the tax status, the employment and the
//! tax profile use it.
//!
//! The type rules out a whole class of bugs, «read now instead of on the date of the operation»: a
//! calculation that needs an employee's department, or an organization's tax system or VAT status,
//! takes an `OnDate<…>`. Only reading a timeline on a date produces an `OnDate`, not a card field
//! and not «the current value» (today's status applied to a past month). A timeline loader (a query
//! over a module's dated versions) builds a `Timeline` with [`Timeline::new`]; it wraps the
//! versions the module already stores and is not another store.
//!
//! ```
//! use kernel::{Date, Timeline};
//! let d = |s: &str| s.parse::<Date>().unwrap();
//! let status = Timeline::new([(d("2026-01-01"), "group 3"), (d("2026-07-01"), "general")]).unwrap();
//! let june = status.on(d("2026-06-30")).unwrap();
//! assert_eq!(*june.value(), &"group 3");
//! assert_eq!(june.date(), d("2026-06-30"));
//! assert_eq!(june.in_force_since(), d("2026-01-01"));
//! assert!(status.on(d("2025-12-31")).is_none()); // before the first version: no value
//! ```
//!
//! What does not compile (a dated value made without reading a timeline):
//!
//! ```compile_fail,E0451
//! use kernel::{Date, OnDate};
//! let date: Date = "2026-01-01".parse().unwrap();
//! let _ = OnDate { date, since: date, value: 1 };
//! ```
//!
//! ```compile_fail,E0599
//! use kernel::{Date, OnDate};
//! let date: Date = "2026-01-01".parse().unwrap();
//! let _ = OnDate::new(date, 1);
//! ```

use std::fmt;

use crate::Date;

/// A value in force on a date: the result of reading a [`Timeline`] on that date.
#[must_use]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct OnDate<T> {
    date: Date,
    since: Date,
    value: T,
}

impl<T> OnDate<T> {
    /// The date the value was read on.
    #[must_use]
    pub fn date(&self) -> Date {
        self.date
    }

    /// The date the version in force took effect (not after [`OnDate::date`]).
    #[must_use]
    pub fn in_force_since(&self) -> Date {
        self.since
    }

    #[must_use]
    pub fn value(&self) -> &T {
        &self.value
    }

    #[must_use]
    pub fn into_value(self) -> T {
        self.value
    }

    /// Maps the value to a part of it (a field of the version), keeping the date.
    pub fn map<U>(self, f: impl FnOnce(T) -> U) -> OnDate<U> {
        OnDate {
            date: self.date,
            since: self.since,
            value: f(self.value),
        }
    }

    pub fn as_ref(&self) -> OnDate<&T> {
        OnDate {
            date: self.date,
            since: self.since,
            value: &self.value,
        }
    }

    /// Combines two values read on the same date (a set of rates from several norms), in force from
    /// the later of their starts. `None` if they were read on different dates, because they do not
    /// describe one date.
    pub fn zip<U>(self, other: OnDate<U>) -> Option<OnDate<(T, U)>> {
        (self.date == other.date).then(|| OnDate {
            date: self.date,
            since: self.since.max(other.since),
            value: (self.value, other.value),
        })
    }
}

impl<T: Clone> OnDate<&T> {
    pub fn cloned(self) -> OnDate<T> {
        self.map(Clone::clone)
    }
}

/// Two versions in a timeline take effect on the same date, so it is unknown which one is in force.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DuplicateVersion {
    pub date: Date,
}

impl fmt::Display for DuplicateVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "Дві версії діють з однієї дати {}: незрозуміло, яка з них чинна",
            crate::format_date_ua(self.date)
        )
    }
}

impl std::error::Error for DuplicateVersion {}

/// Versions of a value, each in force from its date until the next one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Timeline<T> {
    /// Sorted by the date, no two on one date.
    versions: Vec<(Date, T)>,
}

impl<T> Default for Timeline<T> {
    fn default() -> Self {
        Timeline {
            versions: Vec::new(),
        }
    }
}

impl<T> Timeline<T> {
    /// The timeline of the versions (in any order); two versions on one date are an error.
    pub fn new(versions: impl IntoIterator<Item = (Date, T)>) -> Result<Self, DuplicateVersion> {
        let mut versions: Vec<(Date, T)> = versions.into_iter().collect();
        versions.sort_by_key(|(d, _)| *d);
        for pair in versions.windows(2) {
            if let [(a, _), (b, _)] = pair
                && a == b
            {
                return Err(DuplicateVersion { date: *a });
            }
        }
        Ok(Timeline { versions })
    }

    /// The value in force on `date`: the version with the latest start on or before it. `None`
    /// before the first version: the fact is unknown for that date, and there is no default.
    pub fn on(&self, date: Date) -> Option<OnDate<&T>> {
        let after = self.versions.partition_point(|(d, _)| *d <= date);
        let (since, value) = self.versions.get(after.checked_sub(1)?)?;
        Some(OnDate {
            date,
            since: *since,
            value,
        })
    }

    /// Like [`Timeline::on`], but returns the value itself and consumes the timeline (for the
    /// versions of one norm, read once on one date).
    pub fn into_on(self, date: Date) -> Option<OnDate<T>> {
        let after = self.versions.partition_point(|(d, _)| *d <= date);
        let (since, value) = self.versions.into_iter().nth(after.checked_sub(1)?)?;
        Some(OnDate { date, since, value })
    }

    /// The versions in the order of their dates.
    pub fn versions(&self) -> impl Iterator<Item = (Date, &T)> {
        self.versions.iter().map(|(d, v)| (*d, v))
    }

    /// The versions that take effect within `from..=to` (the changes of a period: a status that
    /// changed inside a quarter).
    pub fn changes_within(&self, from: Date, to: Date) -> impl Iterator<Item = (Date, &T)> {
        self.versions().filter(move |(d, _)| *d >= from && *d <= to)
    }

    /// The date of the first version.
    #[must_use]
    pub fn starts(&self) -> Option<Date> {
        self.versions.first().map(|(d, _)| *d)
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.versions.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> Date {
        s.parse().unwrap()
    }

    #[test]
    fn the_version_in_force_is_the_latest_not_after_the_date() {
        let t = Timeline::new([(d("2026-04-01"), 'b'), (d("2026-01-01"), 'a')]).unwrap();
        assert_eq!(t.on(d("2026-01-01")).map(|v| **v.value()), Some('a'));
        assert_eq!(t.on(d("2026-03-31")).map(|v| **v.value()), Some('a'));
        let april = t.on(d("2026-04-01")).unwrap();
        assert_eq!(**april.value(), 'b');
        assert_eq!(april.in_force_since(), d("2026-04-01"));
        assert_eq!(t.on(d("2030-01-01")).map(|v| **v.value()), Some('b'));
        assert!(t.on(d("2025-12-31")).is_none());
        assert!(Timeline::<char>::default().on(d("2026-01-01")).is_none());
        assert_eq!(t.starts(), Some(d("2026-01-01")));
    }

    #[test]
    fn two_versions_on_one_date_are_refused() {
        let err = Timeline::new([(d("2026-01-01"), 1), (d("2026-01-01"), 2)]).unwrap_err();
        assert_eq!(err.date, d("2026-01-01"));
        assert!(err.to_string().contains("01.01.2026"), "{err}");
    }

    #[test]
    fn changes_of_a_period() {
        let t = Timeline::new([
            (d("2026-01-01"), 1),
            (d("2026-02-15"), 2),
            (d("2026-04-01"), 3),
        ])
        .unwrap();
        let q1: Vec<Date> = t
            .changes_within(d("2026-01-02"), d("2026-03-31"))
            .map(|(d, _)| d)
            .collect();
        assert_eq!(q1, vec![d("2026-02-15")]);
    }

    #[test]
    fn values_of_one_date_combine_and_of_two_dates_do_not() {
        let a = Timeline::new([(d("2026-01-01"), 1), (d("2026-04-01"), 2)]).unwrap();
        let b = Timeline::new([(d("2025-07-01"), 'x')]).unwrap();
        let both = a
            .on(d("2026-05-05"))
            .unwrap()
            .zip(b.on(d("2026-05-05")).unwrap())
            .unwrap();
        assert_eq!(both.in_force_since(), d("2026-04-01"));
        assert_eq!(both.into_value(), (&2, &'x'));
        assert!(
            a.on(d("2026-05-05"))
                .unwrap()
                .zip(b.on(d("2026-05-06")).unwrap())
                .is_none()
        );
        let owned = a.clone().into_on(d("2026-03-31")).unwrap();
        assert_eq!((owned.into_value(), a.into_on(d("2025-01-01"))), (1, None));
    }

    #[test]
    fn a_part_of_the_value_keeps_the_date() {
        let t = Timeline::new([(d("2026-01-01"), (10, "x"))]).unwrap();
        let part = t.on(d("2026-05-05")).unwrap().cloned().map(|(n, _)| n);
        assert_eq!(*part.value(), 10);
        assert_eq!(part.date(), d("2026-05-05"));
    }
}
