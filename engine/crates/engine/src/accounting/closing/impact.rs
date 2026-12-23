//! The impact report of a re-closing (`closing.impact.start`): what changes in the trial balance
//! and in the figures that modules keep with a closed month (`ClosingSnapshots`, [`super::hooks`]:
//! the VAT declaration, key `vat`) when closed months are re-closed after a backdated change, shown
//! before the accountant reopens anything.
//!
//! * The range runs from the first closed month whose inputs changed (`needs_reclose`), or from the
//!   month the caller gives, to the last closed month.
//! * Each month says why it needs a re-closing ([`ReclosingReason`]): every norm it used whose
//!   value changed on a date it read it on (the norm, the day, both values, where the value now
//!   comes from and the dates read: «Змінилося значення норми „Мінімальна заробітна плата
//!   (місячна)“ з 01.03.2026: було 8647,00, стало 9000,00. Джерело — версія бухгалтера. Розрахунки
//!   місяця брали цю норму на 31.03.2026.»), and any change of its other inputs.
//! * Each month of the range is re-closed in order inside a dry run that is always rolled back, so
//!   each month sees the re-closed earlier months, as in a real re-closing. A month is one part of
//!   a computation ([`month`]): the dry runs of the earlier months are carried into it as a SQLite
//!   changeset ([`crate::platform::carry`]), which gives the same result as one dry run of the
//!   whole range ([`impact_in_one_pass`], the reference for the tests).
//! * For each month the report compares:
//!   - the movements of each closing step, stored vs recomputed, aggregated by `(Дт, Кт)`;
//!   - the trial balance by leaf account (month turnovers and closing balance) and the figures of
//!     the modules (the main lines of the month's VAT declaration), each under its key and compared
//!     by its module.
//!
//!   The baseline for the trial balance and the figures is the snapshot taken when the month was
//!   closed (`closing`), so the report also shows the backdated change itself and whether the filed
//!   VAT declaration needs an amendment. Months closed before snapshots existed are compared with
//!   the current state before the re-closing (`current`), which shows the effect of the re-closing
//!   alone.

use std::collections::{BTreeMap, BTreeSet};

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use super::fingerprint::{ChangedInput, RecloseCause, Staleness};
use super::hooks::ClosingHooks;
use super::orchestrator::{
    MonthStatus, PeriodRow, ensure_org, failure_text, load_rows, run_month, stalenesses_of,
};
use crate::accounting::format::period_title;
use crate::platform::carry::Carried;
use crate::prelude::*;

/// Trial balance figures of a leaf account for a month.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "ClosingTbFigures")]
pub struct TbFigures {
    pub turn_dr: Amount,
    pub turn_cr: Amount,
    /// Closing balance, debit − credit.
    pub balance: Amount,
}

impl TbFigures {
    fn minus(self, other: TbFigures) -> TbFigures {
        TbFigures {
            turn_dr: self.turn_dr - other.turn_dr,
            turn_cr: self.turn_cr - other.turn_cr,
            balance: self.balance - other.balance,
        }
    }
}

/// A month's figures as of its closing.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "ClosingMonthSnapshot")]
pub struct MonthSnapshot {
    pub trial_balance: BTreeMap<String, TbFigures>,
    /// Module figures, keyed by their `ClosingSnapshot` (`vat`: the month's VAT declaration; `null`
    /// if the organization files none).
    #[serde(flatten)]
    pub parts: BTreeMap<String, Value>,
}

/// A month's trial balance by entry account, built from the monthly totals plus the transaction's
/// rows (`ReadCtx::month_figures`, `ledger::folds`). It gives the same figures as summing the
/// entries, without reading the whole ledger (used by a closing and its dry run).
fn trial_balance(
    ctx: &mut WriteCtx<'_>,
    org: &Id,
    period: Period,
) -> Result<BTreeMap<String, TbFigures>> {
    Ok(ctx
        .month_figures(org, period)?
        .into_iter()
        .map(|(account, f)| {
            (
                account,
                TbFigures {
                    turn_dr: f.turn_dr,
                    turn_cr: f.turn_cr,
                    balance: f.balance,
                },
            )
        })
        .collect())
}

