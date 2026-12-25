//! Registration deadlines of the tax invoices and adjustments in a date window, kept as a
//! remembered read (`engine::verdict::memo`). The dashboard card «Терміни ПДВ» (`vat.deadline.list`
//! for the previous and the working month), the screen «Строки реєстрації» and its totals
//! (`vat.deadlineTotals.get`) read ready lines: while no class of their input (the documents, the
//! ЄРПН records, the counterparty cards, the deadline and penalty norms) has changed, a read only
//! compares the counters and returns the lines as stored. The lines are for the business date:
//! «днів залишилось» and the penalty forecast change with it, so the date is an argument of the
//! unit, and the first read of a day computes them once.

use chrono::NaiveDate;
use engine::prelude::*;
use engine::verdict::memo::{self, MemoKind, Miss, OfDay, Unit};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::simulator::{StatusLine, issued_documents, status_line};

/// The kind of the remembered lines (`slot`: the window of dates; `args`: the business date).
pub const DEADLINE_LINES: &str = "vat.deadline_lines";

/// The kind of the module (`m.memo`).
pub fn memo_kind() -> MemoKind {
    MemoKind {
        code: DEADLINE_LINES,
        recompute,
    }
}

/// A line as stored: its JSON plus the norms that the list omits (the panel's texts read them), so
/// a line read back equals the computed one.
#[derive(Debug, Clone, PartialEq)]
struct KeptLine(StatusLine);

#[derive(Serialize)]
struct LineOut<'a> {
    #[serde(flatten)]
    line: &'a StatusLine,
    deadline_basis: &'a Option<String>,
    penalty_basis: &'a Option<String>,
    scale_basis: &'a Option<String>,
}

#[derive(Deserialize)]
struct LineIn {
    #[serde(flatten)]
    line: StatusLine,
    deadline_basis: Option<String>,
    penalty_basis: Option<String>,
    #[serde(default)]
    scale_basis: Option<String>,
}

impl Serialize for KeptLine {
    fn serialize<S: serde::Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        LineOut {
            line: &self.0,
            deadline_basis: &self.0.deadline_basis,
            penalty_basis: &self.0.penalty_basis,
            scale_basis: &self.0.scale_basis,
        }
        .serialize(s)
    }
}

impl<'de> Deserialize<'de> for KeptLine {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        let i = LineIn::deserialize(d)?;
        let mut line = i.line;
        line.deadline_basis = i.deadline_basis;
        line.penalty_basis = i.penalty_basis;
        line.scale_basis = i.scale_basis;
        Ok(KeptLine(line))
    }
}

/// The slot of the lines: the window of document dates.
#[derive(Serialize, Deserialize)]
struct Window {
    from: NaiveDate,
    to: NaiveDate,
}

fn unit(org: &Id, from: NaiveDate, to: NaiveDate, today: NaiveDate) -> Result<Unit> {
    Unit::of(*org, DEADLINE_LINES, &Window { from, to }, &OfDay { today })
}

/// The lines of `org`'s issued documents dated `from`..=`to` as of the business date, in document
/// (date) order. Returns the stored lines while they are valid; otherwise computes them now, which
/// makes the call a computation (`Miss::Escalate`).
pub fn deadline_lines(
    ctx: &ReadCtx<'_>,
    org: &Id,
    from: NaiveDate,
    to: NaiveDate,
) -> Result<Vec<StatusLine>> {
    let today = ctx.today();
    let kept: Vec<KeptLine> =
        memo::remembered(ctx, &unit(org, from, to, today)?, Miss::Escalate, |r| {
            computed(r, org, from, to, today)
        })?;
    Ok(kept.into_iter().map(|k| k.0).collect())
}

fn computed(
    ctx: &ReadCtx<'_>,
    org: &Id,
    from: NaiveDate,
    to: NaiveDate,
    today: NaiveDate,
) -> Result<Vec<KeptLine>> {
    issued_documents(ctx, org, from, to)?
        .iter()
        .map(|d| status_line(ctx, d, today).map(KeptLine))
        .collect()
}

fn recompute(ctx: &ReadCtx<'_>, org: &Id, slot: &Value) -> Result<Option<(Value, Value)>> {
    let Some(Window { from, to }) = memo::slot_of(slot) else {
        return Ok(None);
    };
    let today = ctx.today();
    let lines = computed(ctx, org, from, to, today)?;
    Ok(Some((
        unit(org, from, to, today)?.args,
        memo::json_of(&lines)?,
    )))
}
