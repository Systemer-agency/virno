//! Month and year closing orchestrator over the core's closing step registry.
//!
//! * Months are closed **sequentially**: after an organization's first closing, only the last
//!   closed month (re-closing) or the month right after it can be closed.
//! * A closing creates (or reuses) the system document `month_closing` dated the last day of the
//!   month, reposts it (which removes every previous closing movement) and runs the applicable
//!   steps in `order`; each step's movements are written with the step code as their source.
//! * A failed step (an error or a diagnostic of `error` severity) stops the closing: the following
//!   steps stay `pending`, every movement of the attempt is rolled back and only the attempt with
//!   its diagnostics is recorded.
//! * After a successful closing the period lock moves to the end of the month (`lock: true` by
//!   default), and the inputs fingerprint and the stamp of the norms the month used are stored
//!   ([`super::fingerprint`]): a later change of the inputs, or of a norm the month used, turns the
//!   status into `needs_reclose`, and the impact report names the reason. A snapshot of the month's
//!   figures (the trial balance and the figures of the modules, `ClosingSnapshots`: the VAT
//!   declaration) is stored too: it is the baseline of the re-closing impact report
//!   ([`super::impact`]). The rule set in force is stamped on the month (`stamp_rule_set`), so a
//!   rule added later reports in the closed month without blocking until the month is reopened.
//! * `preview` runs the same closing inside a dry run that is always rolled back.
//! * Reopening month M unposts the closings of M and of every later closed month, removes their
//!   rule set stamps and moves the lock to the end of M − 1.
//! * Closing a year closes its open months and runs the year checks of the modules
//!   (`app.year_close_check`: the control relations of the financial statements) and the check that
//!   the income, expense and result accounts are closed.
//! * Months before the organization's start of accounting ([`accounting_start`]) are «до початку
//!   обліку»: they are neither required nor closed, and no closing document is created for them
//!   (the first closing is the start month or a later one).

use std::sync::Arc;

use crate::PeriodKey;
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use super::accounting_start;
use super::document::{
    MONTH_CLOSING, StepRow, closing_locked, fill_closing_document, mark_unlocked,
    new_closing_document, write_steps,
};
use super::fingerprint::{Inputs, Staleness, stalenesses, used_norm_stamp};
use super::hooks::ClosingHooks;
use crate::accounting::format::{period_genitive, period_title};
use crate::accounting::invariants::notices::EngineClosingNotice;
use crate::codes::CodeEnum;
use crate::notice::Notice;
use crate::platform::ledger::norm_usage::NormUsage;
use crate::prelude::*;
use kernel::Year;

/// Status of a step in a closing.
// These are the codes of the API and of the «Стан» column of the closing document. This is a plain
// comment because the doc comment becomes the description of the API schema.
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Serialize,
    Deserialize,
    schemars::JsonSchema,
    crate::typed::FieldEnum,
)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
#[schemars(rename = "ClosingStepStatus")]
pub enum StepStatus {
    #[value(code = "DONE", label = "Виконано")]
    Done,
    // Neither a check that found nothing nor a step without data writes entries; which of the two
    // it is, the closing screen, the certificate and the journal say ([`StepResult::check`]).
    #[value(code = "SKIPPED", label = "Без проводок")]
    Skipped,
    #[value(code = "ERROR", label = "Помилка")]
    Error,
    #[value(code = "PENDING", label = "Не виконано")]
    Pending,
}

/// Status of a month.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
#[schemars(rename = "ClosingMonthStatus")]
pub enum MonthStatus {
    Open,
    Closed,
    NeedsReclose,
    /// The month precedes the organization's start of accounting: there is nothing to close.
    BeforeStart,
}

/// A GL entry written by a step (for the preview and the closing result).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "ClosingEntry")]
pub struct EntryView {
    pub line_no: i64,
    pub dr: String,
    #[serde(rename = "dr$", default)]
    pub dr_name: String,
    pub cr: String,
    #[serde(rename = "cr$", default)]
    pub cr_name: String,
    pub amount: Amount,
    pub content: String,
}

/// Result of a step in a closing.
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "ClosingStepResult")]
pub struct StepResult {
    pub code: String,
    pub label: String,
    pub order: u32,
    pub scope: StepScope,
    pub status: StepStatus,
    /// Number of GL entries and register movements written by the step.
    pub movements: i64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub entries: Vec<EntryView>,
    pub diagnostics: Vec<Diagnostic>,
    /// Why a skipped step did nothing ([`ClosingStep::skip_reason`]); absent otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skip_reason: Option<String>,
    /// The step only checks: it writes no entries and no register movements. A skipped check has
    /// passed («Без зауважень»), while a skipped step that writes had no data in the month («Немає
    /// даних»). Filled when the steps are read ([`super::applicability::mark`]), never stored.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub check: bool,
    /// Why the step, which does not apply to the organization, did nothing (the step's module does
    /// not apply to the organization's profile: «ФОП і єдиний податок», «виробництво»…,
    /// [`super::applicability`]). The screen and «Довідка-розрахунок закриття місяця» fold such
    /// steps into one line. Absent for a step that applies or did something. Computed when the
    /// steps are read, never stored.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub not_applicable: Option<String>,
    pub ran_at: Option<String>,
    /// Processors (the обробки of `meta.sections`) that the closing screen opens for the step,
    /// declared by its owner ([`ClosingStep::processors`]): for depreciation, the preview of its
    /// accrual. Filled when the steps are read ([`super::applicability::mark`]), never stored.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub processors: Vec<String>,
}

/// Result of `closing.month.preview` / `closing.month.close` for a month.
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "ClosingMonthReport")]
pub struct MonthReport {
    pub org: Id,
    pub period: Period,
    pub label: String,
    /// The month was closed by this call.
    pub closed: bool,
    /// Dry run: nothing was saved.
    pub preview: bool,
    /// Status of the month after the call.
    pub status: MonthStatus,
    pub doc_id: Option<Id>,
    pub lock_date: Option<NaiveDate>,
    /// Why the closing did not complete.
    pub error: Option<String>,
    pub steps: Vec<StepResult>,
}

/// The closing steps the core stored, read back (the `steps` column of the closing periods, a month
/// of the `closing.year.close` cursor): the shape that [`StepResult`] serializes to. It is a serde
/// mirror (`remote`: the compiler checks that the fields match), not an impl of `Deserialize`,
/// because a step holds [`Diagnostic`]s and only the core reads one from JSON
/// ([`crate::platform::closing::kept_diagnostics`]).
#[derive(Deserialize)]
#[serde(remote = "StepResult", rename_all = "camelCase")]
struct KeptStep {
    code: String,
    label: String,
    order: u32,
    scope: StepScope,
    status: StepStatus,
    movements: i64,
    #[serde(default)]
    entries: Vec<EntryView>,
    #[serde(deserialize_with = "crate::platform::closing::kept_diagnostics")]
    diagnostics: Vec<Diagnostic>,
    #[serde(default)]
    skip_reason: Option<String>,
    #[serde(default)]
    check: bool,
    #[serde(default)]
    not_applicable: Option<String>,
    ran_at: Option<String>,
    #[serde(default)]
    processors: Vec<String>,
}

/// Reads back the steps the core kept ([`KeptStep`]), for `#[serde(deserialize_with = …)]`.
fn kept_steps_of<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Vec<StepResult>, D::Error> {
    #[derive(Deserialize)]
    struct One(#[serde(with = "KeptStep")] StepResult);
    Ok(Vec::<One>::deserialize(d)?
        .into_iter()
        .map(|o| o.0)
        .collect())
}

/// The steps kept as `text` (the column `steps` of the closing periods), read back.
pub(crate) fn kept_steps(text: &str) -> Result<Vec<StepResult>> {
    Ok(kept_steps_of(&mut serde_json::Deserializer::from_str(
        text,
    ))?)
}

/// The months of a closing the core kept (the cursor of `closing.year.close`), read back: the
/// shape [`MonthReport`] serializes to, its steps by [`KeptStep`].
#[derive(Deserialize)]
#[serde(remote = "MonthReport", rename_all = "camelCase")]
struct KeptMonth {
    org: Id,
    period: Period,
    label: String,
    closed: bool,
    preview: bool,
    status: MonthStatus,
    doc_id: Option<Id>,
    lock_date: Option<NaiveDate>,
    error: Option<String>,
    #[serde(deserialize_with = "kept_steps_of")]
    steps: Vec<StepResult>,
}

/// Reads back the months the core kept ([`KeptMonth`]), for `#[serde(deserialize_with = …)]`.
pub(crate) fn kept_months<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Vec<MonthReport>, D::Error> {
    #[derive(Deserialize)]
    struct One(#[serde(with = "KeptMonth")] MonthReport);
    Ok(Vec::<One>::deserialize(d)?
        .into_iter()
        .map(|o| o.0)
        .collect())
}

impl MonthReport {
    /// Whether any step ended with an error.
    pub fn failed(&self) -> bool {
        self.steps.iter().any(|s| s.status == StepStatus::Error)
    }
}

/// The steps that have something to report (a diagnostic or an error), without their entries: the
/// compact answer of `closing.month.get` and `closing.month.preview` to «what stands in the way of
/// closing the month» (`diagnosticsOnly: true`). Nothing is trimmed inside a step: its diagnostics
/// are complete and `movements` still counts what it wrote.
pub fn diagnostics_only(steps: Vec<StepResult>) -> Vec<StepResult> {
    steps
        .into_iter()
        .filter(|s| !s.diagnostics.is_empty() || s.status == StepStatus::Error)
        .map(|mut s| {
            s.entries.clear();
            s
        })
        .collect()
}

/// A month in `closing.month.list`.
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "ClosingMonthState")]
#[expect(
    clippy::struct_excessive_bools,
    reason = "a row of «Закриття»: failed, can be closed, can be reopened, diagnosed — independent facts of the screen in the JSON of closing.month.list, read by name"
)]
pub struct MonthState {
    pub period: Period,
    pub label: String,
    pub status: MonthStatus,
    pub lock_date: Option<NaiveDate>,
    pub doc_id: Option<Id>,
    pub closed_at: Option<String>,
    /// The last closing attempt failed (the month is open).
    pub failed: bool,
    /// Whether the month can be closed now: it has begun, is not before the start of accounting and
    /// is next in order, that is, the month right after the last closed one or the last closed
    /// month itself, which `closing.month.close` re-closes (runs its steps again). So with `status`
    /// `CLOSED` it is `true` for the last closed month, meaning «can be re-closed», not «not closed
    /// yet»; `status` says whether the month is closed.
    pub can_close: bool,
    /// The month can be reopened.
    pub can_reopen: bool,
    /// The month's commands (`preview`, `close`, `reopen`) and why each cannot run: the rejection
    /// texts of `closing.month.preview`, `closing.month.close` and `closing.month.reopen`
    /// themselves, so the screen and the server say the same. `close` closes the month together
    /// with the year's earlier months that are not closed, in order (the screen's «Закрити
    /// місяць»).
    pub available_actions: Vec<crate::actions::AvailableAction>,
    /// Warning about closing a month that has begun but not ended yet (the closing records the
    /// depreciation, the exchange differences at its last day and the result now); absent for a
    /// month that has ended.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub close_notice: Option<String>,
    // Says what changed in a month «потребує перезакриття» (its data, a norm, a norm with the
    // accountant's own version), or why the program left a month open after an upgrade
    // ([`super::after_update::left`]); absent otherwise. This is a comment, not a doc comment,
    // because the `rpc.discover` description has a size budget.
    /// Why the month needs the accountant.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<MonthNote>,
    /// Whether the month's steps have run (a closing or a failed attempt). If `false`, `summary`
    /// counts the steps that apply and its zero diagnostics mean nothing (`closing.month.preview`).
    #[serde(default)]
    pub diagnosed: bool,
    /// When they ran; `summary` is as of that time (only `closing.month.preview` shows what stands
    /// in the way now). `null` if they have not run.
    #[serde(default)]
    pub diagnosed_at: Option<String>,
    /// The steps by status and their diagnostics by severity.
    pub summary: StepSummary,
    /// The steps with their outcomes, entries and diagnostics: `closing.month.get`, or
    /// `closing.month.list {steps: true}`; otherwise absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub steps: Option<Vec<StepResult>>,
}