/// Takes a closed month's figures for its snapshot: the trial balance and the figures of each
/// contribution to `ClosingSnapshots`, in contribution order.
pub fn take_snapshot(ctx: &mut WriteCtx<'_>, org: &Id, period: Period) -> Result<MonthSnapshot> {
    snapshot_given(ctx, org, period, None)
}

/// [`take_snapshot`] for a month re-closed in the dry run of the impact report: each module takes
/// its figures again, given the baseline figures ([`super::hooks::ClosingSnapshot::retake`]).
fn retake_snapshot(
    ctx: &mut WriteCtx<'_>,
    org: &Id,
    period: Period,
    baseline: &MonthSnapshot,
) -> Result<MonthSnapshot> {
    snapshot_given(ctx, org, period, Some(baseline))
}

/// A month's snapshot: taken fresh, or retaken against the `baseline` of a dry run.
fn snapshot_given(
    ctx: &mut WriteCtx<'_>,
    org: &Id,
    period: Period,
    baseline: Option<&MonthSnapshot>,
) -> Result<MonthSnapshot> {
    let mut parts = BTreeMap::new();
    let hooks = ClosingHooks::snapshots(ctx.app()).to_vec();
    for hook in hooks {
        let code = hook.item().code();
        let read = ctx.read();
        let figures = match baseline {
            Some(b) => hook.item().retake(&read, org, period, present(b, code))?,
            None => hook.item().take(&read, org, period)?,
        };
        // A module with no figures for the month gets `null`, as in the stored snapshot.
        // saturate: a step without figures has none to show (null in the JSON)
        parts.insert(code.to_string(), figures.unwrap_or(Value::Null));
    }
    Ok(MonthSnapshot {
        trial_balance: trial_balance(ctx, org, period)?,
        parts,
    })
}

/// Baseline of the comparison.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
#[schemars(rename = "ClosingBaseline")]
pub enum Baseline {
    /// Figures recorded when the month was closed.
    Closing,
    /// Figures before the re-closing (the month was closed before snapshots existed).
    Current,
}

/// What a reason of a re-closing names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
#[schemars(rename = "ClosingReasonKind")]
pub enum ReasonKind {
    /// A version of a norm of the legislation the month used changed, was added or removed.
    Norm,
    /// A named input of the month changed after it was closed: a document, an exchange rate, the
    /// accounting policy or an organization card field; `cause` says what changed, who changed it
    /// and when.
    Input,
    /// A release changed the version of a closing step the month was closed by (`cause`).
    Step,
    /// The inputs of the month changed and the journal of changes names none of them (a table of
    /// a module, a write outside the program).
    Inputs,
    /// Only the month's analytics changed: the regulated figures and approved statements remain
    /// valid.
    AnalyticsOnly,
}

/// Why a closed month needs a re-closing: a norm it used changed (a norm it did not use changes
/// nothing), or its other inputs did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "ClosingReason")]
pub struct ReclosingReason {
    pub kind: ReasonKind,
    /// The code of the norm (`NORM`).
    pub norm: Option<String>,
    /// The «Діє з» date of the norm version that was changed, added or removed (`NORM`).
    pub from: Option<NaiveDate>,
    /// That version's value when the month was closed (`null` if there was none).
    pub before: Option<String>,
    /// Its current value (`null` if there is none now).
    pub after: Option<String>,
    /// The reason for the accountant.
    pub text: String,
    /// Who changed it, if the change journal records it (`INPUT`).
    pub by: Option<String>,
    /// When it changed (UTC), if the change journal records it (`INPUT`).
    pub at: Option<String>,
    /// The cause as data (`INPUT`, `STEP`, `INPUTS`; `null` for `NORM`, which has its own fields).
    pub cause: Option<super::fingerprint::RecloseCause>,
}

