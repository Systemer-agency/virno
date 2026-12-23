//! The loan origination fee in the amortised cost of the liability (the policy
//! `finance.feeRecognition = AMORTIZED`). The fee paid reduces the hryvnias of the principal in
//! `finance.debt` (its currency amount, the principal owed, does not change). At every month end
//! the closing step `finance.interest` amortises it to 952, leaving only what the effective rate
//! says is still unamortised.
//!
//! What is left on a date `t` ([`unamortized_target`]): the principal not yet due plus the interest
//! of the current period accrued through `t`, less the present value, at the effective rate, of the
//! remaining payments of the schedule in force. The rate comes from the contract's first schedule:
//! it discounts that schedule's payments to the principal less the fees
//! ([`crate::domain::effective_rate`]; НП(С)БО 12 п. 3, НП(С)БО 13 п. 31). A later schedule (an
//! early repayment, a restructuring) is discounted at the same rate, so a change in the payments
//! moves the fee to expenses immediately; nothing is left after the last payment. A contract
//! without a schedule (a credit line, an overdraft) amortises the fee evenly by days up to its
//! maturity, or, without a maturity, at the first month end. Equal parts apply only where the
//! effective rate cannot be computed (unverified).

use chrono::NaiveDate;
use engine::prelude::*;
use kernel::{Exact, Rounding};

use crate::domain::book_value::Carried;
use crate::domain::effective_rate::{Flow, daily_rate, present_value};
use crate::domain::interest::days;
use crate::model::at::At;
use crate::model::contract::FinContract;
use crate::queries::timeline::Timeline;
use crate::registers::{DebtPart, DebtRecord};

/// A contract's fees at `at` and the part of them not yet amortised.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Fees {
    /// The fees paid (the movements of the principal that reduce only its hryvnias).
    pub paid: Amount,
    /// Not amortised yet: the principal owed less its hryvnias.
    pub left: Amount,
}

/// The fees of a hryvnia contract. A currency contract has none here, because its fee is expensed
/// immediately.
pub fn fees(ctx: &dyn PostingReads, c: &FinContract, at: At) -> Result<Fees> {
    if c.is_foreign() || !c.kind.is_liability() {
        return Ok(Fees::default());
    }
    let f = DebtRecord::F;
    let q = MovementQuery::new(DebtRecord::CODE, c.org)
        .filter(
            DimFilter::new()
                .dim(f.contract, &c.r())
                .dim(f.part, &DebtPart::Principal),
        )
        .through(at.bound);
    let mut out = Fees::default();
    for m in ctx.movements(&q)? {
        if !at.bound.includes(m.moment) || at.exclude == Some(m.recorder_id) {
            continue;
        }
        let moved = Carried::new(
            c.cur(m.row.amount(f.cur_amount.name())?),
            m.row.amount(f.amount.name())?,
        );
        // What the principal owes (the nominal) less what it is carried at (hryvnias). This is a
        // hryvnia contract, so the nominal is in hryvnias too.
        // saturate: no fee left to recognise means none
        let gap = moved.fee_left().unwrap_or(Amount::ZERO);
        if m.sign < 0 {
            out.left -= gap;
            if moved.owed().is_zero() {
                out.paid += moved.book();
            }
        } else {
            out.left += gap;
        }
    }
    Ok(out)
}

/// The position of day `d`, counted from the contract start in days of its day-count base.
fn position(c: &FinContract, start: NaiveDate, d: NaiveDate) -> u32 {
    // saturate: a count before the start of the use is no months of use
    u32::try_from(days(c.terms.day_count, start, d)).unwrap_or(0)
}

/// What of the fees `paid` is left on the end of day `t` by the effective rate (see the module
/// documentation), rounded to a kopeck.
pub fn unamortized_target(c: &FinContract, tl: &Timeline, paid: Amount, t: NaiveDate) -> Amount {
    let Some(start) = c.terms.start else {
        return Amount::ZERO;
    };
    let first = tl
        .versions
        .first()
        .map(|v| v.rows.as_slice())
        // saturate: a contract without versions has no rows of the schedule
        .unwrap_or(&[]);
    let principal: Amount = first.iter().map(|r| r.principal).sum();
    let flows: Vec<Flow> = first
        .iter()
        .filter(|r| r.date > start)
        .map(|r| Flow {
            day: position(c, start, r.date),
            amount: r.principal + r.interest,
        })
        .collect();
    let rate = principal
        .is_positive()
        .then(|| daily_rate(&flows, principal - paid))
        .flatten();
    let next = kernel::dates::next_day(t);
    let Some(rate) = rate else {
        // Without an effective rate, amortises evenly by days up to the maturity; without a
        // maturity, nothing is left.
        let Some(end) = c.terms.maturity.filter(|e| *e > start) else {
            return Amount::ZERO;
        };
        if next >= end {
            return Amount::ZERO;
        }
        let all = (end - start).num_days();
        let rest = (end - next.max(start)).num_days();
        let whole = |n: i64| Exact::from(Amount::from_int(n));
        return (Exact::from(paid) * whole(rest))
            .checked_div(whole(all))
            // saturate: the term has at least one day
            .unwrap_or(Exact::ZERO)
            .round(Rounding::Kopeck);
    };
    // The principal not yet due and the interest of the current period through `t`.
    let owed = tl.balance_at(t) - tl.overdue_at(t);
    if !owed.is_positive() {
        return Amount::ZERO;
    }
    let accrued = tl
        .period_of(t)
        .map(|p| tl.period_target(&c.terms, p, t))
        // saturate: a date outside the periods of the schedule has nothing accrued
        .unwrap_or(Amount::ZERO);
    let remaining: Vec<Flow> = tl
        .rows
        .iter()
        .filter(|r| r.date > t)
        .map(|r| Flow {
            day: position(c, start, r.date),
            amount: r.principal + r.interest,
        })
        .collect();
    let value = present_value(&remaining, rate, position(c, start, next));
    (Exact::from(owed) + Exact::from(accrued) - value)
        .round(Rounding::Kopeck)
        .max_of(Amount::ZERO)
        .min_of(paid)
}
