//! The dashboard cards of a single tax payer are memoized reads (`engine::verdict::memo`):
//! «Податковий календар» (`fop.calendar.get`) and «Статус і ліміт» (`fop.status.get`) read ready
//! answers. While no class of their input (the documents and the entries of the organization, the
//! records of the tax status, the card, the norms of the rates) has changed, a read is a comparison
//! of the counters and the answer as stored. The state of an obligation («прострочено», «до
//! сплати») depends on the business date, so the date is an argument of the unit: the first read of
//! a day computes it once. The answer is kept as the JSON that the method returns (a module that
//! needs the panel deadlines from the calendar reads them through `review.deadlines`).

use engine::prelude::*;
use engine::verdict::memo::{self, MemoKind, Miss, OfDay, Unit};
use kernel::Year;
use serde::{Deserialize, Serialize};

use crate::queries::obligations;

/// The kind of the remembered calendar (`slot`: the year; `args`: the business date).
pub const CALENDAR: &str = "fop.calendar";
/// The kind of the memoized status (`slot`: the requested date; `args`: the business date).
pub const STATUS: &str = "fop.status";

/// The kinds of the module (`m.memo`).
pub fn memo_kinds() -> [MemoKind; 2] {
    [
        MemoKind {
            code: CALENDAR,
            recompute: recompute_calendar,
        },
        MemoKind {
            code: STATUS,
            recompute: recompute_status,
        },
    ]
}

/// The slot of a calendar: its year.
#[derive(Serialize, Deserialize)]
struct YearSlot {
    year: i32,
}

/// The slot of a status: the requested date.
#[derive(Serialize, Deserialize)]
struct DateSlot {
    date: Date,
}

fn calendar_unit(org: &Id, year: Year, today: Date) -> Result<Unit> {
    Unit::of(
        *org,
        CALENDAR,
        &YearSlot { year: year.get() },
        &OfDay { today },
    )
}

fn status_unit(org: &Id, date: Date, today: Date) -> Result<Unit> {
    Unit::of(*org, STATUS, &DateSlot { date }, &OfDay { today })
}

/// The answer of `fop.calendar.get` for `org` and `year`: the stored one while it holds, otherwise
/// computed now, which makes the call a computation (`Miss::Escalate`).
pub(crate) fn calendar(ctx: &ReadCtx<'_>, org: &Id, year: Year) -> Result<Value> {
    memo::remembered(
        ctx,
        &calendar_unit(org, year, ctx.today())?,
        Miss::Escalate,
        |r| calendar_now(r, org, year),
    )
}

fn calendar_now(ctx: &ReadCtx<'_>, org: &Id, year: Year) -> Result<Value> {
    memo::json_of(&obligations::calendar(ctx, org, year)?)
}

/// The answer of `fop.status.get` of `org` on `date`, as [`calendar`].
pub(crate) fn status(ctx: &ReadCtx<'_>, org: &Id, date: Date) -> Result<Value> {
    memo::remembered(
        ctx,
        &status_unit(org, date, ctx.today())?,
        Miss::Escalate,
        |r| status_now(r, org, date),
    )
}

fn status_now(ctx: &ReadCtx<'_>, org: &Id, date: Date) -> Result<Value> {
    memo::json_of(&super::status_get::status_on(ctx, org, date)?)
}

fn recompute_calendar(ctx: &ReadCtx<'_>, org: &Id, slot: &Value) -> Result<Option<(Value, Value)>> {
    // saturate(own_value): the program wrote this memo slot itself; a slot of another shape
    // (another build) is not a slot of this check, so it is recomputed rather than read as a
    // default
    let year = memo::slot_of::<YearSlot>(slot).and_then(|s| Year::new(s.year).ok());
    let Some(year) = year else {
        return Ok(None);
    };
    Ok(Some((
        calendar_unit(org, year, ctx.today())?.args,
        calendar_now(ctx, org, year)?,
    )))
}

fn recompute_status(ctx: &ReadCtx<'_>, org: &Id, slot: &Value) -> Result<Option<(Value, Value)>> {
    let Some(DateSlot { date }) = memo::slot_of(slot) else {
        return Ok(None);
    };
    Ok(Some((
        status_unit(org, date, ctx.today())?.args,
        status_now(ctx, org, date)?,
    )))
}