// `closing.month.list` → `months[].note`: the tile of the month shows `short`, the month
// itself `text`.
/// Why a month needs the accountant.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "ClosingMonthNote")]
pub struct MonthNote {
    /// For the tile.
    pub short: String,
    /// The reason and what to do.
    pub text: String,
}

/// `text` with its first letter capital.
fn upper_first(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(c) => c.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// The note for a month «потребує перезакриття», based on what changed ([`Staleness`]); `user`
/// lists the norms that have an accountant's version ([`super::after_update::user_norms`]).
fn stale_note(
    ctx: &ReadCtx<'_>,
    stale: &Staleness,
    user: &std::collections::BTreeMap<String, NaiveDate>,
    period: Period,
) -> MonthNote {
    let label = |code: &str| match ctx.app().norm_def(code) {
        Some(def) => def.label.to_string(),
        None => code.to_string(),
    };
    if stale.inputs {
        return MonthNote {
            short: "Є зміни після закриття".into(),
            text: "Після закриття змінено дані місяця (документи, курси, облікова політика): перезакрийте місяць".into(),
        };
    }
    if let Some(c) = super::after_update::user_change(stale, user, period) {
        return MonthNote {
            short: "Власна версія норми".into(),
            text: format!(
                "Змінилося значення норми «{}», яку брали розрахунки місяця, а норма має власні версії бухгалтера: перевірте її в «Налаштування → Норми законодавства» і перезакрийте місяць",
                label(&c.code)
            ),
        };
    }
    // The program itself changed what the month was closed by: its norms, its closing steps.
    let names: Vec<String> = stale
        .norms
        .iter()
        .map(|c| format!("«{}»", label(&c.code)))
        .collect();
    let mut changed: Vec<String> = stale
        .steps
        .iter()
        .map(|s| super::causes::cause_text(&super::causes::step_cause(ctx, s)))
        .collect();
    if !names.is_empty() {
        changed.insert(
            0,
            format!(
                "Змінилося значення норми {}, яку брали розрахунки місяця (оновлення програми)",
                names.join(", ")
            ),
        );
    }
    let short = match (names.is_empty(), stale.steps.is_empty()) {
        (false, _) => "Змінилася норма",
        (true, false) => "Змінилося закриття",
        (true, true) => {
            return MonthNote {
                short: "Змінилася аналітика".into(),
                text: format!(
                    "{}. Перезакрийте місяць, щоб оновити аналітику",
                    super::causes::cause_text(&super::fingerprint::RecloseCause::AnalyticsOnly)
                ),
            };
        }
    };
    MonthNote {
        short: short.into(),
        text: format!("{}: перезакрийте місяць", changed.join("; ")),
    }
}

/// The steps of a month by status and their diagnostics by severity (`closing.month.list`
/// without the steps themselves).
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "ClosingStepSummary")]
pub struct StepSummary {
    /// The steps of the month (recorded, or the applicable ones of a month not closed yet).
    pub steps: u32,
    pub done: u32,
    pub skipped: u32,
    /// Steps that ended with an error (`ERROR`).
    pub failed: u32,
    pub pending: u32,
    /// Diagnostics of the steps by severity.
    pub errors: u32,
    pub warnings: u32,
    pub infos: u32,
}

impl StepSummary {
    pub fn of(steps: &[StepResult]) -> Self {
        let mut s = StepSummary::default();
        for step in steps {
            s.steps += 1;
            match step.status {
                StepStatus::Done => s.done += 1,
                StepStatus::Skipped => s.skipped += 1,
                StepStatus::Error => s.failed += 1,
                StepStatus::Pending => s.pending += 1,
            }
            for d in &step.diagnostics {
                match d.severity {
                    Severity::Error => s.errors += 1,
                    Severity::Warning => s.warnings += 1,
                    Severity::Info => s.infos += 1,
                }
            }
        }
        s
    }
}

/// Result of `closing.month.list`.
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "ClosingMonthList")]
pub struct StatusReport {
    pub org: Id,
    pub year: i32,
    pub lock_date: Option<NaiveDate>,
    /// The organization's first day of accounting ([`accounting_start`]); earlier months are
    /// `before_start`.
    pub accounting_start: Option<NaiveDate>,
    pub last_closed: Option<Period>,
    pub months: Vec<MonthState>,
    // One count shared by every screen («Закрито 2 з 2 місяців»). This is a comment, not a doc
    // comment, because the `rpc.discover` description has a size budget.
    #[serde(default)]
    pub counts: YearCounts,
    /// `closeYear` and why the year cannot be closed now: the rejection of `closing.year.close`
    /// (before the start of accounting, December has not begun, a month needs a re-closing).
    pub available_actions: Vec<crate::actions::AvailableAction>,
    /// Processors (the обробки of `meta.sections`) that the closing screen offers for the year next
    /// to its commands, declared by the step owners ([`ClosingStep::year_processors`]): «Перевірити
    /// собівартість» of the costing check. Listed in step order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub processors: Vec<String>,
}

// The months before the start of accounting are neither closed nor to close: «Закрито 2 з 2
// місяців», not «2 з 12».
/// The months of a year by status.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "ClosingYearCounts")]
pub struct YearCounts {
    // `accounting` counts the months from the start of accounting (those to close); `closed` counts
    // those closed and current.
    pub accounting: u32,
    pub closed: u32,
    pub needs_reclose: u32,
    pub open: u32,
    pub before_start: u32,
}

impl YearCounts {
    fn of(months: &[MonthState]) -> YearCounts {
        let mut c = YearCounts::default();
        for m in months {
            let n = match m.status {
                MonthStatus::Closed => &mut c.closed,
                MonthStatus::NeedsReclose => &mut c.needs_reclose,
                MonthStatus::Open => &mut c.open,
                MonthStatus::BeforeStart => &mut c.before_start,
            };
            *n = n.saturating_add(1);
        }
        c.accounting = c
            .closed
            .saturating_add(c.needs_reclose)
            .saturating_add(c.open);
        c
    }
}

crate::receipt! {
    /// Result of `closing.month.reopen`, which is also its receipt: the months the call reopened
    /// and the lock date it left.
    #[derive(PartialEq, schemars::JsonSchema)]
    #[schemars(rename = "ClosingReopenReport")]
    pub struct ReopenReport {
        pub reopened: Vec<Period>,
        pub lock_date: Option<NaiveDate>,
    }
}

/// Result of `closing.year.close`.
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "ClosingYearReport")]
pub struct YearReport {
    pub org: Id,
    pub year: i32,
    /// All months of the year are closed after the call.
    pub closed: bool,
    /// Months closed by this call, in order (the last one may have failed).
    pub months: Vec<MonthReport>,
    /// Steps of the December closing (or of the month that failed).
    pub steps: Vec<StepResult>,
    pub checks: Vec<Diagnostic>,
}

// ---- storage -------------------------------------------------------------------------------

pub(crate) use crate::platform::closing::ClosingState;

impl ClosingState {
    /// The state for a stored code; a code not on the list is an internal error.
    fn parse_stored(code: &str) -> Result<Self> {
        Self::parse(code).ok_or_else(|| {
            Error::internal(format!("pri_core_closing_periods: unknown state `{code}`"))
        })
    }
}

#[derive(Debug, Clone)]
pub(crate) struct PeriodRow {
    pub(crate) period: Period,
    pub(crate) state: ClosingState,
    pub(crate) doc_id: Option<Id>,
    /// The regulated fingerprint of the inputs (`None` if the month is not closed: failed or
    /// reopened).
    fingerprint: Option<String>,
    /// The full fingerprint of the inputs (`None` if the month is not closed).
    analytics: Option<String>,
    /// The stamp of the norms the month used, taken at its end (JSON text; `None` if the month is
    /// not closed).
    norms: Option<String>,
    /// The versions of the closing steps that closed the month (`None` if it is not closed).
    versions: Option<String>,
    steps: Vec<StepResult>,
    pub(crate) ran_at: String,
    /// The trial re-closing that found the month's closing changed, for the state of its inputs at
    /// that moment (JSON text, [`super::trial`]; `None` if not tried since the closing).
    pub(crate) trial: Option<String>,
    /// The digest of each input part at closing, as JSON text
    /// ([`super::fingerprint::section_digests`]; `None` if the month is not closed).
    pub(crate) sections: Option<String>,
    /// The month's figures as of its closing (see [`super::impact`]).
    pub(crate) snapshot: Option<String>,
}

/// The months of `org` whose last closing is recorded as done (closed, or changed since and due for
/// re-closing). The month's fingerprint is not compared, because that comparison is what makes
/// [`status_of`] cost a recomputation of every closed month. Used by a summary that counts the
/// closings a run made (volume demo seeding after every month).
pub fn recorded_closed_months(ctx: &dyn PostingReads, org: &Id) -> Result<Vec<Period>> {
    let ctx = crate::posting::read_ctx(ctx);
    Ok(load_rows(ctx, org)?
        .into_iter()
        .filter(|r| r.state == ClosingState::Closed)
        .map(|r| r.period)
        .collect())
}

/// The norm stamp stored with a closed month of `org` (JSON text; `None` if the month is not
/// closed).
pub(crate) fn kept_norms(ctx: &ReadCtx<'_>, org: &Id, period: Period) -> Result<Option<String>> {
    // Declares the class of this read for a judgement (`platform::verdict::capture`): the
    // organization's closing records, each write of which is marked `ClosingRecord` (`save_row`,
    // `rekey_closed_month`, the trial of `trial::step`).
    let _class = closing_records(ctx);
    let mut stmt = ctx.conn().prepare_cached(
        "SELECT norms FROM pri_core_closing_periods WHERE org_id = ?1 AND period = ?2 AND state = ?3",
    )?;
    let mut rows = stmt.query(rusqlite::params![org, period, ClosingState::Closed.sql()])?;
    Ok(match rows.next()? {
        Some(r) => r.get::<_, Option<String>>(0)?,
        None => None,
    })
}

/// The figures the module contribution `code` to [`super::ClosingSnapshots`] keeps with the closed
/// month `period` of `org`; `None`: the month is not closed or the module has none. The month may
/// have changed since its closing: the reader compares them with the books.
pub fn kept_figures(
    ctx: &ReadCtx<'_>,
    org: &Id,
    period: Period,
    code: &str,
) -> Result<Option<Value>> {
    // The class of the read for a judgement, as in `kept_norms`.
    let _class = closing_records(ctx);
    let mut stmt = ctx.conn().prepare_cached(
        "SELECT snapshot FROM pri_core_closing_periods WHERE org_id = ?1 AND period = ?2 AND state = ?3",
    )?;
    let mut rows = stmt.query(rusqlite::params![org, period, ClosingState::Closed.sql()])?;
    let Some(text) = (match rows.next()? {
        Some(r) => r.get::<_, Option<String>>(0)?,
        None => None,
    }) else {
        return Ok(None);
    };
    let mut kept: super::impact::MonthSnapshot = serde_json::from_str(&text)?;
    Ok(kept.parts.remove(code).filter(|v| !v.is_null()))
}

/// The class of reading month states for a judgement: any change of the organization.
fn any_of_org(ctx: &ReadCtx<'_>) -> crate::platform::verdict::capture::Typed {
    crate::platform::verdict::capture::typed(
        ctx.capture_key(),
        crate::platform::verdict::Input::any_date(crate::platform::verdict::What::AnyOfOrg),
    )
}

