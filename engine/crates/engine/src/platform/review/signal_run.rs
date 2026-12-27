//! Counts the signals of a section (`review.signal.list`, the section's workplace) in one pass over
//! a database snapshot, without a write lock. Every signal is counted in the read-only window of
//! the review (`run::read_only`) on behalf of «Система». The caller is filtered before (only the
//! signals of the caller's menu are counted at all) and after (a deadline by its `requires`). A
//! signal that fails with an error or a panic goes to `failed` with a message for the user, and the
//! others are still returned.

use std::panic::{AssertUnwindSafe, catch_unwind};

use chrono::NaiveDate;
use kernel::Amount;
use serde::Serialize;
use serde_json::Value;

use super::ctx::ReviewCtx;
use super::deadline::DeadlineStatus;
use super::run::{Caller, NotDone, read_only, run_deadlines_of};
use super::signal::{Counter, DeadlineFilter, SignalCost, SignalEntry, SignalScope, SignalValue};
use crate::codes::CodeEnum;
use crate::ctx::ReadCtx;
use crate::error::{Error, Result};
use crate::platform::api::target::{JournalStatus, Target, link};
use crate::platform::closing::Severity;
use crate::platform::verdict::memo::Miss;

/// A counted signal of `review.signal.list`.
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "SignalView")]
pub struct SignalView {
    pub code: String,
    pub label: String,
    /// What to do about it («Виплатити зарплату»): the line of the list «Що зробити».
    pub task: String,
    /// How many. `0` means nothing is waiting, and the client shows no tile.
    pub count: u32,
    /// The amount of what is counted.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<String>")]
    pub amount: Option<Amount>,
    /// The currency of `amount` when it is not hryvnias.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub currency: Option<String>,
    /// The oldest (debts, overdue deadlines) or the nearest (deadlines) date.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub date: Option<NaiveDate>,
    /// How many of them are overdue.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub overdue: Option<u32>,
    /// The explanation in words.
    pub text: String,
    /// `ERROR`: overdue; `WARNING`: within the horizon; `INFO`: the ordinary work of the area.
    pub severity: Severity,
    /// The screen it leads to (the filtered journal, the report, the processor).
    #[schemars(with = "crate::usecase::refs::Target")]
    pub target: Value,
    /// `/#/open?t=…` of `target`, after the address of the server.
    pub link: String,
    pub cost: SignalCost,
    /// The moment it was counted (UTC).
    pub checked_at: String,
}

/// A signal that could not be counted because of a program error; the others are still returned.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[schemars(rename = "SignalFailed")]
pub struct SignalFailed {
    pub code: String,
    pub label: String,
    /// What happened and what to do, for the user.
    pub reason: String,
}

/// The message for a signal that was not counted.
pub(crate) const NOT_COUNTED: &str = "Не вдалося порахувати через помилку програми: решта блоку на місці. Повідомте про проблему (Ctrl+Shift+B)";

/// The result of a run of the signals.
#[derive(Debug, Default)]
pub(crate) struct Counted {
    pub signals: Vec<SignalView>,
    pub failed: Vec<SignalFailed>,
}

/// Counts the signals `entries` (already filtered for the caller and the section) for `scope`.
pub(crate) fn run_signals(
    read: &ReadCtx<'_>,
    caller: &Caller<'_>,
    scope: &SignalScope,
    entries: &[&SignalEntry],
) -> Result<Counted> {
    let mut out = Counted::default();
    // The versions of the norms read once for the whole call: the signals only read.
    let _norms = crate::platform::ledger::norms::NormMemo::enter(read.conn());
    // What several signals of the call compute from the same data (the absences of the staff of
    // «Кадри») is computed once per call, since a review only reads (`memo`).
    let _memo = crate::platform::document::posting::memo::CallMemo::enter(read);
    let rctx = ReviewCtx::new(*read)?;
    for e in entries {
        let meta = &e.meta;
        let counted = catch_unwind(AssertUnwindSafe(|| {
            count_one(read, &rctx, caller, scope, e)
        }));
        let value = match counted {
            Ok(Ok(v)) => v,
            Ok(Err(err)) => {
                // The first phase of a read that must compute: the call runs again.
                if !crate::platform::verdict::escalation::escalated() {
                    tracing::error!(signal = %meta.code, "сигнал не пораховано: {err}");
                }
                None
            }
            Err(_) => {
                tracing::error!(signal = %meta.code, "сигнал не пораховано: паніка");
                None
            }
        };
        match value {
            Some(v) => out.signals.push(SignalView {
                code: meta.code.clone(),
                label: meta.label.clone(),
                task: meta.task.clone(),
                count: v.count,
                amount: v.amount,
                currency: v.currency,
                date: v.date,
                overdue: v.overdue,
                text: v.text,
                severity: v.severity,
                link: link::link(&v.target),
                target: v.target.to_json(),
                cost: meta.cost,
                checked_at: crate::ctx::now_ts(),
            }),
            None => out.failed.push(SignalFailed {
                code: meta.code.clone(),
                label: meta.label.clone(),
                reason: NOT_COUNTED.to_string(),
            }),
        }
    }
    Ok(out)
}

