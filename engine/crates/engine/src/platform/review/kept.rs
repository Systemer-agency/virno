//! What the review remembers from a run (`platform::verdict::memo`): the deadlines of a source, the
//! remarks of a light review and the value of a heavy signal. They are computed on behalf of
//! «Система», kept in full and filtered for the caller on reading (`sees_deadline`, `sees_remark`).
//! The API JSON leaves out what the core keeps for itself (the rights needed to see a deadline or a
//! remark, the facts of its essence); the stored form keeps them alongside, so a value read back
//! equals the computed one.

use chrono::NaiveDate;
use kernel::Id;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::ctx::{ReviewCtx, ReviewScope};
use super::deadline::Deadline;
use super::registry::{DeadlineEntry, Entry, ReviewRegistry};
use super::remark::Remark;
use super::signal::{Counter, SignalScope, SignalValue};
use crate::ctx::ReadCtx;
use crate::error::{Error, Result};
use crate::platform::access::PermCode;
use crate::platform::verdict::memo::{self, MemoKind, Miss, Unit};

/// The kind for the deadlines of a source (`slot`: the source and the horizon; `args`: the business
/// date and the last day of the horizon).
pub(crate) const DEADLINES: &str = "review.deadlines";
/// The kind for the remarks of a light review (`slot`: the review and the period; `args`: the
/// business date).
pub(crate) const CHECK: &str = "review.check";
/// The kind for the value of a section signal (`slot`: the signal, the section, the working period,
/// the horizon, the types of the section's journals that the caller reads; `args`: the business
/// date).
pub(crate) const SIGNAL: &str = "review.signal";

/// The core's kinds.
pub(crate) fn memo_kinds() -> Vec<MemoKind> {
    vec![
        MemoKind {
            code: DEADLINES,
            recompute: recompute_deadlines,
        },
        MemoKind {
            code: CHECK,
            recompute: recompute_check,
        },
        MemoKind {
            code: SIGNAL,
            recompute: recompute_signal,
        },
    ]
}

fn rights(r: &[PermCode]) -> Vec<String> {
    r.iter().map(|p| p.as_str().to_string()).collect()
}

fn rights_of(r: Vec<String>) -> Result<Vec<PermCode>> {
    r.iter().map(|p| PermCode::parse(p)).collect()
}

/// A deadline as stored: its JSON with what the API leaves out.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct KeptDeadline(pub Deadline);

#[derive(Serialize)]
struct DeadlineOut<'a> {
    #[serde(flatten)]
    deadline: &'a Deadline,
    requires: Vec<String>,
    pending: bool,
}

#[derive(Deserialize)]
struct DeadlineIn {
    #[serde(flatten)]
    deadline: Deadline,
    requires: Vec<String>,
    pending: bool,
}

impl Serialize for KeptDeadline {
    fn serialize<S: serde::Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        DeadlineOut {
            deadline: &self.0,
            requires: rights(&self.0.requires),
            pending: self.0.pending,
        }
        .serialize(s)
    }
}

impl<'de> Deserialize<'de> for KeptDeadline {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        let i = DeadlineIn::deserialize(d)?;
        let mut deadline = i.deadline;
        deadline.requires = rights_of(i.requires).map_err(serde::de::Error::custom)?;
        deadline.pending = i.pending;
        Ok(KeptDeadline(deadline))
    }
}

/// A remark as stored: its JSON with what the API leaves out.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct KeptRemark(pub Remark);

#[derive(Serialize)]
struct RemarkOut<'a> {
    #[serde(flatten)]
    remark: &'a Remark,
    requires: Vec<String>,
    essence: &'a Option<Value>,
    adapted: bool,
}

#[derive(Deserialize)]
struct RemarkIn {
    #[serde(flatten)]
    remark: Remark,
    requires: Vec<String>,
    essence: Option<Value>,
    adapted: bool,
}

impl Serialize for KeptRemark {
    fn serialize<S: serde::Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        RemarkOut {
            remark: &self.0,
            requires: rights(&self.0.requires),
            essence: &self.0.essence,
            adapted: self.0.adapted,
        }
        .serialize(s)
    }
}