/// The class of reading an organization's closing records (`pri_core_closing_periods`) for a
/// judgement.
fn closing_records(ctx: &ReadCtx<'_>) -> crate::platform::verdict::capture::Typed {
    crate::platform::verdict::capture::typed(
        ctx.capture_key(),
        crate::platform::verdict::Input::any_date(crate::platform::verdict::What::Class(
            crate::platform::ledger::writer::InputClass::ClosingRecord,
        )),
    )
}

pub(crate) fn load_rows(ctx: &ReadCtx<'_>, org: &Id) -> Result<Vec<PeriodRow>> {
    // Declares the class of this read for a judgement (`platform::verdict::capture`): the
    // organization's closing records, each write of which is marked `ClosingRecord` (`save_row`,
    // `rekey_closed_month`, the trial of `trial::step`).
    let _class = closing_records(ctx);
    let mut stmt = ctx.conn().prepare_cached(
        "SELECT period, state, doc_id, fingerprint, steps, ran_at, snapshot, norms, versions, trial,
                sections, analytics_fingerprint
         FROM pri_core_closing_periods WHERE org_id = ?1 ORDER BY period",
    )?;
    let rows = stmt.query_map([org], |r| {
        Ok((
            r.get::<_, Period>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, Option<Id>>(2)?,
            r.get::<_, Option<String>>(3)?,
            r.get::<_, String>(4)?,
            r.get::<_, String>(5)?,
            r.get::<_, Option<String>>(6)?,
            r.get::<_, Option<String>>(7)?,
            r.get::<_, Option<String>>(8)?,
            r.get::<_, Option<String>>(9)?,
            r.get::<_, Option<String>>(10)?,
            r.get::<_, Option<String>>(11)?,
        ))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (
            period,
            state,
            doc_id,
            fingerprint,
            steps,
            ran_at,
            snapshot,
            norms,
            versions,
            trial,
            sections,
            analytics,
        ) = row?;
        out.push(PeriodRow {
            period,
            state: ClosingState::parse_stored(&state)?,
            doc_id,
            fingerprint,
            analytics,
            norms,
            versions,
            steps: kept_steps(&steps)?,
            ran_at,
            snapshot,
            trial,
            sections,
        });
    }
    Ok(out)
}

fn load_row(ctx: &ReadCtx<'_>, org: &Id, period: Period) -> Result<Option<PeriodRow>> {
    Ok(load_rows(ctx, org)?
        .into_iter()
        .find(|r| r.period == period))
}

fn closed_periods(ctx: &ReadCtx<'_>, org: &Id) -> Result<Vec<Period>> {
    Ok(load_rows(ctx, org)?
        .into_iter()
        .filter(|r| r.state == ClosingState::Closed)
        .map(|r| r.period)
        .collect())
}

#[expect(
    clippy::too_many_arguments,
    reason = "the separate inputs of one step; grouping them is a separate refactor"
)]
fn save_row(
    ctx: &mut WriteCtx<'_>,
    org: &Id,
    period: Period,
    state: ClosingState,
    doc_id: Option<crate::typed::Ref<crate::accounting::closing::document::MonthClosing>>,
    kept: Option<&Kept>,
    steps: &[StepResult],
    locked: bool,
) -> Result<()> {
    let stored: Vec<StepResult> = steps
        .iter()
        .cloned()
        .map(|mut s| {
            s.entries.clear();
            s.processors.clear();
            s.check = false;
            s
        })
        .collect();
    let steps = serde_json::to_string(&stored)?;
    crate::platform::write_guard::platform_write(|| {
        ctx.conn().execute(
            "INSERT INTO pri_core_closing_periods(org_id, period, state, doc_id, fingerprint, norms, steps,
                                     locked, ran_at, versions, sections, analytics_fingerprint)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
         ON CONFLICT(org_id, period) DO UPDATE SET state = excluded.state, doc_id = excluded.doc_id,
           fingerprint = excluded.fingerprint, norms = excluded.norms, steps = excluded.steps,
           locked = excluded.locked, ran_at = excluded.ran_at, versions = excluded.versions,
           sections = excluded.sections, analytics_fingerprint = excluded.analytics_fingerprint,
           trial = NULL",
            rusqlite::params![
                org,
                period,
                state.code(),
                doc_id.map(|d| d.id()),
                kept.map(|k| k.full.inputs.as_str()),
                kept.map(|k| k.norms.as_str()),
                steps,
                locked,
                now(ctx.app()),
                kept.map(|k| k.versions.as_str()),
                kept.map(|k| k.sections.as_str()),
                kept.map(|k| k.full.analytics.as_str()),
            ],
        )
    })?;
    // Marks the organization's closing records as changed from this month.
    note_closing_record(ctx, org, period);
    Ok(())
}

/// Notes that the closing records of `org` changed from `period` on.
pub(crate) fn note_closing_record(ctx: &mut WriteCtx<'_>, org: &Id, period: Period) {
    ctx.tx_changes_mut().note(
        crate::platform::ledger::writer::Scope::Org(*org),
        crate::platform::ledger::writer::InputClass::ClosingRecord,
        period.first_day().into(),
    );
}

/// What a closing keeps to judge later whether the month is current ([`super::fingerprint`]).
struct Kept {
    /// The fingerprint of the inputs other than the norms, computed in full; it also serves as the
    /// month's check ([`super::marks`]).
    full: Inputs,
    /// The stamp of the norms the month used, as JSON text.
    norms: String,
    /// The versions of the closing steps, the text of JSON
    /// ([`super::fingerprint::step_versions`]).
    versions: String,
    /// The digest of each input part, as JSON text ([`super::fingerprint::section_digests`]):
    /// re-closing causes are found by comparing them.
    sections: String,
}

impl Kept {
    fn now(ctx: &ReadCtx<'_>, org: &Id, period: Period) -> Result<Kept> {
        let (full, sections) = super::fingerprint::full_inputs_with_sections(ctx, org, &[period])?
            .pop()
            .ok_or_else(|| Error::internal("a closed month without its fingerprint"))?;
        let sections = serde_json::to_string(&sections)?;
        Ok(Kept {
            full,
            norms: serde_json::to_string(&used_norm_stamp(ctx, org, period)?)?,
            versions: serde_json::to_string(&super::fingerprint::step_versions(ctx.app()))?,
            sections,
        })
    }
}

/// For a closed month whose trial re-closing produced exactly the rows its closing already has
/// ([`super::trial`]): stores what it reads now (the input fingerprint, the norm stamp, the step
/// versions and the check of its marks), so the month is current again without being closed again.
/// The closing document, its rows, the closing time and the snapshot of its figures stay. The
/// snapshot is what the month was closed and its return filed with: the closing rows can be the
/// same while the return is not (a purchase left in stock), and the impact report must still show
/// that the filed return needs an amendment.
pub(crate) fn rekey_closed_month(ctx: &mut WriteCtx<'_>, org: &Id, period: Period) -> Result<()> {
    let kept = Kept::now(ctx, org, period)?;
    let changed = crate::platform::write_guard::platform_write(|| {
        ctx.conn().execute(
            "UPDATE pri_core_closing_periods
                SET fingerprint = ?3, norms = ?4, versions = ?5, trial = NULL,
                    sections = ?6, analytics_fingerprint = ?7
              WHERE org_id = ?1 AND period = ?2 AND state = ?8",
            rusqlite::params![
                org,
                period,
                kept.full.inputs,
                kept.norms,
                kept.versions,
                kept.sections,
                kept.full.analytics,
                ClosingState::Closed.sql()
            ],
        )
    })?;
    if changed != 1 {
        return Err(Error::internal(format!(
            "пробне перезакриття: {period} не закрито"
        )));
    }
    // The record of the closing changed (`load_rows` reads it as `ClosingRecord`).
    note_closing_record(ctx, org, period);
    // After the writes of the rekeying (as the closing, [`close_month`]).
    super::verdicts::keep_after_seal(ctx, org, &[(period, &kept.full)]);
    Ok(())
}

/// Whether the closing of `period` of `org` set the lock date (`pri_core_closing_periods.locked`).
pub(crate) fn closed_with_lock(ctx: &ReadCtx<'_>, org: &Id, period: Period) -> Result<bool> {
    // Declares the class of this read for a judgement (`platform::verdict::capture`): the
    // organization's closing records, each write of which is marked `ClosingRecord` (`save_row`,
    // `rekey_closed_month`, the trial of `trial::step`).
    let _class = closing_records(ctx);
    Ok(ctx.conn().query_row(
        "SELECT locked FROM pri_core_closing_periods WHERE org_id = ?1 AND period = ?2",
        rusqlite::params![org, period],
        |r| r.get(0),
    )?)
}

/// The time of a closing run, from the application clock (fixed for print samples,
/// [`crate::AppBuilder::now`]).
fn now(app: &crate::App) -> String {
    app.stamp().to_string()
}

pub(crate) fn ensure_org(ctx: &ReadCtx<'_>, org: &Id) -> Result<()> {
    match ctx.catalog_item_opt(org)? {
        Some(i) if i.catalog_type == "organization" => Ok(()),
        _ => Err(Error::not_found(
            "organization",
            org,
            "Організацію не знайдено",
        )),
    }
}

/// Steps applicable to a period, in order.
fn applicable_steps(ctx: &ReadCtx<'_>, period: Period) -> Vec<Arc<dyn ClosingStep>> {
    ctx.app()
        .closing_steps()
        .iter()
        .filter(|s| s.scope().applies_to(period))
        .cloned()
        .collect()
}

fn pending(step: &dyn ClosingStep) -> StepResult {
    StepResult {
        code: step.code().to_string(),
        label: step.label().to_string(),
        order: step.order(),
        scope: step.scope(),
        status: StepStatus::Pending,
        movements: 0,
        entries: Vec::new(),
        diagnostics: Vec::new(),
        skip_reason: None,
        check: false,
        not_applicable: None,
        ran_at: None,
        processors: Vec::new(),
    }
}

// ---- start of accounting -------------------------------------------------------------------

/// Refuses to close (or preview) a month before the start of accounting, unless it was already
/// closed (a closing recorded before the start date was set can still be re-closed and reopened).
fn check_after_start(ctx: &ReadCtx<'_>, org: &Id, period: Period) -> Result<()> {
    after_start(accounting_start(ctx, org)?, period, || {
        Ok(load_row(ctx, org, period)?.is_some_and(|r| r.state == ClosingState::Closed))
    })
}

/// [`check_after_start`] given the start of accounting; `closed` says whether `period` is closed
/// (queried only for a month before the start).
pub(super) fn after_start(
    start: Option<NaiveDate>,
    period: Period,
    closed: impl FnOnce() -> Result<bool>,
) -> Result<()> {
    let Some(start) = start.filter(|start| period < Period::of(*start)) else {
        return Ok(());
    };
    if closed()? {
        return Ok(());
    }
    Err(Error::business(format!(
        "{} — до початку обліку ({}): закривати його не потрібно, залишки на початок обліку введено документом «Введення залишків». Перший місяць для закриття — {}",
        period_title(period),
        kernel::format_date_ua(start),
        Period::of(start).label_ua()
    )))
}

// ---- months that have not begun --------------------------------------------------------------

/// Refuses to close a month that has not begun yet (its first day is after today). A closing
/// records the events of the month: the depreciation, the exchange differences at its last day
/// (П(С)БО 21 п. 8: the rate of the balance sheet date) and the financial result. An operation is
/// recorded on the basis of a primary document in the period in which it took place (Закон
/// № 996-XIV ст. 9 ч. 1, ч. 5), and before the month begins none of this has happened. A month that
/// has begun but not ended can be closed (the client asks for confirmation).
fn check_begun(ctx: &ReadCtx<'_>, period: Period) -> Result<()> {
    // now: the «the month has begun» guard only compares the month with today and reads nothing as
    // of that date
    begun(ctx.today(), period)
}

