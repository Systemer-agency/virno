//! The current part of long-term liabilities under financial contracts on a balance date: the
//! principal of scheduled payments due within 12 months after the date (Інструкція 291, рах. 61 —
//! «поточні зобов'язання, переведені зі складу довгострокових, при настанні строку погашення
//! протягом дванадцяти місяців з дати балансу»; НП(С)БО 1, рядок 1610). Closing step 92 of
//! `mod-closing` moves the difference between this target and the 611/612 balance in either
//! direction.
//!
//! For a loan carried net of an unamortised fee, the carrying amount is what moves: the remaining
//! fee is split between the current and long-term parts in proportion to their principal, so
//! neither account gets a debit balance when the whole principal falls due within a year (НП(С)БО
//! 13 п. 31: the liability at amortised cost).

use chrono::{Months, NaiveDate};
use engine::acc;
use engine::ports::CurrentPortion;
use engine::prelude::*;
use kernel::{Exact, Rounding};

use crate::model::accounts::is_long_term_account;
use crate::model::at::At;
use crate::model::contract;
use crate::queries::balances::debt;
use crate::queries::fee::fees;
use crate::queries::timeline::Timeline;
use crate::registers::DebtPart;

pub(super) fn current_portions(
    ctx: &dyn PostingReads,
    org: &Id,
    date: NaiveDate,
) -> Result<Vec<CurrentPortion>> {
    let chart = ctx.chart()?;
    // НП(С)БО 11 п. 4 абз. 2: the part due within the horizon of the current liabilities from
    // the balance date
    let months = engine::norms::keys::CURRENT_LIABILITY_MONTHS.on(ctx, date)?;
    // saturate: the last representable date has no months after it
    let limit = date.checked_add_months(Months::new(months)).unwrap_or(date);
    let at = At::end_of(date);
    let mut out = Vec::new();
    for c in contract::of_org(ctx, org)? {
        if !c.kind.is_liability() {
            continue;
        }
        let account = c.account();
        if !is_long_term_account(&account) {
            continue;
        }
        let tl = Timeline::load(ctx, &c, at)?;
        let due: Amount = tl
            .rows
            .iter()
            .filter(|r| r.date > date && r.date <= limit)
            .map(|r| r.principal)
            .sum();
        // The overdue principal is not a current part of a long-term liability (it is on 605/606):
        // the target never exceeds the principal not yet due.
        let not_due = debt(ctx, &c, DebtPart::Principal, at)?.owed().amount();
        let mut target = due.min_of(not_due.max_of(Amount::ZERO));
        let left = fees(ctx, &c, at)?.left;
        if left.is_positive() && target.is_positive() && not_due.is_positive() {
            // The fee left by the share of the current part in the principal.
            target -= (Exact::from(left) * Exact::from(target))
                .checked_div(Exact::from(not_due))
                // saturate: the principal not yet due is positive (checked just above)
                .unwrap_or(Exact::ZERO)
                .round(Rounding::Kopeck);
        }
        let current_account = if c.is_foreign() {
            acc::CURRENT_PORTION_OF_LONG_TERM_DEBT_FOREIGN.code()
        } else {
            acc::CURRENT_PORTION_OF_LONG_TERM_DEBT_UAH.code()
        };
        out.push(CurrentPortion {
            counterparty: c.counterparty,
            contract: c.id,
            long_account: account.clone(),
            current_account: current_account.into(),
            long_subs: c.subs(&chart, &account),
            current_subs: c.subs(&chart, current_account),
            target: c.cur(target),
        });
    }
    Ok(out)
}