/// Builds the reasons for re-closing the closed month `period` of `org` (closed at `closed_at`)
/// from what changed in its inputs. For the accountant, a changed norm is named with the day it
/// changed from, both values, where the value now comes from (a release or the accountant's
/// version, with its act and article) and the dates the month read it on: «яка норма, з якого дня,
/// чому». The other causes say what, who and when ([`super::causes`]).
pub fn reasons(
    ctx: &ReadCtx<'_>,
    org: &Id,
    period: Period,
    closed_at: &str,
    stale: &Staleness,
    sections: Option<&str>,
) -> Result<Vec<ReclosingReason>> {
    let mut out = Vec::new();
    for c in &stale.norms {
        // A code that no module declares any more (its module left the application) is shown as is.
        let label = match ctx.app().norm_def(&c.code) {
            Some(def) => def.label,
            None => c.code.as_str(),
        };
        let date = kernel::format_date_ua(c.from);
        let mut text = match (
            c.before.as_deref().map(shown),
            c.after.as_deref().map(shown),
        ) {
            (Some(Some(b)), Some(Some(a))) => {
                format!("Змінилося значення норми «{label}» з {date}: було {b}, стало {a}.")
            }
            (Some(_), Some(_)) => format!("Змінилося значення норми «{label}» з {date}."),
            (None, Some(Some(a))) => {
                format!("Норма «{label}» має значення з {date}, якого не було: {a}.")
            }
            (None, _) => format!("Норма «{label}» має значення з {date}, якого не було."),
            (Some(Some(b)), None) => {
                format!("Норма «{label}» з {date} більше не має значення (було {b}).")
            }
            (Some(None), None) => format!("Норма «{label}» з {date} більше не має значення."),
        };
        // The current source of the value is the version in force on that day (the collector does
        // not count this as a read: `norm_version_rows` records nothing).
        let now = crate::platform::ledger::norms::in_force_on(
            &ctx.norm_version_rows(Some(&c.code))?,
            c.from,
        );
        if let (Some(v), Some(_)) = (now, &c.after) {
            let who = match v.origin {
                crate::platform::ledger::norms::Origin::Builtin => "оновлення програми",
                crate::platform::ledger::norms::Origin::User => "версія бухгалтера",
            };
            let basis: Vec<&str> = [v.act.trim(), v.legal_ref.trim()]
                .into_iter()
                .filter(|s| !s.is_empty())
                .collect();
            if basis.is_empty() {
                text.push_str(&format!(" Джерело — {who}."));
            } else {
                text.push_str(&format!(" Джерело — {who}: {}.", basis.join(", ")));
            }
        }
        if let Some(span) = c.read {
            if span.from == span.to {
                text.push_str(&format!(
                    " Розрахунки місяця брали цю норму на {}.",
                    kernel::format_date_ua(span.from)
                ));
            } else {
                text.push_str(&format!(
                    " Розрахунки місяця брали цю норму на дати з {} по {}.",
                    kernel::format_date_ua(span.from),
                    kernel::format_date_ua(span.to)
                ));
            }
        }
        out.push(ReclosingReason {
            kind: ReasonKind::Norm,
            norm: Some(c.code.clone()),
            from: Some(c.from),
            before: c.before.clone(),
            after: c.after.clone(),
            text,
            by: None,
            at: None,
            cause: None,
        });
    }
    for cause in super::causes::causes(ctx, org, period, closed_at, stale, sections)? {
        let (kind, by, at) = match &cause {
            // Named above, with the source of the value and the dates read.
            RecloseCause::NormChanged { .. } => continue,
            RecloseCause::StepVersion { .. } => (ReasonKind::Step, None, None),
            RecloseCause::AnalyticsOnly => (ReasonKind::AnalyticsOnly, None, None),
            RecloseCause::InputChanged {
                input: ChangedInput::Unattributed,
                ..
            } => (ReasonKind::Inputs, None, None),
            RecloseCause::InputChanged { by, at, .. } => {
                (ReasonKind::Input, by.clone(), at.clone())
            }
        };
        out.push(ReclosingReason {
            kind,
            norm: None,
            from: None,
            before: None,
            after: None,
            text: super::causes::cause_text(&cause),
            by,
            at,
            cause: Some(cause),
        });
    }
    Ok(out)
}

/// A norm value as the reason shows it: a number or a short code. A list or a long text is not
/// shown (`None`); the reason only says that it changed.
fn shown(value: &str) -> Option<String> {
    let v = value.trim();
    if v.starts_with('[') || v.starts_with('{') || v.chars().count() > 40 {
        return None;
    }
    // A decimal with the comma of the Ukrainian notation (`8647,00`, `0,18`).
    Some(match crate::platform::ledger::norms::parse_decimal(v) {
        Some(_) => v.replace('.', ","),
        None => v.to_string(),
    })
}