/// [`check_begun`] on `today`.
pub(super) fn begun(today: NaiveDate, period: Period) -> Result<()> {
    if period.first_day() <= today {
        return Ok(());
    }
    Err(Error::business(format!(
        "{} ще не настав (сьогодні {}): закриття записує амортизацію, курсові різниці на {} і фінансовий результат — події, яких ще не було. Господарські операції відображаються на підставі первинних документів у тому періоді, в якому їх здійснено (ст. 9 Закону № 996-XIV). Закрийте місяць після його закінчення; що дасть закриття, можна подивитися попереднім переглядом",
        period_title(period),
        kernel::format_date_ua(today),
        kernel::format_date_ua(period.last_day()),
    )))
}

/// Warning about closing a month that has begun but not ended as of today (`None` once it has
/// ended): the closing records the depreciation, the exchange differences at the last day and the
/// result now, and a document dated later in the month requires reopening the month.
fn not_ended_notice(ctx: &ReadCtx<'_>, period: Period) -> Option<String> {
    let today = ctx.today();
    (period.first_day() <= today && today < period.last_day()).then(|| {
        format!(
            "{} ще не закінчився (сьогодні {}). Закриття запише амортизацію, курсові різниці на {} і фінансовий результат уже зараз, а документи, датовані до кінця місяця, після закриття доведеться вводити з відкриттям місяця",
            period_title(period),
            kernel::format_date_ua(today),
            kernel::format_date_ua(period.last_day()),
        )
    })
}

/// The text of a refusal (a business rule, 1006) as the reason of a command; other errors pass.
pub(super) fn refusal(r: Result<()>) -> Result<Option<String>> {
    match r {
        Ok(()) => Ok(None),
        Err(Error::Business(text)) => Ok(Some(text)),
        Err(e) => Err(e),
    }
}

// ---- sequencing ----------------------------------------------------------------------------

/// Checks that `period` can be closed now: it is the organization's first closing, a re-closing of
/// the last closed month or the month right after it.
fn check_sequence(ctx: &ReadCtx<'_>, org: &Id, period: Period) -> Result<()> {
    sequence(&closed_periods(ctx, org)?, period)
}

/// [`check_sequence`] with the closed months (in order) at hand.
fn sequence(closed: &[Period], period: Period) -> Result<()> {
    let Some(last) = closed.last().copied() else {
        return Ok(());
    };
    if period > last.next() {
        return Err(Error::business(format!(
            "Місяці закриваються послідовно: спершу закрийте {} (останній закритий місяць — {})",
            period_title(last.next()).to_lowercase(),
            last.label_ua()
        )));
    }
    check_order(closed, period)
}

/// Refuses a month that precedes a later closed month: re-closing or closing it requires reopening
/// the later months first. A month after the last closed one passes (the screen first closes the
/// months before it, in order).
pub(super) fn check_order(closed: &[Period], period: Period) -> Result<()> {
    let Some(last) = closed.last().copied() else {
        return Ok(());
    };
    if period >= last {
        return Ok(());
    }
    let later = closed
        .iter()
        .find(|p| **p > period)
        .copied()
        // saturate: no later day of the month: its last day
        .unwrap_or(last);
    if closed.contains(&period) {
        Err(Error::business(format!(
            "{} уже закрито, а пізніші місяці теж закриті: щоб перезакрити його, відкрийте {} — це скасує закриття всіх пізніших місяців. Що зміниться після перезакриття, показує звіт впливу",
            period_title(period),
            later.label_ua()
        )))
    } else {
        Err(Error::business(format!(
            "{} передує вже закритим місяцям: щоб закрити його, спершу відкрийте {}",
            period_title(period),
            later.label_ua()
        )))
    }
}

/// Whether the previous closed month must be re-closed before `period`.
fn check_previous_actual(ctx: &ReadCtx<'_>, org: &Id, period: Period) -> Result<()> {
    let prev = period.prev();
    // Checks only the regulated figures of the previous month: a change of its analytics alone does
    // not block the closing.
    if let Some(row) = load_row(ctx, org, prev)?
        && row.state == ClosingState::Closed
        && !staleness_of(ctx, org, &row)?.regulated_current()
    {
        return Err(Error::business(format!(
            "Дані за {} змінено після закриття: спершу перезакрийте {}",
            prev.label_ua(),
            prev.label_ua()
        )));
    }
    Ok(())
}

// ---- running a closing ---------------------------------------------------------------------

pub(crate) struct Run {
    pub(crate) doc_id: Id,
    pub(crate) steps: Vec<StepResult>,
    pub(crate) failed: bool,
    original_lock: Option<NaiveDate>,
}

fn error_diagnostic(step: &dyn ClosingStep, e: &Error) -> Diagnostic {
    let d = Diagnostic::failure(
        "engine.step_failed",
        format!("Крок «{}» завершився помилкою: {e}", step.label()),
    )
    .cause(e.to_string());
    // This is the one error with its own remedy; every other error names its cause in the text.
    if let Error::PeriodLocked { .. } = e {
        d.fix("Крок намагався змінити закритий період; відкрийте відповідні місяці й повторіть закриття")
    } else {
        d.fix("Виправте причину, наведену вище, і повторіть закриття")
    }
}

fn step_entries(ctx: &ReadCtx<'_>, doc: &Id, source: &str) -> Result<Vec<EntryView>> {
    let chart = ctx.chart()?;
    // saturate: an account the chart has not is named by its code alone
    let name = |code: &str| chart.get(code).map(|a| a.name.clone()).unwrap_or_default();
    Ok(ctx
        .recorder_entries(doc)?
        .into_iter()
        .filter(|e| e.source == source)
        .map(|e| EntryView {
            line_no: e.line_no,
            dr_name: name(&e.entry.dr),
            cr_name: name(&e.entry.cr),
            dr: e.entry.dr.to_string(),
            cr: e.entry.cr.to_string(),
            amount: e.entry.amount,
            content: e.entry.content,
        })
        .collect())
}

fn count_register_movements(ctx: &ReadCtx<'_>, doc: &Id, source: &str) -> Result<i64> {
    ctx.movement_count(doc, source)
}

/// The id of the closing document of a month, if it exists (the rules of a closed month link
/// their findings to it).
pub(crate) fn closing_document(ctx: &ReadCtx<'_>, org: &Id, period: Period) -> Result<Option<Id>> {
    Ok(existing_document(ctx, org, period)?.map(|d| d.id))
}

/// Finds the closing document of a month (from the closing table or by date).
fn existing_document(ctx: &ReadCtx<'_>, org: &Id, period: Period) -> Result<Option<Document>> {
    if let Some(row) = load_row(ctx, org, period)?
        && let Some(id) = row.doc_id
        && let Some(doc) = ctx.document_opt(&id)?
    {
        return Ok(Some(doc));
    }
    Ok(ctx
        .all_documents(&DocFilter {
            org: Some(*org),
            types: Some(vec![MONTH_CLOSING.into()]),
            from: Some(period.last_day()),
            to: Some(period.last_day()),
            ascending: true,
            ..Default::default()
        })?
        .into_iter()
        .next())
}

/// Runs every applicable step for `period` and writes their movements. The caller decides
/// whether the result is kept (closing) or rolled back (preview, failure). The rule set stamp
/// of a re-closed month is removed first, so the rules in force now apply to it in full (it is
/// stamped again when the closing is kept).
pub(crate) fn run_month(
    ctx: &mut WriteCtx<'_>,
    org: &Id,
    period: Period,
    lock: bool,
) -> Result<Run> {
    let original_lock = ctx.lock_date(org)?;
    // The run rewrites the month even when it is locked (a re-closing): this is an explicit
    // operation on the locked period (`engine.period_lock_movements`), and nothing about the lock
    // is stored.
    ctx.with_period_key(PeriodKey::closing_run(*org, period.first_day()), |ctx| {
        run_steps(ctx, org, period, lock, original_lock)
    })
}

/// The steps of [`run_month`] inside its explicit operation of the locked period.
fn run_steps(
    ctx: &mut WriteCtx<'_>,
    org: &Id,
    period: Period,
    lock: bool,
    original_lock: Option<NaiveDate>,
) -> Result<Run> {
    ctx.unstamp_rule_set(org, period)?;
    // The norms read by the steps (and by the posting of the closing document) count as used by the
    // month. Its stamp is taken from them when the closing is kept; a preview rolls them back.
    let usage = NormUsage::begin(*org, period);
    let doc = match existing_document(&ctx.read(), org, period)? {
        Some(mut doc) => {
            fill_closing_document(&mut doc, period, lock);
            doc
        }
        None => new_closing_document(*org, period, lock),
    };
    // Saving with posting removes every movement of the previous closing of the month.
    let doc = store::perf::span("closing:document").run(|| ctx.save_document(doc, true))?;
    let recorder = Recorder {
        id: doc.id,
        org: *org,
        moment: doc.moment(),
    };
    let mut steps = Vec::new();
    let mut failed = false;
    // The steps read in one read-only window: `query_only` is switched off only before the outcome
    // of a step that writes, and on again by the next step (`ReadOnlyPhase`).
    let reading = crate::posting::ReadOnlyPhase::begin(ctx.conn());
    let applicable = applicable_steps(&ctx.read(), period);
    // A step that does not apply to the organization in the month is not run.
    let decisions = super::applicability::decide(
        &ctx.read(),
        org,
        period,
        applicable.iter().map(|s| s.as_ref()),
    )?;
    for (done, decision) in decisions.into_iter().enumerate() {
        let (step, applicable_step) = match decision {
            super::applicability::Decision::Run(a) => (a.step(), a),
            super::applicability::Decision::Skip { step, why } => {
                let mut result = pending(step);
                result.status = StepStatus::Skipped;
                result.not_applicable = Some(why.reason);
                steps.push(result);
                continue;
            }
        };
        if failed {
            steps.push(pending(step));
            continue;
        }
        // A trial run of the closing (a preview, the impact report, a trial re-closing) also yields
        // to a writer here, between the steps, without interrupting anything: 1009 `GAVE_WAY`
        // propagates and the trial is rolled back (`platform::trial`). A real closing never stops
        // here.
        crate::platform::trial::yield_point()?;
        // A watched run (`closing.impact.start` with `progress`) tells the step it is at.
        super::progress::step(done, applicable.len(), Some(step.label()));
        // A lost transaction ends the closing; a step's own error becomes its status.
        let outcome = ctx.try_savepoint(|c| {
            let _perf = store::perf::span_with("closing:step", step.code());
            // The step returns its outcome, the orchestrator writes it.
            let out = crate::platform::closing::run_step(c, &applicable_step, org, period)?;
            let _perf = store::perf::span("closing:step:write");
            write_outcome(c, &reading, &recorder, step.code(), out.movements)?;
            // Entries written without a type that the rules require produce a warning, and the
            // closing continues.
            let mut diagnostics = out.diagnostics;
            diagnostics.extend(c.read().missing_dimensions(
                &recorder.id,
                org,
                recorder.moment.date,
                step.code(),
            )?);
            Ok((diagnostics, out.skipped))
        })?;
        let mut result = pending(step);
        result.ran_at = Some(now(ctx.app()));
        match outcome {
            Ok((diagnostics, skipped)) => {
                let entries = step_entries(&ctx.read(), &doc.id, step.code())?;
                result.movements = i64::try_from(entries.len())
                    .map_err(|_| Error::internal("кількість проводок кроку не вміщується в i64"))?
                    + count_register_movements(&ctx.read(), &doc.id, step.code())?;
                result.entries = entries;
                let has_error = diagnostics.iter().any(|d| d.severity == Severity::Error);
                let has_warning = diagnostics.iter().any(|d| d.severity == Severity::Warning);
                result.status = if has_error {
                    StepStatus::Error
                } else if skipped && result.movements == 0 && !has_warning {
                    StepStatus::Skipped
                } else {
                    StepStatus::Done
                };
                result.diagnostics = diagnostics;
                if result.status == StepStatus::Skipped {
                    result.skip_reason = Some(step.skip_reason().to_string());
                }
            }
            Err(e) => {
                result.status = StepStatus::Error;
                result.diagnostics = vec![error_diagnostic(step, &e)];
            }
        }
        failed = result.status == StepStatus::Error;
        steps.push(result);
    }
    super::progress::step(applicable.len(), applicable.len(), None);
    reading.lower()?;
    drop(reading);
    usage.finish(ctx)?;
    if !failed {
        let _perf = store::perf::span("closing:rules");
        failed = check_closing_rules(&ctx.read(), &doc.id, &mut steps)?;
    }
    Ok(Run {
        doc_id: doc.id,
        steps,
        failed,
        original_lock,
    })
}

