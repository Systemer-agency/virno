//! The frame of a reporting year: an organization's year as the books of the program see it, that
//! is, from which day the program keeps the books ([`YearFrame::books_from`]) and whether that day
//! is after 1 January of the year ([`YearFrame::mid_year`]).
//!
//! The reporting period of the financial statements is the calendar year: «Звітним періодом для
//! складання фінансової звітності є календарний рік» (ч. 1 ст. 13 Закону № 996-XIV), and the
//! returns of a year (the profit tax, the single tax of a legal entity, the reports of Дія Сіті)
//! are cumulative from 1 January. An enterprise that starts its books in the program after 1
//! January has the year in two parts: the months before the start (in the previous program: the
//! data «до початку обліку», [`pre_start`]) and the months in the program. Every form for a year or
//! «з початку року» reads the year through this frame, so the knowledge «the books did not start on
//! 1 January» has one owner instead of a copy in every form.
//!
//! The parts:
//! - [`YearFrame`]: the frame of `(org, year)`; [`PeriodCoverage`]: how the books cover a period
//!   (the counters and the months of the closing say «до початку обліку» for
//!   [`PeriodCoverage::BeforeStart`]);
//! - [`PreStart`]: what a form for a year decides about a year in two parts: it includes the data
//!   before the start, or it warns (the forms' trait, with the required `pre_start()`, is in
//!   `regforms`);
//! - [`pre_start`]: the data «до початку обліку»: the port [`PreStartSource`] (the core document
//!   «Обороти до початку обліку», the introductory documents of the modules);
//! - [`prior_year`]: the figures of the previous year with their source (the port [`PriorYear`],
//!   provided by mod-statements);
//! - [`category`]: the category of the enterprise and its set of statements for the year (the port
//!   [`CategoryOfYear`], provided by mod-statements);
//! - [`movement`]: the turnovers of a period that are movements ([`MovementTurnover`]): without the
//!   correspondence with 00 and without the data before the start, which are [`OpeningEntry`].

pub mod category;
pub mod movement;
pub mod pre_start;
pub mod prior_year;

use chrono::NaiveDate;
use kernel::{Id, Year};

use crate::error::Result;
use crate::posting::PostingReads;

pub use category::{CategoryAnswer, CategoryOfYear, CategorySource, YearCategory};
pub use movement::{
    MovementDetail, MovementReads, MovementTurnover, OpeningEntry, OpeningSide, is_opening_entry,
    opening_side,
};
pub use pre_start::{
    PreStartCashFlow, PreStartData, PreStartEntry, PreStartEquity, PreStartPart, PreStartSource,
    PreStartTurnover,
};
pub use prior_year::{PriorColumn, PriorYear, PriorYearFigure};

/// The frame of a reporting year of an organization.
///
/// Only [`YearFrame::of`] creates it (it reads the start of the books from the organization card,
/// `accountingStartDate`, or takes the day after the first «Введення залишків»), so a form cannot
/// make up a frame with its own start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct YearFrame {
    org: Id,
    year: Year,
    /// The first day of the organization's books. `None` if unknown (no date on the card and no
    /// opening balances); the program then treats every year as covered.
    start: Option<NaiveDate>,
}

impl YearFrame {
    /// The frame of `year` of `org`.
    pub fn of(ctx: &dyn crate::posting::BoundedReads, org: &Id, year: Year) -> Result<YearFrame> {
        let start = crate::accounting::closing::accounting_start(ctx, org)?;
        Ok(YearFrame {
            org: *org,
            year,
            start,
        })
    }

    /// The frame of the year of `date`.
    pub fn of_date(ctx: &dyn PostingReads, org: &Id, date: NaiveDate) -> Result<YearFrame> {
        YearFrame::of(ctx, org, Year::of(date))
    }

    /// A frame with a known start (the tests of the forms and of the frame itself).
    #[cfg(any(test, feature = "test-stubs"))]
    pub fn for_test(org: Id, year: Year, start: Option<NaiveDate>) -> YearFrame {
        YearFrame { org, year, start }
    }

    pub fn org(&self) -> &Id {
        &self.org
    }

    pub fn year(&self) -> Year {
        self.year
    }

    /// The first day of the year that the program keeps books for: 1 January if the books started
    /// on that day or earlier (or the start is unknown), or the start of the books if it is later
    /// in the year. For a year wholly before the start it is the start itself (after the year: see
    /// [`YearFrame::coverage`]).
    pub fn books_from(&self) -> NaiveDate {
        match self.start {
            Some(start) if start > self.year.first_day() => start,
            _ => self.year.first_day(),
        }
    }

    /// The start of the organization's books, as is (`None` if unknown).
    pub fn accounting_start(&self) -> Option<NaiveDate> {
        self.start
    }