impl<'de> Deserialize<'de> for KeptRemark {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        let i = RemarkIn::deserialize(d)?;
        let mut remark = i.remark;
        remark.requires = rights_of(i.requires).map_err(serde::de::Error::custom)?;
        remark.essence = i.essence;
        remark.adapted = i.adapted;
        Ok(KeptRemark(remark))
    }
}

/// What a deadline source gives an organization on a business date: nothing if it does not apply
/// (its module, the switch of the law), or its deadlines finished by the core, before filtering by
/// caller and horizon.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "SCREAMING_SNAKE_CASE")]
pub(crate) enum SourceDeadlines {
    Skipped,
    Lines { deadlines: Vec<KeptDeadline> },
}

/// What a light review gives an organization for a period on a business date: why it does not
/// apply, or its remarks finished by the core, before filtering by caller.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "SCREAMING_SNAKE_CASE")]
pub(crate) enum CheckRemarks {
    NotApplicable { reason: String },
    Ran { remarks: Vec<KeptRemark> },
}

/// The unit for the deadlines of the source `code` of `org` on `today` up to `to` (a horizon of
/// `horizon` days).
pub(crate) fn deadlines_unit(
    org: &Id,
    code: &str,
    today: NaiveDate,
    to: NaiveDate,
    horizon: i64,
) -> Unit {
    Unit::new(
        *org,
        DEADLINES,
        json!({"source": code, "horizon": horizon}),
        json!({"today": today, "to": to}),
    )
}

/// The deadlines of the source `entry` of `org` on `today` up to `to`: the stored ones while they
/// are still valid, otherwise the source runs now ([`super::run::source_deadlines`]).
pub(crate) fn deadlines(
    read: &ReadCtx<'_>,
    entry: &DeadlineEntry,
    org: &Id,
    today: NaiveDate,
    to: NaiveDate,
    horizon: i64,
    miss: Miss,
) -> Result<SourceDeadlines> {
    memo::remembered(
        read,
        &deadlines_unit(org, &entry.meta.code, today, to, horizon),
        miss,
        |r| super::run::source_deadlines(r, entry, org, today, to, horizon),
    )
}

fn recompute_deadlines(
    read: &ReadCtx<'_>,
    org: &Id,
    slot: &Value,
) -> Result<Option<(Value, Value)>> {
    let (Some(code), Some(horizon)) = (slot["source"].as_str(), slot["horizon"].as_i64()) else {
        return Ok(None);
    };
    let registry = ReviewRegistry::of(read.app());
    let Some(entry) = registry.deadlines.iter().find(|e| e.meta.code == code) else {
        return Ok(None);
    };
    let today = read.today();
    let to = horizon_end(today, horizon)?;
    let unit = deadlines_unit(org, code, today, to, horizon);
    let value = super::run::source_deadlines(read, entry, org, today, to, horizon)?;
    Ok(Some((unit.args, memo::json_of(&value)?)))
}

/// The last day of the panel's horizon.
pub(crate) fn horizon_end(today: NaiveDate, horizon: i64) -> Result<NaiveDate> {
    today
        .checked_add_signed(chrono::Duration::days(horizon))
        .ok_or_else(|| Error::internal("горизонт панелі поза календарем"))
}

/// The unit of the light review `code` for `scope`.
pub(crate) fn check_unit(code: &str, scope: &ReviewScope) -> Unit {
    Unit::new(
        scope.org,
        CHECK,
        json!({"check": code, "from": scope.from, "to": scope.to}),
        json!({"today": scope.today}),
    )
}

/// The remarks of the light review `entry` for `scope`: the stored ones while they are still valid,
/// otherwise the review runs now ([`super::run::check_remarks`]).
pub(crate) fn check(
    read: &ReadCtx<'_>,
    entry: &Entry,
    scope: &ReviewScope,
) -> Result<CheckRemarks> {
    memo::remembered(
        read,
        &check_unit(&entry.meta.code, scope),
        Miss::Escalate,
        |r| super::run::check_remarks(r, entry, scope),
    )
}