/// Finds the program defects that the commit would catch in the rows of the closing document (the
/// document rules of the commit gate with the outcome «помилка програми»). It runs before the
/// closing is kept, so the preview shows the defects and the closing fails as a closing: the
/// attempt is recorded, with the steps and their diagnostics. Otherwise the whole call would fail
/// with error 1008 («Операцію скасовано…»), which names neither the rule's finding nor where to
/// look, and the preview would show no error at all. Each violation becomes an error diagnostic of
/// the step that wrote the rows it names (`details.source` of the finding: the source of an entry
/// is the step code), or else of the last step. Returns whether any were found.
fn check_closing_rules(ctx: &ReadCtx<'_>, doc: &Id, steps: &mut [StepResult]) -> Result<bool> {
    use crate::platform::integrity::{Gate, Outcome, check_recorders_where};
    let violations = check_recorders_where(ctx, std::slice::from_ref(doc), &|m| {
        m.gate == Gate::Commit && m.outcome == Outcome::Bug
    })?;
    if violations.is_empty() {
        return Ok(false);
    }
    for v in &violations {
        let source = v.details.get("source").and_then(|s| s.as_str());
        let index = source
            .and_then(|s| steps.iter().position(|r| r.code == s))
            // saturate: no step failed: the last one is the place of the report
            .unwrap_or(steps.len().saturating_sub(1));
        let Some(step) = steps.get_mut(index) else {
            continue;
        };
        let mut d = Diagnostic::failure(
            "engine.closing_rule_violated",
            format!("Порушено правило цілісності «{}»: {}", v.label, v.message),
        )
        .cause(format!(
            "Крок записав би рухи, які суперечать правилу обліку ({}). Це помилка програми, а не даних",
            v.norm
        ))
        .fix("Місяць не закрито, дані не змінено. Повідомте про помилку програми (Ctrl+Shift+B)");
        if let Some(id) = v.document {
            d = d.link(Link::Document { id });
        }
        step.diagnostics.push(d);
        step.status = StepStatus::Error;
        step.skip_reason = None;
    }
    Ok(true)
}

/// The result of [`rerun_writing_steps`]: the closing document, the steps that ran and the errors.
pub(crate) type Rerun = (Id, Vec<String>, Vec<String>);

/// Re-runs, for the closed month `period`, the steps that write rows (those that declare accounts
/// or registers, or have rows on the closing document) and writes their movements as [`run_month`]
/// does. Used for the dry run of the recomputation rules (`super::recompute`): diagnostic steps
/// write nothing that later steps read, so leaving them out gives the same rows. Returns the steps
/// whose run failed (with the error text).
pub(crate) fn rerun_writing_steps(
    ctx: &mut WriteCtx<'_>,
    org: &Id,
    period: Period,
    written: &std::collections::BTreeSet<String>,
) -> Result<Option<Rerun>> {
    ctx.with_period_key(PeriodKey::closing_run(*org, period.first_day()), |ctx| {
        let Some(mut doc) = existing_document(&ctx.read(), org, period)? else {
            return Ok(None);
        };
        let lock = closing_locked(&doc)?;
        fill_closing_document(&mut doc, period, lock);
        // Saving with posting removes every movement of the month's closing.
        let doc = ctx.save_document(doc, true)?;
        let recorder = Recorder {
            id: doc.id,
            org: *org,
            moment: doc.moment(),
        };
        let (mut ran, mut failed) = (Vec::new(), Vec::new());
        // One read-only window for the steps, as in `run_steps`.
        let reading = crate::posting::ReadOnlyPhase::begin(ctx.conn());
        let applicable = applicable_steps(&ctx.read(), period);
        let decisions = super::applicability::decide(
            &ctx.read(),
            org,
            period,
            applicable.iter().map(|s| s.as_ref()),
        )?;
        for decision in decisions {
            // A step that does not apply is not run.
            let super::applicability::Decision::Run(applicable_step) = decision else {
                continue;
            };
            let step = applicable_step.step();
            let writes = !step.posts_to().is_empty()
                || !step.registers().is_empty()
                || written.contains(step.code());
            if !writes {
                continue;
            }
            ran.push(step.code().to_string());
            let outcome = ctx.try_savepoint(|c| {
                let out = crate::platform::closing::run_step(c, &applicable_step, org, period)?;
                write_outcome(c, &reading, &recorder, step.code(), out.movements)?;
                Ok(out
                    .diagnostics
                    .iter()
                    .filter(|d| d.severity == Severity::Error)
                    .map(|d| d.message.clone())
                    .collect::<Vec<_>>())
            })?;
            match outcome {
                Ok(errors) => {
                    failed.extend(errors.into_iter().map(|e| format!("{}: {e}", step.label())))
                }
                Err(e) => failed.push(format!("{}: {e}", step.label())),
            }
        }
        reading.lower()?;
        Ok(Some((doc.id, ran, failed)))
    })
}

/// Writes the outcome of step `source` to the closing document (`replace_movements`), making the
/// connection writable if a step left it read-only in the hold `reading` (`ReadOnlyPhase::writing`:
/// the calculator windows that the write runs restore the mode themselves). An outcome that would
/// change nothing is not written at all ([`crate::platform::closing::outcome_writes_nothing`]), so
/// the mode stays on for the next step.
fn write_outcome(
    c: &mut WriteCtx<'_>,
    reading: &crate::posting::ReadOnlyPhase<'_>,
    recorder: &Recorder,
    source: &str,
    set: MovementSet,
) -> Result<()> {
    if crate::platform::closing::outcome_writes_nothing(c, &recorder.id, source, &set)? {
        return Ok(());
    }
    reading
        .writing(|| crate::platform::ledger::derived::write_step_outcome(c, recorder, source, set))
}

/// The headline of a failed closing: the steps with errors and the first error itself, so the
/// reason is visible without scrolling the table of steps, plus one sentence of advice (the client
/// adds none of its own).
pub(crate) fn failure_text(period: Period, steps: &[StepResult]) -> String {
    format!(
        "{} не закрито: {}. Виправте причини й повторіть закриття.",
        period_title(period),
        failure_cause(steps)
    )
}

/// What stopped a closing: the failed steps and the text of the first error («помилка на кроці
/// «Перевірка зарплати» — …»).
pub(crate) fn failure_cause(steps: &[StepResult]) -> String {
    let failed: Vec<&StepResult> = steps
        .iter()
        .filter(|s| s.status == StepStatus::Error)
        .collect();
    let labels: Vec<&str> = failed.iter().map(|s| s.label.as_str()).collect();
    let first = failed
        .iter()
        .flat_map(|s| s.diagnostics.iter())
        .find(|d| d.severity == Severity::Error)
        .map(|d| d.message.trim_end_matches('.').to_string());
    format!(
        "{} «{}»{}",
        if labels.len() > 1 {
            "помилки на кроках"
        } else {
            "помилка на кроці"
        },
        labels.join("», «"),
        // saturate: a step without a message adds no text
        first.map(|m| format!(" — {m}")).unwrap_or_default()
    )
}

/// Current status of a month in `closing.month.list`: as [`month_status`], and `before_start` for a
/// month before the start of accounting that has no valid or stale closing.
fn month_status_from(
    ctx: &ReadCtx<'_>,
    org: &Id,
    period: Period,
    row: Option<&PeriodRow>,
    start: Option<NaiveDate>,
) -> Result<MonthStatus> {
    let status = month_status(ctx, org, row)?;
    Ok(match start {
        Some(start) if status == MonthStatus::Open && period < Period::of(start) => {
            MonthStatus::BeforeStart
        }
        _ => status,
    })
}

/// Current status of a month.
pub(crate) fn month_status(
    ctx: &ReadCtx<'_>,
    org: &Id,
    row: Option<&PeriodRow>,
) -> Result<MonthStatus> {
    match row {
        Some(r) if r.state == ClosingState::Closed => {
            Ok(if staleness_of(ctx, org, r)?.is_current() {
                MonthStatus::Closed
            } else {
                MonthStatus::NeedsReclose
            })
        }
        _ => Ok(MonthStatus::Open),
    }
}

/// What has changed in the inputs of the recorded closing `row` since it was saved: the input
/// fingerprint and the norms of its stamp ([`super::fingerprint::staleness`]). A closing stores
/// both ([`save_row`] with [`Kept`]); a closed row without them is a database defect, not a month
/// to be compared only partly.
pub(crate) fn staleness_of(ctx: &ReadCtx<'_>, org: &Id, row: &PeriodRow) -> Result<Staleness> {
    Ok(stalenesses_of(ctx, org, &[row])?.remove(0))
}

/// [`staleness_of`] for each recorded closing in `rows`, in the same order; the inputs of all of
/// them come from one read of the ledger ([`super::fingerprint::stalenesses`]), so the closed
/// months of a year cost about as much as one month, not one each.
pub(crate) fn stalenesses_of(
    ctx: &ReadCtx<'_>,
    org: &Id,
    rows: &[&PeriodRow],
) -> Result<Vec<Staleness>> {
    let mut kept = Vec::with_capacity(rows.len());
    for row in rows {
        let (Some(fingerprint), Some(analytics), Some(norms), Some(versions)) = (
            row.fingerprint.as_deref(),
            row.analytics.as_deref(),
            row.norms.as_deref(),
            row.versions.as_deref(),
        ) else {
            return Err(Error::internal(format!(
                "pri_core_closing_periods: the closing of {} keeps no fingerprint of its inputs, no stamp of its norms or no versions of its steps",
                row.period
            )));
        };
        kept.push(super::fingerprint::KeptClosing {
            period: row.period,
            fingerprint,
            analytics,
            norms,
            versions,
        });
    }
    stalenesses(ctx, org, &kept)
}

/// [`month_status`] of each row in `rows`, in the same order; the closed ones are compared with the
/// current inputs in one read of the ledger ([`stalenesses_of`]).
pub(crate) fn month_statuses(
    ctx: &ReadCtx<'_>,
    org: &Id,
    rows: &[&PeriodRow],
) -> Result<Vec<MonthStatus>> {
    let closed: Vec<&PeriodRow> = rows
        .iter()
        .copied()
        .filter(|r| r.state == ClosingState::Closed)
        .collect();
    let mut stale = stalenesses_of(ctx, org, &closed)?.into_iter();
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        out.push(if row.state != ClosingState::Closed {
            MonthStatus::Open
        } else if stale
            .next()
            .ok_or_else(|| Error::internal("a closed month without its staleness"))?
            .is_current()
        {
            MonthStatus::Closed
        } else {
            MonthStatus::NeedsReclose
        });
    }
    Ok(out)
}

/// Whether every closed month in `periods` keeps its regulated figures according to the regulated
/// fingerprint ([`regulated_statuses`]). A month that «потребує перезакриття» only because of its
/// analytics (`ANALYTICS_ONLY`) therefore counts as current, and the approved statements of a
/// period that includes it do not go stale. A period that is not a closed month is not current.
pub fn regulated_current(ctx: &ReadCtx<'_>, org: &Id, periods: &[Period]) -> Result<bool> {
    if periods.is_empty() {
        return Ok(true);
    }
    let rows = load_rows(ctx, org)?;
    let picked: Vec<&PeriodRow> = rows
        .iter()
        .filter(|r| periods.contains(&r.period))
        .collect();
    if picked.len() != periods.len() {
        return Ok(false);
    }
    Ok(regulated_statuses(ctx, org, &picked)?
        .into_iter()
        .all(|s| s == MonthStatus::Closed))
}