/// Change of a closing entry `(Дт, Кт)` of a step.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "ClosingEntryChange")]
pub struct EntryChange {
    pub dr: String,
    #[serde(rename = "dr$")]
    pub dr_name: String,
    pub cr: String,
    #[serde(rename = "cr$")]
    pub cr_name: String,
    pub before: Amount,
    pub after: Amount,
    pub delta: Amount,
}

/// Changes to a closing step's movements.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "ClosingStepImpact")]
pub struct StepImpact {
    pub code: String,
    pub label: String,
    pub changes: Vec<EntryChange>,
}

/// Change of a trial balance line.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "ClosingTbChange")]
pub struct TbChange {
    pub account: String,
    #[serde(rename = "account$")]
    pub account_name: String,
    pub before: TbFigures,
    pub after: TbFigures,
    pub delta: TbFigures,
}

/// Impact on one month.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "ClosingMonthImpact")]
pub struct MonthImpact {
    pub period: Period,
    pub label: String,
    /// The month's current status (before the re-closing).
    pub status: MonthStatus,
    /// Why the month needs a re-closing (empty when it is current): used norms whose versions
    /// changed, and any change of its other inputs.
    pub reasons: Vec<ReclosingReason>,
    pub baseline: Baseline,
    /// The re-closing of the month would fail; the following months are not computed.
    pub failed: bool,
    pub error: Option<String>,
    /// Error diagnostics of the failing steps (read back only by the core: the cursor of
    /// `closing.impact.start` it keeps between the parts).
    #[serde(deserialize_with = "crate::platform::closing::kept_diagnostics")]
    pub diagnostics: Vec<Diagnostic>,
    pub steps: Vec<StepImpact>,
    pub trial_balance: Vec<TbChange>,
    /// Changes to the module figures, keyed by their `ClosingSnapshot` (`vat`: the changed lines of
    /// the VAT declaration; `null` if there is nothing to compare).
    #[serde(flatten)]
    pub parts: BTreeMap<String, Value>,
    /// Nothing changes in this month.
    pub unchanged: bool,
}

/// Result of `closing.impact.start`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "ClosingImpact")]
pub struct ImpactReport {
    pub org: Id,
    /// First and last month of the range; `None` when no closed month needs a re-closing.
    pub from: Option<Period>,
    pub to: Option<Period>,
    /// No closed month needs a re-closing (and no month was requested).
    pub up_to_date: bool,
    pub months: Vec<MonthImpact>,
}

type EntryKey = (String, String);

/// Closing movements of a month by step and `(Дт, Кт)`.
fn stored_entries(
    ctx: &ReadCtx<'_>,
    row: &PeriodRow,
) -> Result<BTreeMap<String, BTreeMap<EntryKey, Amount>>> {
    let mut out: BTreeMap<String, BTreeMap<EntryKey, Amount>> = BTreeMap::new();
    let Some(doc) = row.doc_id else {
        return Ok(out);
    };
    for e in ctx.recorder_entries(&doc)? {
        *out.entry(e.source.into())
            .or_default()
            .entry((e.entry.dr.to_string(), e.entry.cr.to_string()))
            .or_default() += e.entry.amount;
    }
    Ok(out)
}

struct Before {
    row: PeriodRow,
    status: MonthStatus,
    reasons: Vec<ReclosingReason>,
    entries: BTreeMap<String, BTreeMap<EntryKey, Amount>>,
    baseline: Baseline,
    snapshot: MonthSnapshot,
}

struct After {
    failed: Option<(String, Vec<Diagnostic>)>,
    labels: BTreeMap<String, String>,
    entries: BTreeMap<String, BTreeMap<EntryKey, Amount>>,
    snapshot: MonthSnapshot,
}

/// A module's figures in a snapshot (`None` if absent or `null`).
fn present<'s>(snapshot: &'s MonthSnapshot, code: &str) -> Option<&'s Value> {
    snapshot.parts.get(code).filter(|v| !v.is_null())
}