/// The value of one signal, or `None` if it was not counted (a source of deadlines failed).
fn count_one(
    read: &ReadCtx<'_>,
    rctx: &ReviewCtx<'_>,
    caller: &Caller<'_>,
    scope: &SignalScope,
    e: &SignalEntry,
) -> Result<Option<SignalValue>> {
    let meta = &e.meta;
    match &e.counter {
        // A heavy signal reads ready: its value is a remembered read (Memo).
        Counter::Source(_) if meta.cost == SignalCost::Heavy => {
            super::kept::signal(read, e, scope).map(Some)
        }
        Counter::Source(source) => {
            rctx.running(&meta.owner);
            read_only(read, &meta.code, || {
                crate::platform::acting::as_system(|| source.count(rctx, scope))
            })
            .map(Some)
        }
        Counter::Deadlines {
            source,
            target,
            filter,
        } => {
            // The source's deadlines are a remembered read: a light group, counted on the refresh
            // after a write, computes them immediately, and a heavy one turns the call into a
            // computation.
            let miss = match meta.cost {
                SignalCost::Light => Miss::Compute,
                SignalCost::Heavy => Miss::Escalate,
            };
            deadlines(read, caller, scope, source, target, *filter, miss)
        }
        Counter::Unposted => read_only(read, &meta.code, || unposted(read, scope)).map(Some),
    }
}

/// Counts the signal `e` of a module's source once for `scope` on behalf of «Система», in its own
/// review context (the unit of `super::kept::SIGNAL`).
pub(crate) fn count_source(
    read: &ReadCtx<'_>,
    e: &SignalEntry,
    scope: &SignalScope,
) -> Result<SignalValue> {
    let Counter::Source(source) = &e.counter else {
        return Err(Error::internal(format!(
            "показник «{}» не рахує джерело модуля",
            e.meta.code
        )));
    };
    let rctx = super::kept::review_ctx(read)?;
    rctx.running(&e.meta.owner);
    read_only(read, &e.meta.code, || {
        crate::platform::acting::as_system(|| source.count(&rctx, scope))
    })
}

/// Counts a group of deadlines of the source `source`: the lines the panel shows today.
fn deadlines(
    read: &ReadCtx<'_>,
    caller: &Caller<'_>,
    scope: &SignalScope,
    source: &str,
    target: &Target,
    filter: Option<DeadlineFilter>,
    miss: Miss,
) -> Result<Option<SignalValue>> {
    let to = super::kept::horizon_end(scope.today, scope.horizon_days)?;
    let mut failed: Vec<NotDone> = Vec::new();
    let lines = run_deadlines_of(
        read,
        caller,
        &scope.org,
        to,
        scope.horizon_days,
        &mut failed,
        Some(source),
        miss,
    )?;
    if !failed.is_empty() {
        return Ok(None);
    }
    let lines: Vec<_> = lines
        .into_iter()
        .filter(|d| filter.is_none_or(|f| f(d)))
        .collect();
    let count = saturated(lines.len());
    let overdue = saturated(
        lines
            .iter()
            .filter(|d| d.status() == DeadlineStatus::Overdue)
            .count(),
    );
    let date = lines.iter().map(|d| d.due()).min();
    let amounts: Vec<Amount> = lines.iter().filter_map(|d| d.amount).collect();
    let amount = (!amounts.is_empty()).then(|| amounts.iter().copied().sum::<Amount>());
    // The tone of the most urgent line; with no lines, that of the ordinary work of the area
    // (`Info`).
    let severity = lines
        .iter()
        .map(|d| d.severity())
        .fold(Severity::Info, std::cmp::max);
    let mut parts: Vec<String> = Vec::new();
    if let Some(d) = date {
        let d = kernel::format_date_ua(d);
        if overdue > 0 {
            parts.push(format!("прострочено — {overdue}, найдавніший строк — {d}"));
        } else {
            parts.push(format!("найближчий строк — {d}"));
        }
    }
    if let Some(a) = amount {
        parts.push(format!(
            "на суму {} грн",
            kernel::format_amount_exact_ua(a.decimal())
        ));
    }
    let mut value = SignalValue::new(
        count,
        capitalized(&parts.join("; ")),
        severity,
        target.clone(),
    );
    value.amount = amount;
    value.date = date;
    value.overdue = (count > 0).then_some(overdue);
    Ok(Some(value))
}