    /// The books started after 1 January of this year: the year is in two parts, the months
    /// before the start are in the previous program.
    pub fn mid_year(&self) -> bool {
        self.start
            .is_some_and(|s| s > self.year.first_day() && s <= self.year.last_day())
    }

    /// The whole year is before the start of the books.
    pub fn before_start(&self) -> bool {
        self.start.is_some_and(|s| s > self.year.last_day())
    }

    /// The days of the year before the start of the books, which is the period of the data «до
    /// початку обліку». `None` if the books cover the year from 1 January, or the year is wholly
    /// before the start.
    pub fn pre_start_range(&self) -> Option<(NaiveDate, NaiveDate)> {
        if !self.mid_year() {
            return None;
        }
        let from = self.year.first_day();
        let to = self.books_from().pred_opt()?;
        Some((from, to))
    }

    /// How the books cover `from..=to` (a month, a quarter, the year so far).
    pub fn coverage(&self, from: NaiveDate, to: NaiveDate) -> PeriodCoverage {
        coverage(self.start, from, to)
    }

    /// How the books cover the month `period` (the counters and the months of the closing).
    pub fn month(&self, period: kernel::Period) -> PeriodCoverage {
        coverage(self.start, period.first_day(), period.last_day())
    }
}

/// How the books of the program cover a period.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PeriodCoverage {
    /// The program keeps the books of the whole period.
    Covered,
    /// The whole period is before the start of the books, so it is «до початку обліку», not «не
    /// закрито», not «не подано», and not a month of zeros.
    BeforeStart,
    /// The books start within the period: the program has `books_from..=to` only.
    Partial { books_from: NaiveDate },
}

impl PeriodCoverage {
    /// The program has the books of at least a part of the period.
    pub fn has_books(self) -> bool {
        !matches!(self, PeriodCoverage::BeforeStart)
    }
}

fn coverage(start: Option<NaiveDate>, from: NaiveDate, to: NaiveDate) -> PeriodCoverage {
    match start {
        Some(s) if s > to => PeriodCoverage::BeforeStart,
        Some(s) if s > from => PeriodCoverage::Partial { books_from: s },
        _ => PeriodCoverage::Covered,
    }
}

/// What a form for a year («з початку року») decides about a year whose books started after 1
/// January ([`YearFrame::mid_year`]). The trait of such a form (`regforms`) requires
/// `fn pre_start(&YearFrame) -> PreStart` with no default, so a new form does not build until its
/// author decides.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreStart {
    /// The form gets the data «до початку обліку» through the frame ([`pre_start`]) and the state
    /// at the beginning of the year through [`PriorYear`], so the year is complete.
    Include,
    /// The form shows only the months in the program and says so (the warning `mid_year` with the
    /// period it covers and what is missing).
    Warn,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap_or_default()
    }

    fn frame(start: Option<NaiveDate>) -> YearFrame {
        let year = Year::new(2026).unwrap_or_else(|_| Year::of(d(2026, 1, 1)));
        YearFrame::for_test(Id::new(), year, start)
    }

    #[test]
    fn a_start_on_1_january_or_before_covers_the_year() {
        for start in [None, Some(d(2026, 1, 1)), Some(d(2024, 7, 1))] {
            let f = frame(start);
            assert!(!f.mid_year());
            assert_eq!(f.books_from(), d(2026, 1, 1));
            assert_eq!(f.pre_start_range(), None);
            assert_eq!(
                f.coverage(d(2026, 1, 1), d(2026, 12, 31)),
                PeriodCoverage::Covered
            );
        }
    }

    #[test]
    fn a_start_in_july_splits_the_year() {
        let f = frame(Some(d(2026, 7, 1)));
        assert!(f.mid_year());
        assert_eq!(f.books_from(), d(2026, 7, 1));
        assert_eq!(f.pre_start_range(), Some((d(2026, 1, 1), d(2026, 6, 30))));
        assert_eq!(
            f.coverage(d(2026, 1, 1), d(2026, 12, 31)),
            PeriodCoverage::Partial {
                books_from: d(2026, 7, 1)
            }
        );
        let june = kernel::Period::of(d(2026, 6, 1));
        let july = june.next();
        assert_eq!(f.month(june), PeriodCoverage::BeforeStart);
        assert_eq!(f.month(july), PeriodCoverage::Covered);
    }

    #[test]
    fn a_start_in_a_later_year_leaves_the_year_before_it() {
        let f = frame(Some(d(2027, 3, 1)));
        assert!(!f.mid_year());
        assert!(f.before_start());
        assert_eq!(
            f.coverage(d(2026, 1, 1), d(2026, 12, 31)),
            PeriodCoverage::BeforeStart
        );
    }
}
