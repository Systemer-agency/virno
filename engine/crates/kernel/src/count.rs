//! Counts, lengths, line numbers and page bounds without `as` (`clippy::as_conversions`). Converts
//! between `usize` (the length and index of a collection) and the integers of SQL, JSON and the
//! registers (`i64`, `u64`), and counts an iterator directly in the target type ([`Tally`]).
//!
//! A collection holds at most `isize::MAX` items, so its length and an index plus one fit `i64` and
//! `u64` on every Rust target: the saturation in [`len_i64`], [`len_u64`] and [`line_no`] is never
//! reached. For a page bound, a negative value means the start, and a value past the address space
//! means the end. No item is that far, so the page is empty, as for any offset past the last item.
//!
//! ```
//! use kernel::count::{Tally, len_i64, line_no, page_bound, row_index};
//! let rows = ["a", "b", "c"];
//! assert_eq!(len_i64(rows.len()), 3);
//! assert_eq!(line_no(0), 1); // the first row is the line 1
//! assert_eq!(row_index(line_no(2)), 2);
//! assert_eq!(page_bound(-10), 0);
//! assert_eq!(rows.iter().filter(|r| **r != "b").tally(), 2);
//! ```

use std::ops::AddAssign;

use crate::{Days, WorkingDays};

/// A collection's length as an `i64` for SQL, JSON or a register.
#[must_use]
pub fn len_i64(n: usize) -> i64 {
    // saturate: a collection holds at most `isize::MAX` items, so the bound is never reached
    i64::try_from(n).unwrap_or(i64::MAX)
}

/// A collection's length as a JSON `u64`.
#[must_use]
pub fn len_u64(n: usize) -> u64 {
    // saturate: a collection holds at most `isize::MAX` items, so the bound is never reached
    u64::try_from(n).unwrap_or(u64::MAX)
}

/// A page bound of the input (`limit`, `offset`, a number of an item) as an index: a negative
/// one is the start.
#[must_use]
pub fn page_bound(n: i64) -> usize {
    // saturate: the value is not negative after `max(0)`; only a bound past the address space
    // fails, and it means the end
    usize::try_from(n.max(0)).unwrap_or(usize::MAX)
}

/// The 1-based line number of the table row at `index` (a GL entry, a movement, a costing request,
/// a print form line, a reference to a row).
#[must_use]
pub fn line_no(index: usize) -> i64 {
    // saturate: a table holds at most `isize::MAX` rows, so the bound is never reached
    i64::try_from(index).map_or(i64::MAX, |i| i + 1)
}

/// The table index of the row with the 1-based line number `line` ([`line_no`]); a line before the
/// first gives the first row.
#[must_use]
pub fn row_index(line: i64) -> usize {
    // saturate: the value is not negative after `max(0)`; only a line past the address space fails,
    // and there is no row there
    usize::try_from(line.saturating_sub(1).max(0)).unwrap_or(usize::MAX)
}

/// Counts an iterator in the type of the count, so no conversion can truncate it.
///
/// - [`Tally::tally`] gives `i64`: persons, rows, documents. An `i64` counted by one per item does
///   not overflow: 2⁶³ items cannot be iterated.
/// - [`Tally::days`] / [`Tally::working_days`] give [`Days`] / [`WorkingDays`]: the calendar or
///   working days of a range, which cannot be added to each other.
/// - [`Tally::day_count`] gives `u32`, for code that still keeps the days of a date range as `u32`.
///   A date range has fewer than 2²⁸ days (chrono's whole calendar), far below `u32::MAX`.
/// - [`Tally::count_in`] gives any other integer type.
pub trait Tally: Iterator + Sized {
    /// The number of items as the integer type `N`.
    fn count_in<N: Default + AddAssign + From<u8>>(self) -> N {
        self.fold(N::default(), |mut n, _| {
            n += N::from(1);
            n
        })
    }

    /// The number of items as `i64`.
    fn tally(self) -> i64 {
        self.count_in()
    }

    /// The number of items (dates of a range) as `u32`.
    fn day_count(self) -> u32 {
        self.count_in()
    }

    /// The number of items as calendar days.
    fn days(self) -> Days {
        Days::new(self.tally())
    }

    /// The number of items as working days.
    fn working_days(self) -> WorkingDays {
        WorkingDays::new(self.tally())
    }
}

impl<I: Iterator> Tally for I {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lengths_and_bounds() {
        assert_eq!(len_i64(0), 0);
        assert_eq!(len_i64(42), 42);
        assert_eq!(len_u64(42), 42);
        assert_eq!(page_bound(-5), 0);
        assert_eq!(page_bound(0), 0);
        assert_eq!(page_bound(500), 500);
    }

    #[test]
    fn lines_from_one() {
        assert_eq!(line_no(0), 1);
        assert_eq!(line_no(9), 10);
        assert_eq!(row_index(1), 0);
        assert_eq!(row_index(0), 0);
        assert_eq!(row_index(-3), 0);
        assert_eq!(row_index(10), 9);
    }

    #[test]
    fn counts_in_the_type_of_the_count() {
        assert_eq!([1, 2, 3].iter().tally(), 3);
        assert_eq!(std::iter::empty::<u8>().day_count(), 0);
        assert_eq!((0..31).days(), Days::new(31));
        assert_eq!((0..22).working_days(), WorkingDays::new(22));
        assert_eq!((0..7).count_in::<u64>(), 7);
    }
}