/// A count in the type the response uses.
fn saturated(n: usize) -> u32 {
    // saturate: nobody reads a count above 4 294 967 295 lines of one signal
    u32::try_from(n).unwrap_or(u32::MAX)
}

/// The first letter small, unless the first word is an abbreviation (its second letter is a
/// capital too: «ПН», «ПДВ»).
fn lowercased(s: &str) -> String {
    let mut chars = s.chars();
    match (chars.next(), s.chars().nth(1)) {
        (Some(c), Some(second)) if second.is_uppercase() => {
            std::iter::once(c).chain(chars).collect()
        }
        (Some(c), _) => c.to_lowercase().chain(chars).collect(),
        (None, _) => String::new(),
    }
}

/// The first letter in capitals.
fn capitalized(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(c) => c.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// Counts the core signal «Непроведені документи»: documents of the section's types in the caller's
/// menu (`scope.types`) that are not posted, have no deletion mark and are dated in the working
/// period. Runs one query per type on the index
/// `pri_core_documents__ix_type (type, org_id, date, seq)`.
fn unposted(read: &ReadCtx<'_>, scope: &SignalScope) -> Result<SignalValue> {
    let mut stmt = read.conn().prepare_cached(
        "SELECT COUNT(*) FROM pri_core_documents
          WHERE type = ?1 AND org_id = ?2 AND date >= ?3 AND date <= ?4
            AND status = ?5 AND deletion_mark = 0",
    )?;
    let (from, to) = (scope.from.to_string(), scope.to.to_string());
    let mut by_type: Vec<(&str, u32)> = Vec::new();
    for t in &scope.types {
        let n: i64 = stmt.query_row(
            rusqlite::params![t, scope.org, from, to, crate::DocStatus::Draft.sql()],
            |r| r.get(0),
        )?;
        if n > 0 {
            let n = usize::try_from(n).map_err(|e| Error::internal(e.to_string()))?;
            by_type.push((t.as_str(), saturated(n)));
        }
    }
    let count: u32 = by_type.iter().map(|(_, n)| *n).sum();
    let app = read.app();
    // One sentence: every type after the first starts in lower case («Ручні операції — 1, введення
    // залишків — 1»), and an abbreviation stays as it is («ПН»).
    let text = by_type
        .iter()
        .enumerate()
        .map(|(i, (t, n))| {
            let label = app
                .document_meta(t)
                .map_or_else(|| (*t).to_string(), |m| m.label_plural.clone());
            let label = if i == 0 { label } else { lowercased(&label) };
            format!("{label} — {n}")
        })
        .collect::<Vec<_>>()
        .join(", ");
    // With one type, open its journal; otherwise open the section journal (the whole journal when
    // the sections are counted together) limited to the types that
    // get posted (an invoice stays a draft forever), so that it shows only the documents counted
    // here.
    let (doc_type, section, postable) = match by_type.as_slice() {
        [(t, _)] => (Some((*t).to_string()), None, None),
        _ => (None, scope.section.clone(), Some(true)),
    };
    let target = Target::DocumentJournal {
        doc_type,
        section,
        status: Some(JournalStatus::Draft),
        from: Some(scope.from),
        to: Some(scope.to),
        postable,
        include_deleted: Some(false),
    };
    Ok(SignalValue::new(count, text, Severity::Info, target))
}

#[cfg(test)]
mod tests {
    use super::lowercased;

    /// A label after a comma starts in lower case; an abbreviation stays as it is.
    #[test]
    fn a_label_after_the_first_is_small() {
        assert_eq!(lowercased("Введення залишків"), "введення залишків");
        assert_eq!(lowercased("ПН і РК"), "ПН і РК");
        assert_eq!(lowercased(""), "");
    }
}
