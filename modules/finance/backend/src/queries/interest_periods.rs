//! The interest periods of a contract over days: what each period's accrual reaches by a given day
//! and what it accrues over a range of days. The closing step `finance.interest`
//! ([`super::accrual::pending`]) and «Довідка-розрахунок відсотків» ([`super::interest_calc`]) read
//! the periods only through [`InterestPeriods`], so the rows of the statement are the accruals of
//! the closing and add up to its entries. Otherwise they could diverge: a single segment
//! 02.11–30.11 across two interest periods would give 22 643,84, while the closing accrues
//! 21 863,01 + 780,82 = 22 643,83.

use chrono::NaiveDate;
use engine::prelude::*;

use super::timeline::{Period, Timeline};
use crate::model::terms::Terms;

/// The interest periods of a contract by its timeline and terms.
pub struct InterestPeriods<'a> {
    tl: &'a Timeline,
    terms: &'a Terms,
}

/// The part of one interest period within a range of days: its days and how much the period's
/// accrual grows over them, which is the amount the closing posts for these days.
#[derive(Debug, Clone, PartialEq)]
pub struct PeriodPart {
    pub period: Period,
    /// The first day of the part: the later of the start of the period and of the range.
    pub from: NaiveDate,
    /// The last day of the part: the earlier of the last day of the period and of the range.
    pub to: NaiveDate,
    /// The accrual of the period through `to` less its accrual through the day before `from`.
    pub amount: Amount,
}

impl<'a> InterestPeriods<'a> {
    pub fn of(tl: &'a Timeline, terms: &'a Terms) -> InterestPeriods<'a> {
        InterestPeriods { tl, terms }
    }

    /// The periods in their order.
    pub fn periods(&self) -> &'a [Period] {
        &self.tl.periods
    }

    /// The amount `period` has accrued by the end of day `through` ([`Timeline::period_target`]):
    /// for daily interest, the interest of its days up to that day, rounded once; for the constant
    /// periodic rate, its share of the schedule's interest.
    pub fn accrued_through(&self, period: &Period, through: NaiveDate) -> Amount {
        self.tl.period_target(self.terms, period, through)
    }

    /// The last day of `period` covered by an accrual through the end of day `through`: `through`,
    /// but no later than the day before the end of a closed period.
    pub fn last_day(period: &Period, through: NaiveDate) -> NaiveDate {
        match period.end {
            Some(e) => through.min(kernel::dates::prev_day(e)),
            None => through,
        }
    }

    /// The parts of the periods within the days `[from, to]`, in order, each with what its period
    /// accrues over those days. Parts with nothing accrued (no principal on their days) are left
    /// out.
    pub fn parts(&self, from: NaiveDate, to: NaiveDate) -> Vec<PeriodPart> {
        let mut out = Vec::new();
        for p in self.periods() {
            let a = p.start.max(from);
            let b = Self::last_day(p, to);
            if a > b {
                continue;
            }
            let before = if a > p.start {
                self.accrued_through(p, kernel::dates::prev_day(a))
            } else {
                Amount::ZERO
            };
            let amount = self.accrued_through(p, b) - before;
            if amount.is_zero() {
                continue;
            }
            out.push(PeriodPart {
                period: p.clone(),
                from: a,
                to: b,
                amount,
            });
        }
        out
    }

    /// The start of the period containing day `d`; `None` for a day before the first period.
    pub fn period_start_of(&self, d: NaiveDate) -> Option<NaiveDate> {
        self.tl.period_of(d).map(|p| p.start)
    }
}
