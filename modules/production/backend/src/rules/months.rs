//! The months a state rule of production checks: those whose closing ran the production steps (the
//! levels wrote `production.calc`) and is current.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

use engine::closing::MonthStatus;
use engine::prelude::*;
use engine::{Area, CheckCtx};

use crate::registers;

/// The months of `area` to check:
/// * if the area is exactly one calendar month (the closing step calls the rules through
///   `check_rules` for its month while closing it): that month, if the levels have written
///   `production.calc` in it;
/// * otherwise (`integrity.start`): the closed months of the area with `production.calc`; a month
///   that «needs re-closing» (a document changed after its closing) is checked again after the
///   re-closing.
pub fn months(ctx: &ReadCtx<'_>, org: &Id, area: &Area) -> Result<Vec<Period>> {
    months_by(ctx, org, area, &mut |year| {
        let report = engine::closing::status(ctx, org, year)?;
        Ok(report.months.iter().map(|m| (m.period, m.status)).collect())
    })
}

/// [`months`] for a rule of a check: a year's closing status (the fingerprint of each of its
/// months) is computed once per check and shared by the production rules. The rules of a check only
/// read the database, so the status stays the same for the whole check.
pub fn months_in(ctx: &CheckCtx<'_>, org: &Id, area: &Area) -> Result<Vec<Period>> {
    type Memo = RefCell<HashMap<(Id, i32), Rc<Vec<(Period, MonthStatus)>>>>;
    let memo = ctx.shared_typed::<Memo>("production.closing_status", Default::default);
    months_by(&ctx.read, org, area, &mut |year| {
        if let Some(s) = memo.borrow().get(&(*org, year)) {
            return Ok(s.as_ref().clone());
        }
        let report = engine::closing::status(&ctx.read, org, year)?;
        let s: Vec<(Period, MonthStatus)> =
            report.months.iter().map(|m| (m.period, m.status)).collect();
        memo.borrow_mut().insert((*org, year), Rc::new(s.clone()));
        Ok(s)
    })
}

/// The closing status of the months of a year.
type YearStatus<'f> = dyn FnMut(i32) -> Result<Vec<(Period, MonthStatus)>> + 'f;

fn months_by(
    ctx: &ReadCtx<'_>,
    org: &Id,
    area: &Area,
    year_status: &mut YearStatus<'_>,
) -> Result<Vec<Period>> {
    let mut q = MovementQuery::new(registers::CALC, *org);
    if let Some(f) = area.from {
        q = q.after(MomentBound::start_of_day(Period::of(f).first_day()));
    }
    if let Some(t) = area.to {
        q = q.through(MomentBound::end_of_day(Period::of(t).last_day()));
    }
    let mut with_calc: Vec<Period> = ctx
        .movements(&q)?
        .iter()
        .map(|m| Period::of(m.moment.date))
        .collect();
    with_calc.dedup();
    with_calc.retain(|p| {
        area.from.is_none_or(|f| p.last_day() >= f) && area.to.is_none_or(|t| p.last_day() <= t)
    });
    if let (Some(from), Some(to)) = (area.from, area.to) {
        let p = Period::of(from);
        if from == p.first_day() && to == p.last_day() {
            return Ok(with_calc.into_iter().filter(|x| *x == p).collect());
        }
    }
    let mut status: BTreeMap<i32, Vec<(Period, MonthStatus)>> = BTreeMap::new();
    let mut out = Vec::new();
    for p in with_calc {
        if let std::collections::btree_map::Entry::Vacant(e) = status.entry(p.year()) {
            e.insert(year_status(p.year())?);
        }
        let closed = status[&p.year()]
            .iter()
            .any(|(q, s)| *q == p && *s == MonthStatus::Closed);
        if closed {
            out.push(p);
        }
    }
    Ok(out)
}