/// Whether what the closing step `step` wrote for the closed month `period` still answers the
/// books: nothing the closing read has changed, and the program computes this step as it did then.
/// Another step the program added or corrected makes the month «потребує перезакриття»
/// ([`month_state`]), but changes nothing this step has written.
pub fn step_result_current(
    ctx: &ReadCtx<'_>,
    org: &Id,
    period: Period,
    step: &str,
) -> Result<bool> {
    let rows = load_rows(ctx, org)?;
    let Some(row) = rows
        .iter()
        .find(|r| r.period == period && r.state == ClosingState::Closed)
    else {
        return Ok(false);
    };
    let stale = staleness_of(ctx, org, row)?;
    Ok(!stale.inputs
        && !stale.analytics
        && stale.norms.is_empty()
        && stale.steps.iter().all(|s| s.step != step))
}

/// [`month_statuses`] by the regulated fingerprint: a closed month whose analytics alone changed
/// (`ANALYTICS_ONLY`) is `Closed`. This is what the closing gate and the statement approval gate
/// judge (`engine.closed_month_is_current`); the screens show such a month as «потребує
/// перезакриття» with its cause ([`month_statuses`]).
pub(crate) fn regulated_statuses(
    ctx: &ReadCtx<'_>,
    org: &Id,
    rows: &[&PeriodRow],
) -> Result<Vec<MonthStatus>> {
    let closed: Vec<&PeriodRow> = rows
        .iter()
        .copied()
        .filter(|r| r.state == ClosingState::Closed)
        .collect();
    let mut stale = stalenesses_of(ctx, org, &closed)?.into_iter();
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        out.push(if row.state != ClosingState::Closed {
            MonthStatus::Open
        } else if stale
            .next()
            .ok_or_else(|| Error::internal("a closed month without its staleness"))?
            .regulated_current()
        {
            MonthStatus::Closed
        } else {
            MonthStatus::NeedsReclose
        });
    }
    Ok(out)
}

/// A recorded closing (or closing attempt) of a month, for the closing journal.
#[derive(Debug, Clone)]
pub struct JournalEntry {
    pub period: Period,
    pub status: MonthStatus,
    pub failed: bool,
    pub doc_id: Option<Id>,
    pub ran_at: String,
    pub steps: Vec<StepResult>,
}

/// Recorded closings of the months `from..=to` (reopened months are omitted).
pub fn journal(ctx: &ReadCtx<'_>, org: &Id, from: Period, to: Period) -> Result<Vec<JournalEntry>> {
    let rows: Vec<PeriodRow> = load_rows(ctx, org)?
        .into_iter()
        .filter(|r| r.period >= from && r.period <= to && r.state != ClosingState::Reopened)
        .collect();
    let statuses = month_statuses(ctx, org, &rows.iter().collect::<Vec<_>>())?;
    let mut out = Vec::new();
    for (row, status) in rows.into_iter().zip(statuses) {
        out.push(JournalEntry {
            period: row.period,
            status,
            failed: row.state == ClosingState::Failed,
            doc_id: row.doc_id,
            ran_at: row.ran_at,
            steps: row.steps,
        });
    }
    Ok(out)
}

/// Dry run of a month closing (`closing.month.preview`): every step runs and its movements are
/// shown, but nothing is saved.
pub fn preview_month(ctx: &mut WriteCtx<'_>, org: &Id, period: Period) -> Result<MonthReport> {
    ensure_org(ctx, org)?;
    check_after_start(ctx, org, period)?;
    check_sequence(ctx, org, period)?;
    let run = ctx.probe(|c| run_month(c, org, period, true))?;
    let row = load_row(ctx, org, period)?;
    let status = month_status(ctx, org, row.as_ref())?;
    Ok(MonthReport {
        org: *org,
        period,
        label: period_title(period),
        closed: false,
        preview: true,
        status,
        doc_id: row.and_then(|r| r.doc_id),
        lock_date: ctx.lock_date(org)?,
        error: run.failed.then(|| failure_text(period, &run.steps)),
        steps: run.steps,
    })
}

/// Writes each step's result into the table part of the closing document, so the document form
/// shows it (the step movements stay in place).
fn record_steps(ctx: &mut WriteCtx<'_>, doc_id: &Id, steps: &[StepResult]) -> Result<()> {
    let doc = ctx.document(doc_id)?;
    let count = |s: &StepResult, sev: Severity| {
        // saturate: a step's diagnostic count is far below `i64::MAX`
        i64::try_from(s.diagnostics.iter().filter(|d| d.severity == sev).count()).unwrap_or(0)
    };
    let rows: Vec<StepRow> = steps
        .iter()
        .map(|s| StepRow {
            code: Some(s.code.clone()),
            label: Some(s.label.clone()),
            status: Some(s.status),
            movements: Some(s.movements),
            warnings: Some(count(s, Severity::Warning)),
            errors: Some(count(s, Severity::Error)),
        })
        .collect();
    let mut tables = doc.tables.clone();
    write_steps(&mut tables, rows);
    ctx.update_system_document_body(doc_id, doc.header.clone(), tables, doc.totals.clone())?;
    Ok(())
}

/// Closes a month (`closing.month.close`). If a step fails, only the attempt is saved and the
/// report explains why.
pub fn close_month(
    ctx: &mut WriteCtx<'_>,
    org: &Id,
    period: Period,
    lock: bool,
) -> Result<MonthReport> {
    close_month_with(ctx, org, period, lock, PreviousMonth::Unchecked)
}

/// Whether the month preceding the one being closed still needs a staleness check.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PreviousMonth {
    /// The closing checks it.
    Unchecked,
    /// The caller has just found it current ([`check_year`] for the first month of
    /// [`close_year`] and of the task `closing.year.close`): its staleness, a reading of the
    /// ledger, is not read twice.
    Checked,
}

/// [`close_month`] with the month before `period` checked or not ([`PreviousMonth`]).
pub(crate) fn close_month_with(
    ctx: &mut WriteCtx<'_>,
    org: &Id,
    period: Period,
    lock: bool,
    previous: PreviousMonth,
) -> Result<MonthReport> {
    // A month a task of somebody else reserves (the closing of a year) is closed by that task.
    crate::platform::steps::guard_month(ctx, org, period, "закрити")?;
    use store::perf::span;
    let started = std::time::Instant::now();
    // Times each phase for the log of a long closing (closing a full database on a slow machine
    // comes close to the minute the client waits).
    let mut phases = crate::platform::closing::ClosingPhases::default();
    let checks = span("closing:checks");
    ensure_org(ctx, org)?;
    check_after_start(ctx, org, period)?;
    check_begun(ctx, period)?;
    check_sequence(ctx, org, period)?;
    if previous == PreviousMonth::Unchecked {
        check_previous_actual(ctx, org, period)?;
    }
    drop(checks);
    phases.checks = started.elapsed();
    let mut failed_steps: Option<Vec<StepResult>> = None;
    let result = ctx.savepoint(|c| {
        let mark = std::time::Instant::now();
        let run = run_month(c, org, period, lock)?;
        phases.steps = mark.elapsed();
        if run.failed {
            failed_steps = Some(run.steps);
            return Err(Error::business("closing failed"));
        }
        let mark = std::time::Instant::now();
        let kept = span("closing:fingerprint").run(|| Kept::now(c, org, period))?;
        phases.fingerprint = mark.elapsed();
        let final_lock = if lock {
            Some(
                run.original_lock
                    // saturate: no lock date: the last day of the month
                    .map_or(period.last_day(), |l| l.max(period.last_day())),
            )
        } else {
            run.original_lock
        };
        if c.lock_date(org)? != final_lock {
            c.set_period_lock(org, final_lock)?;
        }
        save_row(
            c,
            org,
            period,
            ClosingState::Closed,
            Some(crate::typed::Ref::new(run.doc_id)),
            Some(&kept),
            &run.steps,
            lock,
        )?;
        span("closing:record").run(|| record_steps(c, &run.doc_id, &run.steps))?;
        let mark = std::time::Instant::now();
        let snapshot =
            span("closing:snapshot").run(|| super::impact::take_snapshot(c, org, period))?;
        phases.snapshot = mark.elapsed();
        let snapshot = serde_json::to_string(&snapshot)?;
        crate::platform::write_guard::platform_write(|| {
            c.conn().execute(
                "UPDATE pri_core_closing_periods SET snapshot = ?3 WHERE org_id = ?1 AND period = ?2",
                rusqlite::params![org, period, snapshot],
            )
        })?;
        // The rules in force when the month was closed.
        span("closing:stamp").run(|| c.stamp_rule_set(org, period))?;
        // The month's verdict: its inputs were computed in full after the last write of its inputs
        // (the steps). The writes the closing has made since (its row, document and snapshot) are
        // not inputs; the verification mode checks this at the seal. The verdict is queued here,
        // after those writes: a change that the transaction notes later stops it from being kept
        // ([`super::verdicts::keep_after_seal`]), and a dry run never reaches the seal. The earlier
        // closed months are judged when read ([`super::verdicts`]).
        super::verdicts::keep_after_seal(c, org, &[(period, &kept.full)]);
        c.notify(crate::audit::AuditEntity::Closing, org, ClosingState::Closed.code());
        Ok((run.doc_id, run.steps))
    });
    phases.log(org, period, started.elapsed());
    match result {
        Ok((doc_id, steps)) => Ok(MonthReport {
            org: *org,
            period,
            label: period_title(period),
            closed: true,
            preview: false,
            status: MonthStatus::Closed,
            doc_id: Some(doc_id),
            lock_date: ctx.lock_date(org)?,
            error: None,
            steps,
        }),
        Err(e) => {
            let Some(steps) = failed_steps else {
                return Err(e);
            };
            let row = load_row(ctx, org, period)?;
            // A failed re-closing keeps the previous closing intact.
            if !row
                .as_ref()
                .is_some_and(|r| r.state == ClosingState::Closed)
            {
                let doc_id = existing_document(ctx, org, period)?.map(|d| d.id);
                save_row(
                    ctx,
                    org,
                    period,
                    ClosingState::Failed,
                    doc_id.map(crate::typed::Ref::new),
                    None,
                    &steps,
                    lock,
                )?;
                ctx.notify(
                    crate::audit::AuditEntity::Closing,
                    org,
                    ClosingState::Failed.code(),
                );
            }
            let status = month_status(ctx, org, row.as_ref())?;
            Ok(MonthReport {
                org: *org,
                period,
                label: period_title(period),
                closed: false,
                preview: false,
                status,
                doc_id: row.and_then(|r| r.doc_id),
                lock_date: ctx.lock_date(org)?,
                error: Some(failure_text(period, &steps)),
                steps,
            })
        }
    }
}

/// Reopens a month (`closing.month.reopen`): unposts the closing of `period` and of every later
/// closed month, removes their rule set stamps (the rules in force apply to them in full again)
/// and moves the period lock before `period`.
pub fn reopen_month(ctx: &mut WriteCtx<'_>, org: &Id, period: Period) -> Result<ReopenReport> {
    ensure_org(ctx, org)?;
    crate::platform::steps::guard_month(ctx, org, period, "відкрити")?;
    let rows = load_rows(ctx, org)?;
    if !rows
        .iter()
        .any(|r| r.period == period && r.state == ClosingState::Closed)
    {
        return Err(Error::business(format!(
            "{} не закрито: відкривати нічого",
            period_title(period)
        )));
    }
    let lock = ctx.lock_date(org)?;
    if lock.is_some_and(|l| l >= period.first_day()) {
        ctx.set_period_lock(org, Some(kernel::dates::prev_day(period.first_day())))?;
    }
    let mut reopened: Vec<Period> = Vec::new();
    for row in rows
        .iter()
        .rev()
        .filter(|r| r.period >= period && r.state == ClosingState::Closed)
    {
        if let Some(doc_id) = row.doc_id
            && ctx.document_opt(&doc_id)?.is_some()
        {
            ctx.unpost_document(&doc_id)?;
            // The reopened month no longer has this closing's lock date, so the draft does not say
            // «Встановлено дату заборони змін».
            let doc = ctx.document(&doc_id)?;
            let mut header = doc.header.clone();
            mark_unlocked(&mut header);
            ctx.update_system_document_body(
                &doc_id,
                header,
                doc.tables.clone(),
                doc.totals.clone(),
            )?;
        }
        let steps: Vec<StepResult> = applicable_steps(ctx, row.period)
            .iter()
            .map(|s| pending(s.as_ref()))
            .collect();
        save_row(
            ctx,
            org,
            row.period,
            ClosingState::Reopened,
            row.doc_id.map(crate::typed::Ref::new),
            None,
            &steps,
            false,
        )?;
        ctx.unstamp_rule_set(org, row.period)?;
        reopened.push(row.period);
    }
    reopened.reverse();
    ctx.notify(
        crate::audit::AuditEntity::Closing,
        org,
        ClosingState::Reopened.code(),
    );
    Ok(ReopenReport {
        reopened,
        lock_date: ctx.lock_date(org)?,
    })
}