fn compare(ctx: &ReadCtx<'_>, before: Before, after: After) -> Result<MonthImpact> {
    let chart = ctx.chart()?;
    // saturate: an account the chart has not is named by its code alone
    let name = |code: &str| chart.get(code).map(|a| a.name.clone()).unwrap_or_default();
    let period = before.row.period;
    let mut month = MonthImpact {
        period,
        label: period_title(period),
        status: before.status,
        reasons: before.reasons,
        baseline: before.baseline,
        failed: false,
        error: None,
        diagnostics: Vec::new(),
        steps: Vec::new(),
        trial_balance: Vec::new(),
        // Every module key starts as `null` until compared (a failed month keeps them `null`).
        parts: ClosingHooks::snapshots(ctx.app())
            .iter()
            .map(|h| (h.item().code().to_string(), Value::Null))
            .collect(),
        unchanged: false,
    };
    if let Some((error, diagnostics)) = after.failed {
        month.failed = true;
        month.error = Some(error);
        month.diagnostics = diagnostics;
        return Ok(month);
    }
    let codes: BTreeSet<&String> = before.entries.keys().chain(after.entries.keys()).collect();
    for code in codes {
        let empty = BTreeMap::new();
        // saturate: an account without entries before has none to compare
        let b = before.entries.get(code).unwrap_or(&empty);
        // saturate: an account without entries after has none to compare
        let a = after.entries.get(code).unwrap_or(&empty);
        let keys: BTreeSet<&EntryKey> = b.keys().chain(a.keys()).collect();
        let changes: Vec<EntryChange> = keys
            .into_iter()
            .filter_map(|k| {
                // saturate: a key without a turnover before is zero (no movement)
                let vb = b.get(k).copied().unwrap_or(Amount::ZERO);
                // saturate: a key without a turnover after is zero (no movement)
                let va = a.get(k).copied().unwrap_or(Amount::ZERO);
                (vb != va).then(|| EntryChange {
                    dr: k.0.clone(),
                    dr_name: name(&k.0),
                    cr: k.1.clone(),
                    cr_name: name(&k.1),
                    before: vb,
                    after: va,
                    delta: va - vb,
                })
            })
            .collect();
        if !changes.is_empty() {
            month.steps.push(StepImpact {
                code: code.clone(),
                label: after
                    .labels
                    .get(code)
                    .cloned()
                    .unwrap_or_else(|| code.clone()),
                changes,
            });
        }
    }
    let tb_b = &before.snapshot.trial_balance;
    let tb_a = &after.snapshot.trial_balance;
    let accounts: BTreeSet<&String> = tb_b.keys().chain(tb_a.keys()).collect();
    for account in accounts {
        // saturate: an account without a balance before is zero (no movement)
        let vb = tb_b.get(account).copied().unwrap_or_default();
        // saturate: an account without a balance after is zero (no movement)
        let va = tb_a.get(account).copied().unwrap_or_default();
        if vb != va {
            month.trial_balance.push(TbChange {
                account: account.clone(),
                account_name: name(account),
                before: vb,
                after: va,
                delta: va.minus(vb),
            });
        }
    }
    for hook in ClosingHooks::snapshots(ctx.app()) {
        let code = hook.item().code();
        let changes = hook.item().compare(
            present(&before.snapshot, code),
            present(&after.snapshot, code),
        );
        month
            .parts
            // saturate: a step without changes has none to show (null in the JSON)
            .insert(code.to_string(), changes.unwrap_or(Value::Null));
    }
    month.unchanged = month.steps.is_empty()
        && month.trial_balance.is_empty()
        && month
            .parts
            .values()
            .all(|v| v.is_null() || v.as_array().is_some_and(Vec::is_empty));
    Ok(month)
}

/// What the impact report plan knows before any dry run (`closing.impact.start`).
pub(crate) enum Planned {
    /// No closed month needs a re-closing, or `months: 0`: the report itself.
    Ready(ImpactReport),
    /// The closed months to re-close, in order, from the first month of the report.
    Months { start: Period, periods: Vec<Period> },
}

