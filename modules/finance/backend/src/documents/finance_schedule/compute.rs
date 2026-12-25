//! Computes the rows of «Графік платежів» as of its date: the first schedule from the terms of the
//! contract; a new one from the state of the contract (the principal outstanding, the remaining
//! payment dates, the interest of the running period) by the method and the mode (`REDUCE_TERM`
//! shrinks the term, `REDUCE_PAYMENT` the payment); and the interest and balances of rows whose
//! principal is entered by hand.

use chrono::NaiveDate;
use engine::prelude::*;
use engine::typed::FieldSet;
use kernel::{CurAmount, Currency, Exact, Percent};

use super::{ScheduleMode, ScheduleRow, ScheduleTables};
use crate::domain::annuity::annuity_payment;
use crate::domain::interest::{BaseDays, InterestMethod, days};
use crate::domain::schedule::{self, Plan, PrincipalRule, ScheduleMethod, equal_part};
use crate::model::at::At;
use crate::model::contract::FinContract;
use crate::model::fin_kind::FinKind;
use crate::queries::balances::{accrued, debt};
use crate::queries::timeline::Timeline;
use crate::registers::DebtPart;

/// The state a schedule is computed from: before the document on the timeline.
pub fn preview_at(doc: &Document) -> At {
    let bound = if doc.seq == 0 {
        MomentBound::end_of_day(doc.date)
    } else {
        MomentBound::Before(doc.moment())
    };
    At::new(bound, Some(doc.id))
}

/// How the rows of a schedule are computed on its date.
pub(super) struct Basis {
    plan_start: NaiveDate,
    period_start: NaiveDate,
    pub(super) balance: Amount,
    prefix_raw: Exact,
    prefix_accrued: Amount,
    /// Remaining payment dates of the schedule in force (for a new version).
    remaining: Vec<NaiveDate>,
    /// The previous schedule in force (a new version), its next principal payment.
    next_part: Option<Amount>,
    next_total: Option<Amount>,
    /// First version of the contract (by the terms).
    pub(super) first: bool,
}

pub(super) fn basis(
    ctx: &dyn engine::BoundedReads,
    c: &FinContract,
    doc: &Document,
) -> Result<Basis> {
    let at = preview_at(doc);
    let tl = Timeline::load(ctx, c, at)?;
    let has_version = tl.versions.iter().any(|v| v.doc.is_some());
    // saturate: a contract without its start date starts on the date of the schedule
    let start = c.terms.interest_start().unwrap_or(doc.date);
    if !has_version {
        let mut balance = c.terms.schedule_principal();
        if c.kind == FinKind::LeaseInFinance {
            let recognized = debt(ctx, c, DebtPart::Principal, at)?.owed().amount();
            if recognized.is_positive() {
                balance = recognized;
            }
        }
        if c.kind.is_operating_lease() {
            balance = Amount::ZERO;
        }
        return Ok(Basis {
            plan_start: start,
            period_start: start,
            balance,
            prefix_raw: Exact::ZERO,
            prefix_accrued: Amount::ZERO,
            remaining: Vec::new(),
            next_part: None,
            next_total: None,
            first: true,
        });
    }
    let p = debt(ctx, c, DebtPart::Principal, at)?.owed();
    let o = debt(ctx, c, DebtPart::Overdue, at)?.owed();
    let balance = p.checked_add(o)?.amount();
    let date = doc.date;
    let (period_start, prefix_raw, prefix_accrued) = match tl.period_of(date) {
        Some(per) if per.start < date && c.terms.interest_method == InterestMethod::Daily => {
            let raw = tl.raw_interest(&c.terms, per.start, date);
            let acc = accrued(ctx, c, per.start, at)?.owed().amount();
            (per.start, raw, acc)
        }
        _ => (date, Exact::ZERO, Amount::ZERO),
    };
    let after: Vec<&schedule::Row> = tl.rows.iter().filter(|r| r.date > date).collect();
    Ok(Basis {
        plan_start: date,
        period_start,
        balance,
        prefix_raw,
        prefix_accrued,
        remaining: after.iter().map(|r| r.date).collect(),
        next_part: after
            .iter()
            .find(|r| r.principal.is_positive())
            .map(|r| r.principal),
        next_total: after.first().map(|r| r.total),
        first: false,
    })
}