fn recompute_check(read: &ReadCtx<'_>, org: &Id, slot: &Value) -> Result<Option<(Value, Value)>> {
    let (Some(code), Some(from), Some(to)) = (
        slot["check"].as_str(),
        slot["from"]
            .as_str()
            // saturate(own_value): the program wrote this memo slot itself; a slot of another shape
            // (from another build) is not a slot of this check, so it is recomputed, not read as a
            // default
            .and_then(|d| d.parse::<NaiveDate>().ok()),
        slot["to"]
            .as_str()
            // saturate(own_value): the program wrote this memo slot itself; a slot of another shape
            // (from another build) is not a slot of this check, so it is recomputed, not read as a
            // default
            .and_then(|d| d.parse::<NaiveDate>().ok()),
    ) else {
        return Ok(None);
    };
    let Some(entry) = ReviewRegistry::of(read.app()).get(code) else {
        return Ok(None);
    };
    let scope = ReviewScope {
        org: *org,
        from,
        to,
        today: read.today(),
    };
    let value = super::run::check_remarks(read, entry, &scope)?;
    Ok(Some((
        check_unit(code, &scope).args,
        memo::json_of(&value)?,
    )))
}

/// The unit of the signal `code` for `scope`.
pub(crate) fn signal_unit(code: &str, scope: &SignalScope) -> Unit {
    Unit::new(
        scope.org,
        SIGNAL,
        json!({
            "signal": code,
            "section": scope.section,
            "from": scope.from,
            "to": scope.to,
            "horizon": scope.horizon_days,
            "types": scope.types,
        }),
        json!({"today": scope.today}),
    )
}

/// The signal value of the module source `code` for `scope`: the stored one while it is still
/// valid, otherwise counted now ([`super::signal_run::count_source`]).
pub(crate) fn signal(
    read: &ReadCtx<'_>,
    entry: &super::signal::SignalEntry,
    scope: &SignalScope,
) -> Result<SignalValue> {
    memo::remembered(
        read,
        &signal_unit(&entry.meta.code, scope),
        Miss::Escalate,
        |r| super::signal_run::count_source(r, entry, scope),
    )
}

fn recompute_signal(read: &ReadCtx<'_>, org: &Id, slot: &Value) -> Result<Option<(Value, Value)>> {
    // saturate(own_value): the program wrote this memo slot itself; a slot of another shape (from
    // another build) is not a slot of this check, so it is recomputed, not read as a default
    let date = |k: &str| slot[k].as_str().and_then(|d| d.parse::<NaiveDate>().ok());
    let (Some(code), Some(section), Some(from), Some(to), Some(horizon), Some(types)) = (
        slot["signal"].as_str(),
        slot["section"].as_str(),
        date("from"),
        date("to"),
        slot["horizon"].as_i64(),
        slot["types"].as_array(),
    ) else {
        return Ok(None);
    };
    let registry = ReviewRegistry::of(read.app());
    let Some(entry) = registry
        .signals
        .iter()
        .find(|e| e.meta.code == code && matches!(e.counter, Counter::Source(_)))
    else {
        return Ok(None);
    };
    let scope = SignalScope {
        org: *org,
        section: Some(section.to_string()),
        from,
        to,
        today: read.today(),
        horizon_days: horizon,
        types: types
            .iter()
            .filter_map(|t| t.as_str().map(str::to_string))
            .collect(),
        // A stored value is counted on behalf of «Система» (one that asked about its caller is not
        // stored, `memo::personal`).
        caller: read.app().system_view().clone(),
    };
    let value = super::signal_run::count_source(read, entry, &scope)?;
    Ok(Some((
        signal_unit(code, &scope).args,
        memo::json_of(&value)?,
    )))
}

/// A new review context for computing one unit. Its memos belong to the unit, so a value that
/// another unit read is not among the classes this one read.
pub(crate) fn review_ctx<'a>(read: &ReadCtx<'a>) -> Result<ReviewCtx<'a>> {
    ReviewCtx::new(*read)
}