/// Plans which months the impact report covers: the closed months from `from` (or from the first
/// month that needs a re-closing) to the last closed month, at most `months` of them. With `0` it
/// only finds the first month from `from` that needs a re-closing, without a dry run (the screen is
/// looking for the month to open); if there is none, the report is `upToDate`.
pub(crate) fn plan(
    ctx: &ReadCtx<'_>,
    org: &Id,
    from: Option<Period>,
    months: Option<usize>,
) -> Result<Planned> {
    ensure_org(ctx, org)?;
    let closed: Vec<PeriodRow> = load_rows(ctx, org)?
        .into_iter()
        .filter(|r| r.state == super::orchestrator::ClosingState::Closed)
        .collect();
    let start = match from {
        Some(p) => {
            if !closed.iter().any(|r| r.period == p) {
                return Err(Error::field(
                    "from",
                    format!(
                        "{} не закрито: звіт впливу будується для закритих місяців",
                        period_title(p)
                    ),
                ));
            }
            if months == Some(0) {
                // Only the first month from `p` that needs a re-closing (`from` itself was answered
                // even when it was current).
                first_to_reclose(ctx, org, closed.iter().filter(|r| r.period >= p))?
            } else {
                Some(p)
            }
        }
        // Reads the ledger once for the input fingerprints of every closed month.
        None => first_to_reclose(ctx, org, closed.iter())?,
    };
    let Some(start) = start else {
        return Ok(Planned::Ready(ImpactReport {
            org: *org,
            from: None,
            to: None,
            up_to_date: true,
            months: Vec::new(),
        }));
    };
    let take = match months {
        Some(0) => {
            return Ok(Planned::Ready(ImpactReport {
                org: *org,
                from: Some(start),
                to: None,
                up_to_date: false,
                months: Vec::new(),
            }));
        }
        Some(m) => m,
        None => usize::MAX,
    };
    let periods = closed
        .iter()
        .map(|r| r.period)
        .filter(|p| *p >= start)
        .take(take)
        .collect();
    Ok(Planned::Months { start, periods })
}

/// The first of `rows` whose inputs changed since its closing.
fn first_to_reclose<'r>(
    ctx: &ReadCtx<'_>,
    org: &Id,
    rows: impl Iterator<Item = &'r PeriodRow>,
) -> Result<Option<Period>> {
    let rows: Vec<&PeriodRow> = rows.collect();
    let stale = stalenesses_of(ctx, org, &rows)?;
    Ok(rows
        .iter()
        .zip(&stale)
        .find(|(_, s)| !s.is_current())
        .map(|(r, _)| r.period))
}

/// The stored row of the closed month `period`; a conflict error if it is no longer closed (a
/// colleague reopened it while the report ran).
fn closed_row(ctx: &ReadCtx<'_>, org: &Id, period: Period) -> Result<PeriodRow> {
    load_rows(ctx, org)?
        .into_iter()
        .find(|r| r.period == period && r.state == super::orchestrator::ClosingState::Closed)
        .ok_or_else(|| {
            Error::conflict(format!(
                "{} уже не закрито: дані закритих місяців змінилися під час звіту впливу — запустіть його ще раз",
                period_title(period)
            ))
        })
}

/// The closed month of `row` before its re-closing, on the books as they are kept: why it needs
/// one, its stored closing entries and the snapshot it is compared with.
fn before_of(ctx: &mut WriteCtx<'_>, org: &Id, row: PeriodRow) -> Result<Before> {
    let stale = super::orchestrator::staleness_of(&ctx.read(), org, &row)?;
    let status = if stale.is_current() {
        MonthStatus::Closed
    } else {
        MonthStatus::NeedsReclose
    };
    let reasons = reasons(
        &ctx.read(),
        org,
        row.period,
        &row.ran_at,
        &stale,
        row.sections.as_deref(),
    )?;
    let entries = stored_entries(&ctx.read(), &row)?;
    let stored: Option<MonthSnapshot> = match &row.snapshot {
        Some(text) => Some(serde_json::from_str(text)?),
        None => None,
    };
    let (baseline, snapshot) = match stored {
        Some(s) => (Baseline::Closing, s),
        None => (Baseline::Current, take_snapshot(ctx, org, row.period)?),
    };
    Ok(Before {
        row,
        status,
        reasons,
        entries,
        baseline,
        snapshot,
    })
}

