//! The calendar driver of the volume modes: years → months → days, resumable on any day.
//!
//! ```text
//! for each month from the cursor up to the cutoff (at most `months` of them in one call):
//!     for every day after the cursor (up to the cutoff day):        — a step each
//!         the Day parts of the template, by order
//!         the Month parts anchored to this day, by order
//!     if the whole month is inside the cutoff:
//!         the un-anchored Month parts, by order                      — a step each
//!         closing.month.close (not December, not a month a part keeps open),
//!         after December: closing.year.close                         — a step
//!     move the cursor
//! ```
//!
//! A call stops between two parts when its [`Limit`] says so (after `days` steps, or when its time
//! budget is spent). The cursor names the last day done and how many parts of the next day are done
//! (`Cursor::part`), or, at the last day of a whole month, how many of its month-end parts are done
//! (`Cursor::month_end_pending`). The stop is only a place in the calendar, never a cutoff: a
//! database continued from it is the same as one seeded in one call. A day is split between its
//! parts because a day of a full database takes seconds (the payout of the wages of a large staff)
//! and a step of `demo.extend` holds the writer for one at most (M6, `Hold::Step`). The month end
//! is split because its parts (the tax invoices, the ЄРПН, the payroll) and its closing take
//! seconds each. A call does at least one part: a part is not divided further.
//!
//! Which parts run where is `engine::demo::DemoPart::runs`: a story Month part that is not
//! multi-year runs only in the months of the story. With the volume off this driver is not used:
//! the story runs month by month by itself.

use std::time::{Duration, Instant};

use chrono::Datelike;
use engine::demo::{Cursor, Demo, Slot};
use engine::prelude::*;

/// How much of the calendar one call seeds (`demo.seed` / `demo.extend`). Every bound that is set
/// applies; with none, it seeds up to the cutoff.
#[derive(Debug, Clone, Copy, Default)]
pub struct Limit {
    /// At most this many months (a month whose days are partly done counts as one).
    pub months: Option<u32>,
    /// At most this many steps: a day, a month-end part, a closing.
    pub days: Option<u32>,
    /// No part of a day starts after this much time has passed. A month-end step (a part or the
    /// closing, seconds each on a full database) starts only as the first part of a call or while
    /// less than `1 /` [`MONTH_END_SHARE`] of the budget is spent.
    pub budget: Option<Duration>,
    /// Set on a later step of a task that has run the calendar before. Its first step looked for
    /// the months that the program asks to re-close after an upgrade (a task of another build is
    /// cancelled, so the program is the one that began it), and only a chain already running is
    /// continued. The search reads the closings of every closed month (the norms they used, the
    /// class 8, the deductions of the sales), so it runs once a task, not once a step.
    pub continued: bool,
}

/// A step of a month end starts only in the first `1 / MONTH_END_SHARE` of the budget.
pub const MONTH_END_SHARE: u32 = 2;

/// What a run of the calendar did ([`run`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Ran {
    /// The cutoff of the plan is reached.
    pub complete: bool,
    /// The steps run: days, month-end parts, closings (a day stopped between its parts is not
    /// counted until its last part runs).
    pub steps: u32,
    /// The months finished.
    pub months: u32,
    /// The parts and closings run (the parts of a day one by one).
    pub parts: u32,
}

/// Runs the calendar of `demo` from its cursor to the cutoff of its plan within `limit`: what it
/// did, [`Ran::complete`] when the cutoff is reached.
pub fn run(demo: &mut Demo<'_, '_>, limit: Limit) -> Result<Ran> {
    let mut ran = Ran::default();
    ran.complete = run_counted(demo, limit, &mut ran)?;
    Ok(ran)
}

/// The counters of a run that decide whether the next part may start; the first part of a call
/// always does.
struct Gate {
    limit: Limit,
    started: Instant,
}

impl Gate {
    /// The next part may start after `ran`: within `days` steps, and before `1 / share` of the
    /// budget is spent.
    fn open(&self, ran: &Ran, share: u32) -> bool {
        ran.parts == 0
            || (self.limit.days.is_none_or(|d| ran.steps < d)
                && self
                    .limit
                    .budget
                    .is_none_or(|b| self.started.elapsed() < b / share))
    }
}

