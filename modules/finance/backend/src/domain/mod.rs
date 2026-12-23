//! Pure calculations of financial contracts, without `ctx`, each with unit tests on hand-checked
//! numbers: the calendar of payments ([`dates`]), day counts and the interest of a period
//! ([`interest`]), the annuity payment and the present value of lease payments ([`annuity`]),
//! schedules (annuity, differentiated, bullet, custom and the constant periodic rate of a finance
//! lease, [`schedule`]), the straight-line recognition of an operating lease ([`straight_line`]),
//! the hryvnia book value of part of a currency balance ([`book_value`]), the value of the part of
//! a currency advance that a recognition takes in the sequence of the advances ([`advance`]) and
//! the effective interest rate of a loan with a fee ([`effective_rate`]).
//!
//! Rules:
//! * interest of day `d` is charged on the balance at the end of day `d`: the day of the receipt
//!   counts, the day of the repayment does not ((unverified) against the practice of the banks);
//! * the interest of a period is the sum of the unrounded daily amounts, rounded to a kopeck (a
//!   cent) once, half away from zero, so the sum of a period does not depend on where a month end
//!   or a payment cut it;
//! * annuity `A = round2(P · i / (1 − (1 + i)^−n))`, `i = rate / 12 / 100` (practice of the banks,
//!   (unverified)); the last payment takes the rest of the principal;
//! * a finance lease uses the constant periodic rate on the outstanding liability (НП(С)БО 14
//!   розд. II п. 1, in the edition of наказ № 468): the last period takes «payment − rest», so the
//!   finance cost totals «minimum lease payments − recognised amount».

pub mod advance;
pub mod annuity;
pub mod book_value;
pub mod dates;
pub mod dividends;
pub mod effective_rate;
pub mod interest;
pub mod schedule;
pub mod straight_line;

#[cfg(test)]
pub(crate) mod test_util {
    //! Helpers of the unit tests of the folder.

    use chrono::NaiveDate;
    use kernel::Amount;

    pub fn d(s: &str) -> NaiveDate {
        kernel::parse_date(s).unwrap()
    }

    pub fn a(s: &str) -> Amount {
        s.parse().unwrap()
    }
}