/// Closing status of every month of a year (`closing.month.list`), without the steps. Module rules
/// read it by the year of a date; a year outside `1..=9999` is an error on the `year` field.
pub fn status(ctx: &ReadCtx<'_>, org: &Id, year: i32) -> Result<StatusReport> {
    let year = Year::new(year).map_err(|e| Error::field("year", e.to_string()))?;
    status_of(ctx, org, year, false)
}

/// Closing status of every month of a year, with each month's steps if `steps` is set. It leaves
/// out the commands of the closing screen (`availableActions` is empty, there are no notes about a
/// stopped plan): the rules and the review read only the statuses, and the commands are judged by
/// the closing plan ([`super::plan`]), which may read the staleness of an earlier year.
pub fn status_of(ctx: &ReadCtx<'_>, org: &Id, year: Year, steps: bool) -> Result<StatusReport> {
    status_of_months(ctx, org, year, steps, None, Reader::Rules)
}

/// [`status_of`] for the closing screen (`closing.month.list`): with the commands of the months
/// and of the year and the notes of a stopped plan.
pub fn screen_status(ctx: &ReadCtx<'_>, org: &Id, year: Year, steps: bool) -> Result<StatusReport> {
    status_of_months(ctx, org, year, steps, None, Reader::Screen)
}

/// The closing status of month `period` of `year` with its steps: the same as that month in
/// [`status_of`] for the year, but without comparing the other closed months of the year with the
/// ledger and without the screen commands.
pub fn month_state(ctx: &ReadCtx<'_>, org: &Id, year: Year, period: Period) -> Result<MonthState> {
    month_of(ctx, org, year, period, Reader::Rules)
}

/// [`month_state`] for the closing screen (`closing.month.get`): with its commands.
pub fn screen_month_state(
    ctx: &ReadCtx<'_>,
    org: &Id,
    year: Year,
    period: Period,
) -> Result<MonthState> {
    month_of(ctx, org, year, period, Reader::Screen)
}

fn month_of(
    ctx: &ReadCtx<'_>,
    org: &Id,
    year: Year,
    period: Period,
    reader: Reader,
) -> Result<MonthState> {
    status_of_months(ctx, org, year, true, Some(period), reader)?
        .months
        .into_iter()
        .find(|m| m.period == period)
        .ok_or_else(|| Error::internal("місяць року без стану закриття"))
}

/// Who is reading the closing statuses: the rules and the review read only the statuses; the
/// closing screen also reads the month and year commands and the notes of a stopped plan.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Reader {
    Rules,
    Screen,
}

/// [`status_of`], limited to the month `only` if given. The closed months are compared with the
/// ledger together ([`stalenesses_of`]: one read of the ledger for the year), and every month's
/// commands are judged from rows read once.
fn status_of_months(
    ctx: &ReadCtx<'_>,
    org: &Id,
    year: Year,
    steps: bool,
    only: Option<Period>,
    reader: Reader,
) -> Result<StatusReport> {
    // Marks the read of month states for a judgement that uses them (a remembered read of a signal,
    // `platform::verdict::capture`). Whether a closed month is current depends on every input of
    // its books, so the state depends on any change of the organization (`AnyOfOrg`), not on what
    // the closing machinery reads to compute it.
    let _class = any_of_org(ctx);
    let screen = reader == Reader::Screen;
    ensure_org(ctx, org)?;
    let rows = load_rows(ctx, org)?;
    let books = Closings::read(ctx, org, &rows)?;
    let shown = |period: Period| only.is_none_or(|p| p == period);
    let periods: Vec<Period> = year
        .first_period()
        .through(year.last_period())
        .filter(|p| shown(*p))
        .collect();
    // The command plans read the same stalenesses.
    let mut plan = screen
        // now: today only serves the plan's «the month has begun» guard (it is compared, nothing is
        // read as of that date)
        .then(|| super::plan::Books::with(org, &rows, books.start, ctx.today(), books.lock_date));
    let months = month_states(
        ctx,
        org,
        &books,
        &periods,
        MonthsOf {
            steps,
            one: only.is_some(),
            plan: plan.as_mut().map(|p| (p, year)),
        },
    )?;
    let available_actions = match plan.as_mut() {
        Some(plan) => vec![crate::actions::AvailableAction::of(
            ACTION_CLOSE_YEAR,
            refusal(check_year(ctx, plan, year).map(|_| ()))?,
        )],
        None => Vec::new(),
    };
    Ok(StatusReport {
        org: *org,
        year: year.get(),
        lock_date: books.lock_date,
        accounting_start: books.start,
        last_closed: books.last_closed,
        counts: YearCounts::of(&months),
        months,
        available_actions,
        processors: crate::platform::closing::year_processors(ctx.app().closing_steps()),
    })
}

/// The closing states of the months `first..=last`, across any years (the «Закриття» signals). The
/// states are the same as [`status_of`] gives for their years, but the closing rows, the kept
/// verdicts and the ledger are read once for all of them, not once per year (a light signal over
/// the months since the start of accounting reads each closed month once).
pub fn states_of(
    ctx: &ReadCtx<'_>,
    org: &Id,
    first: Period,
    last: Period,
) -> Result<Vec<MonthState>> {
    // Marks the read of month states for a judgement that uses them (a remembered read of a signal,
    // `platform::verdict::capture`). Whether a closed month is current depends on every input of
    // its books, so the state depends on any change of the organization (`AnyOfOrg`), not on what
    // the closing machinery reads to compute it.
    let _class = any_of_org(ctx);
    ensure_org(ctx, org)?;
    if first > last {
        return Ok(Vec::new());
    }
    let rows = load_rows(ctx, org)?;
    let books = Closings::read(ctx, org, &rows)?;
    let periods: Vec<Period> = first.through(last).collect();
    month_states(
        ctx,
        org,
        &books,
        &periods,
        MonthsOf {
            steps: false,
            one: false,
            plan: None,
        },
    )
}

/// An organization's recorded closings and what each of their months is judged against.
struct Closings<'r> {
    rows: &'r [PeriodRow],
    lock_date: Option<NaiveDate>,
    start: Option<NaiveDate>,
    /// The closed months, in order.
    closed: Vec<Period>,
    last_closed: Option<Period>,
}

impl<'r> Closings<'r> {
    fn read(ctx: &ReadCtx<'_>, org: &Id, rows: &'r [PeriodRow]) -> Result<Self> {
        let closed: Vec<Period> = rows
            .iter()
            .filter(|r| r.state == ClosingState::Closed)
            .map(|r| r.period)
            .collect();
        Ok(Self {
            rows,
            lock_date: ctx.lock_date(org)?,
            start: accounting_start(ctx, org)?,
            last_closed: closed.last().copied(),
            closed,
        })
    }
}

/// How [`month_states`] judges the months: with their steps; `one` for a single month
/// (`closing.month.get`: the entries of its steps); `plan` for the commands of the year's closing
/// screen, based on the closing plan.
struct MonthsOf<'p, 'r> {
    steps: bool,
    one: bool,
    plan: Option<(&'p mut super::plan::Books<'r>, Year)>,
}

/// The states of the months `periods`; the closed ones are compared with the ledger together
/// ([`stalenesses_of`]).
fn month_states(
    ctx: &ReadCtx<'_>,
    org: &Id,
    books: &Closings<'_>,
    periods: &[Period],
    how: MonthsOf<'_, '_>,
) -> Result<Vec<MonthState>> {
    let MonthsOf {
        steps: with_steps,
        one,
        mut plan,
    } = how;
    let Closings {
        rows,
        lock_date,
        start,
        ref closed,
        last_closed,
    } = *books;
    // The closed months shown, compared with the ledger in one reading.
    let closed_rows: Vec<&PeriodRow> = rows
        .iter()
        .filter(|r| r.state == ClosingState::Closed && periods.contains(&r.period))
        .collect();
    let mut stalenesses: std::collections::HashMap<Period, Staleness> = closed_rows
        .iter()
        .map(|r| r.period)
        .zip(stalenesses_of(ctx, org, &closed_rows)?)
        .collect();
    if let Some((plan, year)) = plan.as_mut() {
        plan.stale.seed(
            year.get(),
            !one,
            stalenesses.iter().map(|(p, s)| (*p, !s.is_current())),
        );
    }
    let opened_by = if plan.is_some() {
        super::plan::opened_by(ctx, org)?
    } else {
        None
    };
    let left = super::after_update::left(ctx, org)?;
    let refused = super::trial::refused(rows)?;
    let opened_again = super::after_update::opened_again(ctx, org, rows)?;
    let mut user = None;
    let mut months = Vec::new();
    for &period in periods {
        let row = rows.iter().find(|r| r.period == period);
        let (status, stale) = match row {
            Some(r) if r.state == ClosingState::Closed => {
                let stale = stalenesses
                    .remove(&period)
                    .ok_or_else(|| Error::internal("a closed month without its staleness"))?;
                if stale.is_current() {
                    (MonthStatus::Closed, None)
                } else {
                    (MonthStatus::NeedsReclose, Some(stale))
                }
            }
            _ => (month_status_from(ctx, org, period, row, start)?, None),
        };
        let opened = if status == MonthStatus::Open {
            super::plan::opened_note(opened_by.as_ref(), period)
        } else {
            None
        };
        let note = match (&stale, &left) {
            _ if opened.is_some() => opened.map(|(short, text)| MonthNote { short, text }),
            // The program did not close the months again after an update: why, on each of them.
            (Some(stale), _)
                if !stale.inputs && refused.as_ref().is_some_and(|(first, _)| period >= *first) =>
            {
                refused.as_ref().map(|(_, l)| MonthNote {
                    short: "Програма не перезакрила".into(),
                    text: l.reason.clone(),
                })
            }
            (Some(stale), _) => {
                let user = match &mut user {
                    Some(u) => u,
                    None => user.insert(super::after_update::user_norms(ctx)?),
                };
                Some(stale_note(ctx, stale, user, period))
            }
            (None, Some(l)) if status == MonthStatus::Open && period >= l.period => {
                Some(MonthNote {
                    short: "Лишено бухгалтерові".into(),
                    // Elsewhere the reason continues «ТОВ «Альфа», вересень 2026: …»; standing
                    // alone, it is a separate sentence.
                    text: upper_first(&l.reason),
                })
            }
            (None, _) if status == MonthStatus::Open => {
                opened_again.note(period).map(|text| MonthNote {
                    short: "Відкрила програма".into(),
                    text,
                })
            }
            _ => None,
        };
        // The steps have run: the closing or a failed attempt recorded them (a reopened month
        // starts over, and a preview records nothing).
        let ran = row.filter(|r| r.state != ClosingState::Reopened && !r.steps.is_empty());
        let mut steps = match row {
            Some(r) if r.state != ClosingState::Reopened => r.steps.clone(),
            _ if status == MonthStatus::BeforeStart => Vec::new(),
            _ => applicable_steps(ctx, period)
                .iter()
                .map(|s| pending(s.as_ref()))
                .collect(),
        };
        if with_steps {
            super::applicability::mark(ctx, org, period, &mut steps)?;
            // For a single month (`closing.month.get`), takes the step entries from its closing
            // document; the response of `closing.month.close` names only the month.
            if one
                && let Some(doc) = ran.and_then(|r| r.doc_id)
                && ctx.document_opt(&doc)?.is_some()
            {
                for s in &mut steps {
                    s.entries = step_entries(ctx, &doc, &s.code)?;
                }
            }
        }
        // A month that has not begun cannot be closed ([`check_begun`]).
        let can_close = status != MonthStatus::BeforeStart
            && period.first_day() <= ctx.today()
            && match last_closed {
                None => true,
                Some(last) => period == last || period == last.next(),
            };
        let available_actions = match plan.as_mut() {
            Some((plan, _)) => month_actions(ctx, plan, start, closed, period, status)?,
            None => Vec::new(),
        };
        months.push(MonthState {
            period,
            label: period_title(period),
            status,
            lock_date,
            doc_id: row.and_then(|r| r.doc_id),
            closed_at: row
                .filter(|r| r.state == ClosingState::Closed)
                .map(|r| r.ran_at.clone()),
            failed: row.is_some_and(|r| r.state == ClosingState::Failed),
            can_close,
            can_reopen: matches!(status, MonthStatus::Closed | MonthStatus::NeedsReclose),
            available_actions,
            close_notice: not_ended_notice(ctx, period),
            note,
            diagnosed: ran.is_some(),
            diagnosed_at: ran.map(|r| r.ran_at.clone()),
            summary: StepSummary::of(&steps),
            steps: with_steps.then_some(steps),
        });
    }
    Ok(months)
}