/// Rows computed by the method and mode (`None`: a custom schedule has to be entered).
pub(super) fn generate(
    c: &FinContract,
    b: &Basis,
    method: Option<ScheduleMethod>,
    mode: Option<ScheduleMode>,
) -> Option<Vec<schedule::Row>> {
    if c.kind.is_operating_lease() {
        return None;
    }
    if b.first {
        let mut plan = c.terms.plan(b.balance)?;
        if c.kind == FinKind::LeaseInFinance {
            // saturate: a blank payment of a finance lease is zero; the check of the contract
            // rejects it
            plan.rule = PrincipalRule::Lease(c.terms.payment_amount.unwrap_or(Amount::ZERO));
        } else if let Some(m) = method
            && Some(m) != c.terms.method
        {
            let mut t = c.terms.clone();
            t.method = Some(m);
            plan = t.plan(b.balance)?;
        }
        return Some(schedule::build(&plan));
    }
    let method = method.or(c.terms.method)?;
    if b.remaining.is_empty() || !b.balance.is_positive() {
        return Some(Vec::new());
    }
    let n = crate::domain::dates::count(&b.remaining);
    let reduce_term = match mode {
        Some(ScheduleMode::ReducePayment) => false,
        Some(ScheduleMode::ReduceTerm) | None => true,
    };
    let (rule, stop) = match method {
        ScheduleMethod::Annuity if reduce_term => (
            // saturate: a blank next annuity total is computed by the plan
            PrincipalRule::Annuity(b.next_total.unwrap_or(Amount::ZERO)),
            true,
        ),
        ScheduleMethod::Annuity => (
            PrincipalRule::Annuity(annuity_payment(b.balance, c.terms.rate, n)),
            false,
        ),
        ScheduleMethod::Differentiated if reduce_term => {
            // saturate: a blank next part in the equal method means the rest of the principal
            (PrincipalRule::Equal(b.next_part.unwrap_or(b.balance)), true)
        }
        ScheduleMethod::Differentiated => (PrincipalRule::Equal(equal_part(b.balance, n)), false),
        ScheduleMethod::Bullet => (PrincipalRule::Bullet, false),
        ScheduleMethod::Custom => return None,
    };
    let mut plan = Plan::new(b.plan_start, b.balance, b.remaining.clone(), rule);
    plan.period_start = b.period_start;
    plan.rate = c.terms.rate;
    plan.day_count = c.terms.day_count;
    plan.method = c.terms.interest_method;
    plan.prefix_raw = b.prefix_raw;
    plan.prefix_accrued = b.prefix_accrued;
    plan.stop_when_repaid = stop;
    Some(schedule::build(&plan))
}

/// Interest, totals and balances of rows whose principal is given.
pub(super) fn complete(
    c: &FinContract,
    b: &Basis,
    rows: &[(NaiveDate, Amount, Option<Amount>)],
) -> Vec<schedule::Row> {
    let balance = if c.kind.is_operating_lease() || b.balance.is_zero() {
        rows.iter().map(|r| r.1).sum()
    } else {
        b.balance
    };
    if c.terms.interest_method == InterestMethod::Periodic {
        // A lease schedule keeps the interest of its rows.
        let mut left = balance;
        let mut from = b.period_start;
        return rows
            .iter()
            .map(|(date, principal, interest)| {
                left -= *principal;
                let period_days = days(c.terms.day_count, from, *date);
                from = *date;
                // saturate: a row without interest has none
                let interest = interest.unwrap_or(Amount::ZERO);
                schedule::Row {
                    date: *date,
                    days: period_days,
                    principal: *principal,
                    interest,
                    total: *principal + interest,
                    balance: left,
                }
            })
            .collect();
    }
    let mut plan = Plan::new(
        b.plan_start,
        balance,
        rows.iter().map(|r| r.0).collect(),
        PrincipalRule::Fixed(rows.iter().map(|r| r.1).collect()),
    );
    plan.period_start = b.period_start;
    plan.rate = if c.kind.is_operating_lease() {
        Percent::ZERO
    } else {
        c.terms.rate
    };
    plan.day_count = c.terms.day_count;
    plan.prefix_raw = b.prefix_raw;
    plan.prefix_accrued = b.prefix_accrued;
    schedule::build(&plan)
}

/// Writes the rows of a schedule in the currency of its contract.
pub(super) fn put_rows(doc: &mut Document, currency: Currency, rows: &[schedule::Row]) {
    let cur = |a: Amount| CurAmount::new(a, currency);
    let table: Vec<Row> = rows
        .iter()
        .map(|r| {
            let mut row = Row::new();
            ScheduleRow {
                date: r.date,
                principal: cur(r.principal),
                interest: Some(cur(r.interest)),
                total: Some(cur(r.total)),
                balance: Some(cur(r.balance)),
                days: Some(BaseDays(r.days)),
            }
            .write(&mut row);
            row
        })
        .collect();
    doc.tables
        .insert(ScheduleTables::F.rows.name().into(), table);
}

/// Totals of a schedule.
pub fn totals(rows: &[schedule::Row]) -> (Amount, Amount, Amount) {
    let p: Amount = rows.iter().map(|r| r.principal).sum();
    let i: Amount = rows.iter().map(|r| r.interest).sum();
    (p, i, p + i)
}

/// Rows of a schedule for a contract on a date by its terms or state (the RPC preview and the
/// empty table of the document).
pub fn compute(
    ctx: &ReadCtx<'_>,
    c: &FinContract,
    doc: &Document,
    method: Option<ScheduleMethod>,
    mode: Option<ScheduleMode>,
) -> Result<Option<Vec<schedule::Row>>> {
    let b = basis(ctx, c, doc)?;
    Ok(generate(c, &b, method, mode))
}