/// Dry-runs the re-closing of `period` on `c` (inside a probe) and returns its closing entries by
/// step and its snapshot over `baseline`.
fn after_of(
    c: &mut WriteCtx<'_>,
    org: &Id,
    period: Period,
    baseline: &MonthSnapshot,
) -> Result<After> {
    let run = run_month(c, org, period, true)?;
    let labels = run
        .steps
        .iter()
        .map(|s| (s.code.clone(), s.label.clone()))
        .collect();
    if run.failed {
        let diagnostics = run
            .steps
            .iter()
            .flat_map(|s| s.diagnostics.iter())
            .filter(|d| d.severity == Severity::Error)
            .cloned()
            .collect();
        return Ok(After {
            failed: Some((failure_text(period, &run.steps), diagnostics)),
            labels,
            entries: BTreeMap::new(),
            snapshot: MonthSnapshot::default(),
        });
    }
    let mut entries: BTreeMap<String, BTreeMap<EntryKey, Amount>> = BTreeMap::new();
    for e in c.recorder_entries(&run.doc_id)? {
        *entries
            .entry(e.source.into())
            .or_default()
            .entry((e.entry.dr.to_string(), e.entry.cr.to_string()))
            .or_default() += e.entry.amount;
    }
    Ok(After {
        failed: None,
        labels,
        entries,
        snapshot: retake_snapshot(c, org, period, baseline)?,
    })
}

/// One month of a report, a part of `closing.impact.start`: takes the month before its re-closing
/// from the books as they are kept, dry-runs it on top of the dry runs of the earlier months
/// (`carried`, [`WriteCtx::carrying`]) and compares the two. `at` is its position among the months
/// of the report and their number, used for the progress under `progress` ([`super::progress`]).
/// Returns the month, whether its re-closing failed (which ends the report, as in a single run) and
/// the dry runs to carry on.
pub(crate) fn month(
    ctx: &mut WriteCtx<'_>,
    org: &Id,
    period: Period,
    at: (usize, usize),
    carried: &Carried,
    progress: Option<super::progress::Token>,
) -> Result<(MonthImpact, bool, Carried)> {
    let row = closed_row(&ctx.read(), org, period)?;
    let before = before_of(ctx, org, row)?;
    let watch = super::progress::Watch::start(progress, ctx.read().actor().user_id);
    watch.months(at.1);
    watch.month(period, at.0);
    let (after, carried) = ctx.carrying(carried, |c| after_of(c, org, period, &before.snapshot))?;
    drop(watch);
    let failed = after.failed.is_some();
    Ok((compare(&ctx.read(), before, after)?, failed, carried))
}

/// Builds the report in one dry run over all its months: the reference that the report built in
/// parts must equal (`closing.impact.start`). Available only with the test features.
#[cfg(any(test, feature = "test-stubs"))]
pub fn impact_in_one_pass(
    ctx: &mut WriteCtx<'_>,
    org: &Id,
    from: Option<Period>,
    months: Option<usize>,
) -> Result<ImpactReport> {
    let (start, periods) = match plan(&ctx.read(), org, from, months)? {
        Planned::Ready(report) => return Ok(report),
        Planned::Months { start, periods } => (start, periods),
    };
    let mut befores = Vec::new();
    for period in &periods {
        let row = closed_row(&ctx.read(), org, *period)?;
        befores.push(before_of(ctx, org, row)?);
    }
    let baselines: Vec<&MonthSnapshot> = befores.iter().map(|b| &b.snapshot).collect();
    let afters: Vec<After> = ctx.probe(|c| {
        let mut out = Vec::new();
        for (n, period) in periods.iter().enumerate() {
            let after = after_of(c, org, *period, baselines[n])?;
            let failed = after.failed.is_some();
            out.push(after);
            if failed {
                break;
            }
        }
        Ok(out)
    })?;
    let mut months = Vec::new();
    for (before, after) in befores.into_iter().zip(afters) {
        months.push(compare(&ctx.read(), before, after)?);
    }
    Ok(ImpactReport {
        org: *org,
        from: Some(start),
        to: periods.last().copied(),
        up_to_date: false,
        months,
    })
}