fn run_counted(demo: &mut Demo<'_, '_>, limit: Limit, ran: &mut Ran) -> Result<bool> {
    let through = demo.plan().through;
    let gate = Gate {
        limit,
        started: Instant::now(),
    };
    if !reclose(demo, ran, &gate)? {
        return Ok(false);
    }
    loop {
        let cursor = demo.cursor();
        let period = cursor.period;
        if period > through.period() {
            return Ok(true);
        }
        let whole = through.completes(period);
        let last_day = if whole {
            period.last_day()
        } else {
            through.last_date()
        };
        if !whole && cursor.day >= last_day.day() {
            // The open month of the cutoff is done up to its last day.
            return Ok(true);
        }
        if limit.months.is_some_and(|m| ran.months >= m) {
            return Ok(false);
        }
        let seeded = usize::try_from(cursor.day).map_err(Error::internal)?;
        // The parts of the first day that an earlier call has done.
        let mut part_done = cursor.part;
        for date in period
            .first_day()
            .iter_days()
            .skip(seeded)
            .take_while(|d| *d <= last_day)
        {
            demo.enter(Some(period), Some(date));
            let parts = demo.slot_parts(Slot::Day(date))?;
            let skip = usize::try_from(std::mem::take(&mut part_done)).map_err(Error::internal)?;
            let started = Instant::now();
            for (done, &part) in (skip + 1..).zip(parts.iter().skip(skip)) {
                if !gate.open(ran, 1) {
                    return Ok(false);
                }
                demo.run_part(part)?;
                ran.parts += 1;
                let done = u32::try_from(done).map_err(Error::internal)?;
                demo.set_cursor(Cursor::within(period, date.day(), done));
            }
            // A day with no parts is a step too: the cursor moves past it.
            if parts.len() <= skip && !gate.open(ran, 1) {
                return Ok(false);
            }
            demo.slot_logged(Slot::Day(date), started);
            demo.set_cursor(Cursor::on(period, date.day()));
            ran.steps += 1;
            if parts.is_empty() {
                ran.parts += 1;
            }
        }
        if whole {
            demo.enter(Some(period), None);
            let parts = demo.slot_parts(Slot::MonthEnd)?;
            let done = demo.cursor().end;
            let skip = usize::try_from(done).map_err(Error::internal)?;
            for (end, &part) in (done + 1..).zip(parts.iter().skip(skip)) {
                if !gate.open(ran, MONTH_END_SHARE) {
                    return Ok(false);
                }
                demo.run_part(part)?;
                demo.set_cursor(Cursor {
                    end,
                    ..Cursor::on(period, period.last_day().day())
                });
                ran.steps += 1;
                ran.parts += 1;
            }
            if !gate.open(ran, MONTH_END_SHARE) {
                return Ok(false);
            }
            if period.month() < 12 {
                if !demo.is_period_kept_open(period) {
                    demo.close_month(period.month())?;
                }
            } else {
                close_year(demo, period.year())?;
            }
            demo.set_cursor(Cursor::at(period.next()));
            ran.steps += 1;
            ran.parts += 1;
        }
        ran.months += 1;
    }
}

/// Keeps the closed months of the calendar closed and current across an upgrade of the program (so
/// that databases made by 0.15.0 upgrade without surprises). A release that corrects a past value
/// of a norm that closed months used (the built-in consumer price index of 2022–2026, read by the
/// indexation of the payroll) or changes the steps of the closing makes them «потребує
/// перезакриття», and closing the next month is rejected: «спершу перезакрийте …». The seeding does
/// what the accountant would, with the same chain that the server runs after an upgrade
/// (`closing.afterUpdate.step`, `engine::closing::after_update`): a month whose closing comes out
/// the same is kept, otherwise it reopens the months from the last closed one back to the first
/// such month and closes them again in order, a month per step (a closing takes seconds on a full
/// database, so the budget of a call holds: the next call continues). `all: true` takes every
/// closed month from the first whose norm changed, whatever else changed, because «Дозаповнити
/// демо-дані» is the accountant's own request. A chain that the server began is continued the same
/// way. While a chain runs, the session keeps [`engine::demo::RECLOSING`] (the seeding is not
/// complete). Returns `false` if the budget is spent before the months are closed again.
fn reclose(demo: &mut Demo<'_, '_>, ran: &mut Ran, gate: &Gate) -> Result<bool> {
    let org = demo.org;
    // If there is nothing to close again and no chain, this is not a step of the call (a later step
    // of a task looks for nothing new, `Limit::continued`).
    if demo.get(engine::demo::RECLOSING).is_none()
        && !engine::closing::after_update::running(&demo.ctx.read(), &org)?
        && (gate.limit.continued
            || !engine::closing::after_update::pending(&demo.ctx.read(), &org)?)
    {
        return Ok(true);
    }
    loop {
        if !gate.open(ran, MONTH_END_SHARE) {
            return Ok(false);
        }
        let r = demo.call("closing.afterUpdate.step", crate::rpc::after_update(org)?)?;
        ran.steps += 1;
        ran.parts += 1;
        match r["did"].as_str() {
            // KEPT: the closing of the month came out the same, the next stale month may follow
            Some("REOPENED" | "CLOSED" | "KEPT") if r["more"] == json!(true) => {
                demo.put(engine::demo::RECLOSING, &r["period"])?;
            }
            Some("NOTHING" | "REOPENED" | "CLOSED") => {
                demo.take(engine::demo::RECLOSING);
                return Ok(true);
            }
            _ => {
                let why = "Демо-дані не продовжено: не вдалося перезакрити місяці після оновлення програми";
                return Err(Error::business(match r["reason"].as_str() {
                    Some(reason) => format!("{why}: {reason}"),
                    None => why.to_string(),
                }));
            }
        }
    }
}

/// `closing.year.close` of `year`; a failure stops the seeding with its reason.
pub(crate) fn close_year(demo: &mut Demo<'_, '_>, year: i32) -> Result<()> {
    let org = demo.org;
    let closing = demo.call("closing.year.close", crate::rpc::org_year(org, year)?)?;
    if closing["closed"] != json!(true) {
        let reason = engine::demo::failure_text(demo.ctx.app(), &closing)?;
        return Err(Error::business(format!("Демо-дані не створено: {reason}")));
    }
    Ok(())
}
