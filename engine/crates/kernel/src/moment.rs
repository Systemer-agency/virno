use std::fmt;

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

/// Position of a document (and its movements) on the timeline: date plus a monotonically
/// increasing sequence number. `Moment`s are totally ordered: first by date, then by `seq`.
#[must_use]
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Moment {
    pub date: NaiveDate,
    pub seq: i64,
}

impl Moment {
    pub const fn new(date: NaiveDate, seq: i64) -> Self {
        Moment { date, seq }
    }

    /// The earliest moment of a day (before every document of that day).
    pub const fn start_of(date: NaiveDate) -> Self {
        Moment {
            date,
            seq: i64::MIN,
        }
    }

    /// The latest moment of a day (after every document of that day).
    pub const fn end_of(date: NaiveDate) -> Self {
        Moment {
            date,
            seq: i64::MAX,
        }
    }
}

impl fmt::Debug for Moment {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Moment({} #{})", self.date, self.seq)
    }
}

/// Bound for balance queries.
///
/// * `Before(m)`: the state just before `m` (movements strictly earlier than `m`). A document being
///   posted sees this state: everything before it and nothing of its own.
/// * `Through(m)`: the state right after `m` (movements at or before `m`).
#[must_use]
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum MomentBound {
    Before(Moment),
    Through(Moment),
}

impl MomentBound {
    /// Balance at the start of a day (opening balance of the day).
    pub const fn start_of_day(date: NaiveDate) -> Self {
        MomentBound::Before(Moment::start_of(date))
    }

    /// Balance at the end of a day (closing balance of the day).
    pub const fn end_of_day(date: NaiveDate) -> Self {
        MomentBound::Through(Moment::end_of(date))
    }

    /// Whether a movement at `moment` is included in the balance at this bound.
    #[must_use]
    pub fn includes(&self, moment: Moment) -> bool {
        match self {
            MomentBound::Before(m) => moment < *m,
            MomentBound::Through(m) => moment <= *m,
        }
    }

    /// The moment of the bound.
    pub fn moment(&self) -> Moment {
        match self {
            MomentBound::Before(m) | MomentBound::Through(m) => *m,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 3, day).unwrap()
    }

    #[test]
    fn ordering_is_date_then_seq() {
        let a = Moment::new(d(1), 100);
        let b = Moment::new(d(1), 101);
        let c = Moment::new(d(2), 5);
        assert!(a < b && b < c);
        assert!(Moment::start_of(d(2)) < c);
        assert!(Moment::end_of(d(1)) > b);
        assert!(Moment::end_of(d(1)) < Moment::start_of(d(2)));
    }

    #[test]
    fn bounds() {
        let m = Moment::new(d(10), 7);
        assert!(!MomentBound::Before(m).includes(m));
        assert!(MomentBound::Through(m).includes(m));
        assert!(MomentBound::Before(m).includes(Moment::new(d(10), 6)));
        assert!(!MomentBound::Through(m).includes(Moment::new(d(10), 8)));
        assert!(!MomentBound::start_of_day(d(10)).includes(Moment::new(d(10), i64::MIN + 1)));
        assert!(MomentBound::start_of_day(d(10)).includes(Moment::new(d(9), i64::MAX)));
        assert!(MomentBound::end_of_day(d(10)).includes(Moment::new(d(10), i64::MAX)));
        assert!(!MomentBound::end_of_day(d(10)).includes(Moment::new(d(11), i64::MIN)));
        assert_eq!(MomentBound::Before(m).moment(), m);
    }

    #[test]
    fn serde_shape() {
        let m = Moment::new(d(5), 42);
        assert_eq!(
            serde_json::to_value(m).unwrap(),
            serde_json::json!({"date": "2026-03-05", "seq": 42})
        );
    }
}