/// `availableActions` id of the month preview (`closing.month.preview`).
pub const ACTION_PREVIEW: &str = "preview";
/// `availableActions` id of closing a month: `closing.month.close`, run on the earlier open months
/// of the year too, in order.
pub const ACTION_CLOSE: &str = "close";
/// `availableActions` id of reopening a month (`closing.month.reopen`).
pub const ACTION_REOPEN: &str = "reopen";
/// `availableActions` id of closing the year (`closing.year.close`).
pub const ACTION_CLOSE_YEAR: &str = "closeYear";

/// A month's commands with the rejections from the methods themselves: the preview follows the
/// rules of [`preview_month`]; closing follows the month's closing plan ([`super::plan`]: enabled
/// only when every step of the plan that the server runs can run); reopening requires a closed
/// month.
///
/// `start` is the start of accounting and `closed` the closed months in order, as
/// [`check_after_start`] and [`check_sequence`] read them.
fn month_actions(
    ctx: &ReadCtx<'_>,
    books: &mut super::plan::Books<'_>,
    start: Option<NaiveDate>,
    closed: &[Period],
    period: Period,
    status: MonthStatus,
) -> Result<Vec<crate::actions::AvailableAction>> {
    use crate::actions::AvailableAction;
    let after_start = || after_start(start, period, || Ok(closed.contains(&period)));
    let preview = refusal(after_start().and_then(|()| sequence(closed, period)))?;
    let close = super::plan::close_refusal(ctx, books, period)?;
    let reopen = (!matches!(status, MonthStatus::Closed | MonthStatus::NeedsReclose))
        .then(|| format!("{} не закрито: відкривати нічого", period_title(period)));
    Ok(vec![
        AvailableAction::of(ACTION_PREVIEW, preview),
        AvailableAction::of(ACTION_CLOSE, close),
        AvailableAction::of(ACTION_REOPEN, reopen),
    ])
}

/// Checks whether the year can be closed now (`closing.year.close`): not before the start of
/// accounting, months in order, December has begun. Returns the first month to close and the first
/// month of accounting.
fn check_year(
    ctx: &ReadCtx<'_>,
    books: &mut super::plan::Books<'_>,
    year: Year,
) -> Result<(Period, Option<Period>)> {
    let january = year.first_period();
    let december = year.last_period();
    let closed = books.closed.clone();
    let accounting = books.start.map(Period::of);
    if let Some(first) = accounting
        && first > december
        && !closed.iter().any(|p| p.year() == year.get())
    {
        return Err(Error::business(format!(
            "{year} рік — до початку обліку ({}): закривати його не потрібно",
            first.label_ua()
        )));
    }
    let start = match closed.last() {
        // saturate: no start of the books: the books begin in January
        None => accounting.map_or(january, |first| first.max(january)),
        Some(last) if *last >= december => december.next(),
        Some(last) => last.next(),
    };
    if start < january {
        return Err(Error::business(format!(
            "Місяці закриваються послідовно: спершу закрийте {}",
            start.label_ua()
        )));
    }
    // A year whose December has not begun cannot be closed, so the call is rejected before any
    // month closes (fresh-03: December and the year were once closed on 13 November).
    if december.first_day() > ctx.today() {
        return Err(Error::business(format!(
            "{year} рік ще не закінчився (сьогодні {}): грудень ще не настав, а закриття року записує амортизацію, курсові різниці на 31.12.{year}, фінансовий результат і списання сальдо рахунку 79 на рахунок 44 — події, яких ще не було (ст. 9 Закону № 996-XIV). Закривайте місяці в міру їх закінчення, а рік — після грудня",
            kernel::format_date_ua(ctx.today())
        )));
    }
    // Months after a month that «потребує перезакриття» are closed only after it is closed again
    // ([`check_previous_actual`]). The year closing then closes no month itself; the «Закрити
    // місяць» plan does.
    if start <= december
        && let Some(last) = closed.last().copied()
        && last.next() == start
        && books.stale_single(ctx, last)?
    {
        return Err(Error::business(format!(
            "{} потребує перезакриття, а наступні місяці закриваються лише після нього. Виберіть {} і натисніть «Закрити місяць»: програма покаже план і виконає його місяць за місяцем. Потім закрийте рік",
            period_title(last),
            december.label_ua()
        )));
    }
    Ok((start, accounting))
}

/// Closes the year (`closing.year.close`): closes every month of the year not yet closed (one by
/// one, starting after the last closed month) and runs the year-end checks, namely the module
/// checks (`app.year_close_check`, in registration order) and the check that the income, expense
/// and result accounts are closed on 31 December.
pub fn close_year(ctx: &mut WriteCtx<'_>, org: &Id, year: Year, lock: bool) -> Result<YearReport> {
    let (start, accounting) = year_start(ctx, org, year)?;
    // [`check_year`] found the month before `start` current, if it is closed
    let mut previous = PreviousMonth::Checked;
    let december = year.last_period();
    let mut months = Vec::new();
    let mut ok = true;
    if start <= december {
        for period in start.through(december) {
            let report = close_month_with(ctx, org, period, lock, previous)?;
            previous = PreviousMonth::Unchecked;
            let failed = !report.closed;
            months.push(report);
            if failed {
                ok = false;
                break;
            }
        }
    }
    year_report(ctx, org, year, accounting, months, ok)
}

/// The first month of `year` to close and the first month of accounting (`closing.year.close`,
/// its plan and the check before each of its steps): the refusals of [`check_year`].
pub(crate) fn year_start(
    ctx: &ReadCtx<'_>,
    org: &Id,
    year: Year,
) -> Result<(Period, Option<Period>)> {
    ensure_org(ctx, org)?;
    let rows = load_rows(ctx, org)?;
    // The lock date is not read: nothing in the plan's text here would name it.
    let mut books = super::plan::Books::with(
        org,
        &rows,
        accounting_start(ctx, org)?,
        // now: the plan's «the month has begun» guard (today is only compared, nothing is read as
        // of that date)
        ctx.today(),
        None,
    );
    check_year(ctx, &mut books, year)
}

/// Finishes the closing of `year` after its `months` (in order; `ok` means none failed) with the
/// year checks: those of the modules (`app.year_close_check`, in registration order) and the check
/// that the income, expense and result accounts are closed on 31 December.
pub(crate) fn year_report(
    ctx: &mut WriteCtx<'_>,
    org: &Id,
    year: Year,
    accounting: Option<Period>,
    months: Vec<MonthReport>,
    ok: bool,
) -> Result<YearReport> {
    let january = year.first_period();
    let december = year.last_period();
    let mut checks = Vec::new();
    if !ok && let Some(failed) = months.last() {
        checks.push(
            Notice::new(
                EngineClosingNotice::YearMonthFailed,
                format!(
                    "Рік не закрито: {} закрити не вдалося",
                    failed.period.label_ua()
                ),
            )
            .cause("Один із кроків закриття місяця завершився з помилкою")
            .into(),
        );
    }
    let closed = closed_periods(ctx, org)?;
    let first_closed = closed.iter().find(|p| p.year() == year.get()).copied();
    if ok {
        if let Some(first) = first_closed
            && first > january
        {
            checks.push(Diagnostic::from(Notice::new(
                EngineClosingNotice::YearStartedLater,
                if accounting == Some(first) {
                    format!(
                        "Облік у {year} році ведеться з {}: попередні місяці — до початку обліку",
                        period_genitive(first)
                    )
                } else {
                    format!(
                        "Облік у {year} році закривається з {}: попередні місяці не закривались",
                        period_genitive(first)
                    )
                },
            )));
        }
        for hook in ClosingHooks::year_checks(ctx.app()) {
            checks.extend(
                hook.item()
                    .check(ctx, org, january.first_day(), december.last_day())?,
            );
        }
        let result_rows = ctx.account_balance(
            org,
            &AccountQuery::new(""),
            MomentBound::end_of_day(december.last_day()),
        )?;
        let open: Vec<String> = result_rows
            .iter()
            .filter(|r| {
                // saturate: an empty code of an account has no class: «0», judged by no rule
                let c = r.account.chars().next().unwrap_or('0');
                (c == '7' || c == '9') && !r.net().is_zero()
            })
            .map(|r| r.account.clone())
            .collect();
        if open.is_empty() {
            checks.push(
                Notice::new(
                    EngineClosingNotice::YearResultClosed,
                    "Рахунки доходів і витрат та рахунок 79 на кінець року закрито",
                )
                .into(),
            );
        } else {
            checks.push(
                Notice::new(
                    EngineClosingNotice::YearResultNotClosed,
                    format!("На кінець року мають сальдо рахунки: {}", open.join(", ")),
                )
                .cause("Доходи, витрати та фінансовий результат мають бути закриті на 44")
                .into(),
            );
        }
    }
    // Keeps the verdicts of the year's months. Each month kept its own after its closing, but the
    // closings of the later months in the same transaction touch the class of closing documents of
    // any date (`fingerprint::core_inputs`: they may leave rows out of an earlier month), so only
    // the last verdict would survive. The inputs of every month this call closed are therefore
    // computed again after the last of them, in one read of the ledger.
    let closed_now: Vec<Period> = months
        .iter()
        .filter(|m| m.closed)
        .map(|m| m.period)
        .collect();
    if closed_now.len() > 1 {
        let inputs = super::fingerprint::full_inputs(&ctx.read(), org, &closed_now)?;
        let kept: Vec<(Period, &Inputs)> = closed_now.iter().copied().zip(&inputs).collect();
        super::verdicts::keep_after_seal(ctx, org, &kept);
    }
    let all_closed = closed.contains(&december);
    // Takes the steps of the last month closed by this call, otherwise those of the stored December
    // (none if December was never closed). A failed read is an error, not an empty list.
    let steps = match months.last() {
        Some(m) => m.steps.clone(),
        None => load_rows(ctx, org)?
            .into_iter()
            .find(|r| r.period == december)
            .map(|r| r.steps)
            // saturate: a step without a message adds no text
            .unwrap_or_default(),
    };
    Ok(YearReport {
        org: *org,
        year: year.get(),
        closed: all_closed && ok,
        months,
        steps,
        checks,
    })
}
