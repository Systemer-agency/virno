//! Runs the checks of «Перевірка обліку» through one path for the light review (`review.check`),
//! the heavy one (`review.recalculation.start`), one remark (`review.remark.get`) and the panel
//! (`review.attention.list`).
//!
//! For each registered check, in registry order: if the caller sees none of its subjects, it is not
//! counted; if it does not apply (the module, the dates in the code, the switch of the law, a
//! threshold without a version on `to`), the summary says why; otherwise it runs, a light one in a
//! read-only window ([`read_only`]: SQLite rejects a write by any path), in the scope of «Система»
//! (the review itself filters nothing). The core then finishes every remark it produced: the check,
//! the owner, the period, `requires`, the target, the deadline on the business date, the identity
//! and whether it may be marked ([`finish`]). Two remarks with one identity in a run get an ordinal
//! and cannot be marked ([`dedupe`]). The remarks the caller does not see are dropped before the
//! summary counts.

use std::collections::{BTreeMap, HashMap};

use chrono::{Datelike, NaiveDate};
use kernel::Id;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::ctx::{ReviewCtx, ReviewScope};
use super::deadline::{Deadline, DeadlineAction, DeadlineStatus};
use super::filter::{sees_check, sees_deadline, sees_remark};
use super::identity::{deadline_id, remark_id};
use super::registry::{DeadlineEntry, Entry, ReviewRegistry};
use super::remark::{Remark, RemarkId};
use super::{Identity, ReviewMeta, Subjects};
use crate::ctx::ReadCtx;
use crate::error::{Error, Result};
use crate::platform::access::AccessView;
use crate::platform::api::target::Target;
use crate::platform::closing::{Link, Severity};
use crate::platform::verdict::memo::Miss;

/// Which checks a call counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Weight {
    /// No dry run: reads a snapshot of the database without a write lock.
    Light,
    /// The core checks that use a dry run.
    Heavy,
}

impl ReviewMeta {
    /// Whether the check is counted by a call of `weight`.
    pub(crate) fn of_weight(&self, weight: Weight) -> bool {
        match weight {
            Weight::Light => !self.recalculation,
            Weight::Heavy => self.recalculation,
        }
    }
}

/// One check's counts after the permission filter.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "ReviewCheckSummary")]
pub struct CheckSummary {
    pub check: String,
    pub label: String,
    pub total: usize,
    /// Marked «це нормально» (none yet).
    pub marked: usize,
    /// `ERROR`, `WARNING`, `INFO` → count.
    pub by_severity: BTreeMap<String, usize>,
    /// Why the check does not apply to the organization and the period.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub not_applicable: Option<String>,
    /// The check did not run (a program error): what to do, in words for the user; its remarks are
    /// not in the response, but those of the other checks are.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub failed: Option<String>,
}

/// A check or a source of deadlines that did not run (a program error): its code and name, and what
/// to do, written for the user, without the internal message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[schemars(rename = "ReviewNotDone")]
pub struct NotDone {
    pub check: String,
    pub label: String,
    pub text: String,
}

/// The result of a run.
#[derive(Debug, Clone, Default)]
pub(crate) struct Ran {
    pub summary: Vec<CheckSummary>,
    pub remarks: Vec<Remark>,
    /// The rules whose facts a review of the run showed (`ReviewMeta::shows_rule`).
    pub shown: Vec<String>,
}

/// The business date and the caller of a run.
pub(crate) struct Caller<'v> {
    pub view: &'v AccessView,
    pub today: NaiveDate,
}

/// `YYYY-MM` of a date.
pub(crate) fn month_of(date: NaiveDate) -> String {
    format!("{:04}-{:02}", date.year(), date.month())
}

/// Why `meta` does not apply to `org` on `to` (`None` if it does): the manifest of its module, the
/// fixed dates in its code, the switch of the law, or a threshold without a version on that date.
pub(crate) fn not_applicable(
    read: &dyn crate::InteractiveReads,
    meta: &ReviewMeta,
    org: &Id,
    to: NaiveDate,
) -> Result<Option<String>> {
    if let Some(manifest) = read.app().manifest(&meta.owner)
        && let Some(profile) = read.profile_facts(org, to)?
        && let Some(reason) = manifest.not_applicable(profile.as_ref())
    {
        return Ok(Some(reason.to_string()));
    }
    if !meta.effective_on(to) {
        return Ok(Some(format!(
            "не діє на {}: межі дії перевірки {}",
            kernel::format_date_ua(to),
            range_text(&meta.legal_effective)
        )));
    }
    if let Some(switch) = &meta.in_force {
        let on = match read.norm_version(switch.code, to)? {
            None => false,
            Some(v) => v.value.trim() == "1",
        };
        if !on {
            return Ok(Some(format!(
                "не діє на {}: норма-перемикач «{}» не вмикає перевірку",
                kernel::format_date_ua(to),
                switch.code
            )));
        }
    }
    let registry = ReviewRegistry::of(read.app());
    for t in meta.thresholds {
        if registry.threshold_on(t.code, to).is_none() {
            return Ok(Some(format!(
                "не діє на {}: поріг «{}» не має версії на цю дату",
                kernel::format_date_ua(to),
                t.label
            )));
        }
    }
    Ok(None)
}

fn range_text(r: &crate::platform::integrity::DateRange) -> String {
    match (r.from, r.to) {
        (Some(f), Some(t)) => format!(
            "з {} по {}",
            kernel::format_date_ua(f),
            kernel::format_date_ua(t)
        ),
        (Some(f), None) => format!("з {}", kernel::format_date_ua(f)),
        (None, Some(t)) => format!("по {}", kernel::format_date_ua(t)),
        (None, None) => "без меж".to_string(),
    }
}

/// The start of the error message for a write inside a review.
const WRITE_IN_REVIEW: &str = "перевірка обліку";

/// Runs `f` with a read-only connection (`PRAGMA query_only`, the window of a posting): SQLite
/// rejects a write by any path (`ctx.read().conn()`, a helper, a method called by its name), and it
/// is reported as an internal error that names the check, even if `f` swallowed the rejection.
pub(crate) fn read_only<R>(
    read: &ReadCtx<'_>,
    code: &str,
    f: impl FnOnce() -> Result<R>,
) -> Result<R> {
    // The connection keys the window and counts the changes, it is not read: not an input of a
    // judgement (`verdict::capture::raw`).
    let conn = read.capture_key();
    // The fold buffer is written by the platform, not by the check, so it is flushed before the
    // count.
    crate::platform::ledger::folds::flush(conn)?;
    let refusals = crate::error::readonly_refusals();
    let changes = conn.total_changes();
    let result = {
        let _window = crate::posting::ReadOnlyWindow::enter(conn)?;
        f()
    };
    let tried = crate::error::readonly_refusals() != refusals;
    let wrote = conn.total_changes() != changes;
    let refused = |cause: Option<&Error>| {
        let cause = match cause {
            Some(e) => format!(" ({e})"),
            None => String::new(),
        };
        Error::internal(format!(
            "{WRITE_IN_REVIEW} «{code}» намагалася записати в базу даних: перевірка лише читає \
             дані і повертає зауваження{cause}"
        ))
    };
    match result {
        Err(Error::Internal(m)) if m.starts_with(WRITE_IN_REVIEW) => Err(Error::Internal(m)),
        Err(e) if tried || wrote || crate::posting::is_readonly_refusal(&e) => {
            Err(refused(Some(&e)))
        }
        Ok(_) if tried || wrote => Err(refused(None)),
        r => r,
    }
}

/// The target of a link.
pub(crate) fn target_of_link(link: &Link) -> Target {
    match link {
        Link::Document { id } => Target::Document { id: *id },
        Link::Report { code, params } => {
            let params: BTreeMap<String, Value> = match params {
                Value::Object(m) => m
                    .iter()
                    .filter(|(_, v)| {
                        matches!(v, Value::String(_) | Value::Number(_) | Value::Bool(_))
                    })
                    .map(|(k, v)| (k.clone(), v.clone()))
                    .collect(),
                Value::Null
                | Value::Bool(_)
                | Value::Number(_)
                | Value::String(_)
                | Value::Array(_) => BTreeMap::new(),
            };
            Target::Report {
                code: code.clone(),
                params: (!params.is_empty()).then_some(params),
                run: true,
            }
        }
        Link::Catalog { catalog_type, id } => Target::CatalogItem {
            catalog_type: catalog_type.clone(),
            id: *id,
        },
        Link::Policy { option } => crate::platform::api::target::Target::Settings(
            crate::platform::api::target::Settings::Accounting {
                option: Some(option.clone()),
            },
        ),
    }
}

/// `key` with the period added, for a review whose identity is per period.
fn with_period(key: Value, period: &str) -> Value {
    match key {
        Value::Object(mut m) => {
            if !m.contains_key("period") {
                m.insert("period".to_string(), json!(period));
            }
            Value::Object(m)
        }
        Value::Null => json!({ "period": period }),
        other @ (Value::Bool(_) | Value::Number(_) | Value::String(_) | Value::Array(_)) => {
            json!({ "key": other, "period": period })
        }
    }
}

/// Finishes a remark a check gave (see the module documentation).
pub(crate) fn finish(
    meta: &ReviewMeta,
    mut r: Remark,
    scope: &ReviewScope,
    today: NaiveDate,
) -> Result<Remark> {
    let core = meta.owner.as_str() == crate::platform::declare::ENGINE;
    // A remark from a source keeps the code of the source (a rule, a step, a form): the adapters of
    // the core and of the platform, and a gate rejection shown by a module (`Refusal`).
    let of_source = core || meta.adapter || r.adapted;
    if !of_source && !r.code.is_empty() && r.code != meta.code {
        return Err(Error::internal(format!(
            "перевірка обліку «{}» дала зауваження з кодом «{}»: код зауваження огляду модуля — код огляду",
            meta.code, r.code
        )));
    }
    // A module's review never blocks and never says `ERROR` of its own, since the types give it no
    // way to (`Remark::warning`, `Remark::info`); an `ERROR` is a gate rejection that the core
    // evaluated (`Refusal`) or a diagnostic of a source of a platform adapter (`Adapter`). This
    // check guards the core itself.
    if !of_source && (r.blocks.is_some() || r.severity == Severity::Error) {
        return Err(Error::internal(format!(
            "перевірка обліку «{}»: огляд модуля дав блокувальне зауваження чи ERROR",
            meta.code
        )));
    }
    if r.code.is_empty() || !of_source {
        r.code = meta.code.clone();
    }
    r.check = meta.code.clone();
    if r.label.is_empty() {
        r.label = meta.label.clone();
    }
    if r.owner.is_empty() {
        r.owner = meta.owner.clone();
    }
    if r.org.is_none() {
        r.org = Some(scope.org);
    }
    if r.period.is_none() {
        r.period = r.at.map(month_of);
    }
    // The right of a remark is the right of its check's source, set only here: a module names none
    // (the type has no setter); for the adapter of document warnings, it is the type of each
    // document.
    if !core || r.requires.is_empty() {
        r.requires = match meta.subjects.of_remark(r.object.as_ref()) {
            Some(codes) => codes,
            None => r.requires,
        };
    }
    if r.requires.is_empty() {
        return Err(Error::internal(format!(
            "перевірка обліку «{}»: зауваження без права, з яким його видно (право об'єкта — без об'єкта)",
            meta.code
        )));
    }
    if r.target.is_none() {
        r.target = r.link.as_ref().map(target_of_link);
    }
    if let Some(deadline) = r.deadline
        && today > deadline
    {
        r.overdue = true;
        if r.severity == Severity::Warning {
            r.severity = Severity::Error;
            let passed = format!(
                "Строк минув {} (сьогодні {})",
                kernel::format_date_ua(deadline),
                kernel::format_date_ua(today)
            );
            r.why = Some(match r.why.take() {
                Some(c) if !c.is_empty() => format!("{c}. {passed}"),
                Some(_) | None => passed,
            });
        }
    }
    if !core && meta.identity == Identity::PerPeriod {
        let period = match &r.period {
            Some(p) => p.clone(),
            None => month_of(scope.to),
        };
        r.key = with_period(r.key, &period);
    }
    r.id = RemarkId(remark_id(r.org, &r.check, &r.code, &r.key));
    r.markable = !meta.recalculation
        && r.blocks.is_none()
        && r.severity != Severity::Error
        && !r.program_defect
        && !r.key.is_null()
        && r.key.get("ordinal").is_none();
    Ok(r)
}

/// Two remarks with one identity in a run both get an ordinal in the key and cannot be marked, so a
/// new source with a clash hides nobody's remark. A clash is a defect in the key of an adapter:
/// test builds stop on it.
pub(crate) fn dedupe(remarks: &mut [Remark]) {
    let mut counts: HashMap<String, usize> = HashMap::new();
    for r in remarks.iter() {
        *counts.entry(r.id.0.clone()).or_default() += 1;
    }
    let mut seen: HashMap<String, usize> = HashMap::new();
    for r in remarks.iter_mut() {
        if counts.get(&r.id.0).is_some_and(|n| *n > 1) {
            debug_assert!(
                false,
                "перевірка обліку «{}»: два зауваження «{}» з одним ключем {}",
                r.check, r.code, r.key
            );
            let n = seen.entry(r.id.0.clone()).or_default();
            *n += 1;
            r.key = match r.key.take() {
                Value::Object(mut m) => {
                    m.insert("ordinal".to_string(), json!(*n));
                    Value::Object(m)
                }
                other @ (Value::Null
                | Value::Bool(_)
                | Value::Number(_)
                | Value::String(_)
                | Value::Array(_)) => json!({"key": other, "ordinal": *n}),
            };
            r.id = RemarkId(remark_id(r.org, &r.check, &r.code, &r.key));
            r.markable = false;
        }
    }
}

/// Counts the remarks of the checks that ran, by check (the summary after the filter).
/// What became of one check of a run.
enum Checked {
    Ran,
    NotApplicable(String),
    /// It failed (an error of the check or of its module, or a write rejected in its read-only
    /// window): its remarks are not returned, the others are.
    Failed,
}

/// The text for the user about a check that failed: what to do, without the internal message.
pub(crate) const FAILED: &str = "Перевірку не виконано через помилку програми: решта перевірок виконана. Повідомте про проблему (Ctrl+Shift+B)";

fn summarize(entries: &[(&ReviewMeta, Checked)], remarks: &[Remark]) -> Vec<CheckSummary> {
    entries
        .iter()
        .map(|(meta, checked)| {
            let (not_applicable, failed) = match checked {
                Checked::Ran => (None, None),
                Checked::NotApplicable(reason) => (Some(reason.clone()), None),
                Checked::Failed => (None, Some(FAILED.to_string())),
            };
            let mine: Vec<&Remark> = remarks.iter().filter(|r| r.check == meta.code).collect();
            let mut by_severity: BTreeMap<String, usize> = BTreeMap::new();
            for r in &mine {
                let code = match r.severity {
                    Severity::Error => "ERROR",
                    Severity::Warning => "WARNING",
                    Severity::Info => "INFO",
                };
                *by_severity.entry(code.to_string()).or_default() += 1;
            }
            CheckSummary {
                check: meta.code.clone(),
                label: meta.label.clone(),
                total: mine.len(),
                marked: 0,
                by_severity,
                not_applicable,
                failed,
            }
        })
        .collect()
}

/// Runs the checks of `weight` that `select` picks for `scope` (see the module documentation);
/// `only_code` narrows a core check to one code (`review.remark.get`). A light review of every code
/// is a remembered read (`super::kept::check`, Memo): the stored remarks while no class of its
/// input changed, otherwise it runs now.
pub(crate) fn run_checks(
    read: &ReadCtx<'_>,
    caller: &Caller<'_>,
    scope: &ReviewScope,
    weight: Weight,
    select: &dyn Fn(&ReviewMeta) -> bool,
    only_code: Option<&str>,
) -> Result<Ran> {
    let registry = ReviewRegistry::of(read.app());
    let rctx = ReviewCtx::new(*read)?.only(only_code);
    let mut ran: Vec<(&ReviewMeta, Checked)> = Vec::new();
    let mut remarks: Vec<Remark> = Vec::new();
    for entry in &registry.reviews {
        let Entry { review, meta } = entry;
        if !meta.of_weight(weight) || !select(meta) || !sees_check(caller.view, &meta.subjects) {
            continue;
        }
        // One failing check does not take the others with it (an error stays its own; a panic
        // propagates as everywhere in the dispatcher, and the call is rolled back).
        let checked = if weight == Weight::Light && only_code.is_none() {
            super::kept::check(read, entry, scope).map(|c| match c {
                super::kept::CheckRemarks::NotApplicable { reason } => Err(reason),
                super::kept::CheckRemarks::Ran { remarks } => {
                    Ok(remarks.into_iter().map(|k| k.0).collect())
                }
            })
        } else {
            (|| -> Result<Result<Vec<Remark>, String>> {
                if let Some(reason) = not_applicable(read, meta, &scope.org, scope.to)? {
                    return Ok(Err(reason));
                }
                let mut out: Vec<Remark> = Vec::new();
                rctx.running(&meta.owner);
                let run = |out: &mut Vec<Remark>| {
                    crate::platform::acting::as_system(|| review.run(&rctx, scope, out))
                };
                match weight {
                    Weight::Light => read_only(read, &meta.code, || run(&mut out))?,
                    // The checks with a dry run write inside it: the call itself is a dry run that
                    // is always rolled back (`Query`), and `led_core_integrity_findings` is not
                    // written.
                    Weight::Heavy => run(&mut out)?,
                }
                let mut finished = Vec::new();
                for r in out {
                    finished.push(finish(meta, r, scope, caller.today)?);
                }
                Ok(Ok(finished))
            })()
        };
        match checked {
            Ok(Ok(finished)) => {
                remarks.extend(finished.into_iter().filter(|r| sees_remark(caller.view, r)));
                ran.push((meta, Checked::Ran));
            }
            Ok(Err(reason)) => ran.push((meta, Checked::NotApplicable(reason))),
            Err(e) => {
                // The first phase of a read that must compute: the call runs again, not a failure.
                if !crate::platform::verdict::escalation::escalated() {
                    tracing::error!(check = %meta.code, "перевірка обліку не виконалась: {e}");
                }
                ran.push((meta, Checked::Failed));
            }
        }
    }
    // The fact of a rule a review that ran and the caller sees shows itself (`shows_rule`): once.
    let shown = shown_rules(&ran);
    remarks.retain(|r| !hidden_as_shown(r, &shown));
    dedupe(&mut remarks);
    // Every remark belongs to a registered check, so the last position is never used.
    let position = |code: &str| match registry.position(code) {
        Some(i) => i,
        None => registry.reviews.len(),
    };
    let remarks = super::order::sort(remarks, &position);
    Ok(Ran {
        summary: summarize(&ran, &remarks),
        remarks,
        shown,
    })
}

/// One run of the light review `entry` for `scope` on behalf of «Система» (the unit of
/// `super::kept::CHECK`): why it does not apply, or its remarks finished by the core.
pub(crate) fn check_remarks(
    read: &ReadCtx<'_>,
    entry: &Entry,
    scope: &ReviewScope,
) -> Result<super::kept::CheckRemarks> {
    let meta = &entry.meta;
    if let Some(reason) = not_applicable(read, meta, &scope.org, scope.to)? {
        return Ok(super::kept::CheckRemarks::NotApplicable { reason });
    }
    let rctx = super::kept::review_ctx(read)?;
    rctx.running(&meta.owner);
    let mut out: Vec<Remark> = Vec::new();
    read_only(read, &meta.code, || {
        crate::platform::acting::as_system(|| entry.review.run(&rctx, scope, &mut out))
    })?;
    let mut remarks = Vec::new();
    for r in out {
        remarks.push(super::kept::KeptRemark(finish(
            meta,
            r,
            scope,
            scope.today,
        )?));
    }
    Ok(super::kept::CheckRemarks::Ran { remarks })
}

/// The rules that the run's reviews show themselves, from the reviews that ran (a review the caller
/// does not see is not in the run at all).
fn shown_rules(ran: &[(&ReviewMeta, Checked)]) -> Vec<String> {
    ran.iter()
        .filter(|(_, c)| matches!(c, Checked::Ran))
        .filter_map(|(m, _)| m.shows.clone())
        .collect()
}

/// Whether a rules-of-the-books remark is a fact that a review in the run already shows.
pub(crate) fn hidden_as_shown(r: &Remark, shown: &[String]) -> bool {
    r.check == super::sources::rules::CODE && shown.contains(&r.code)
}

/// Finishes a deadline a source gave: the source, the owner, the organization, `requires`, the
/// target, the state and the severity on the business date with the horizon of the panel, the
/// identity.
pub(crate) fn finish_deadline(
    entry: &DeadlineEntry,
    mut d: Deadline,
    org: &Id,
    today: NaiveDate,
    horizon: i64,
) -> Result<Option<Deadline>> {
    // A payment with nothing to pay (ПКУ п. 57.1: the amount of the liability is the one the
    // declaration states; with none accrued, there is nothing to be late with) is a note until its
    // date, and no deadline after it. One core rule for every calendar (`fop.calendar`,
    // `localtax.calendar`).
    if d.action == DeadlineAction::Pay && d.amount.is_none_or(|a| a <= kernel::Amount::ZERO) {
        if d.due < today {
            return Ok(None);
        }
        d.pending = true;
    }
    let meta = &entry.meta;
    d.provider = meta.code.clone();
    if d.label.is_empty() {
        d.label = meta.label.clone();
    }
    d.owner = meta.owner.clone();
    if d.org.is_none() {
        d.org = Some(*org);
    }
    if d.requires.is_empty() {
        d.requires = meta.subjects.codes();
    }
    if d.requires.is_empty() {
        return Err(Error::internal(format!(
            "джерело строків «{}»: строк без права, з яким його видно",
            meta.code
        )));
    }
    if d.target.is_none() {
        d.target = d.link.as_ref().map(target_of_link);
    }
    if d.due < today {
        d.status = DeadlineStatus::Overdue;
    }
    let in_horizon = today
        .checked_add_signed(chrono::Duration::days(horizon))
        .is_none_or(|end| d.due <= end);
    d.severity = match d.status {
        DeadlineStatus::Overdue => Severity::Error,
        DeadlineStatus::Due if in_horizon && !d.pending => Severity::Warning,
        DeadlineStatus::Due => Severity::Info,
    };
    d.id = super::DeadlineId(deadline_id(
        d.org,
        &d.provider,
        &d.code,
        &d.key,
        d.period.as_deref(),
    ));
    Ok(Some(d))
}

/// The last day of a deadline's period (`2026-11`, `2026-Q4`, `2026`), or the deadline's date if it
/// has no period.
fn period_end(d: &Deadline) -> NaiveDate {
    match d.period.as_deref().map(kernel::TaxPeriod::parse) {
        Some(Ok(p)) => p.last_day(),
        Some(Err(_)) | None => d.due,
    }
}

/// The deadlines of the sources the caller sees, of `org`, due by `to` or overdue: the
/// deadlines of each source are a remembered read (`super::kept::deadlines`, Memo).
pub(crate) fn run_deadlines(
    read: &ReadCtx<'_>,
    caller: &Caller<'_>,
    org: &Id,
    to: NaiveDate,
    horizon: i64,
    failed: &mut Vec<NotDone>,
) -> Result<Vec<Deadline>> {
    run_deadlines_of(read, caller, org, to, horizon, failed, None, Miss::Escalate)
}

/// [`run_deadlines`] for the source `only` alone (a deadline group as a section signal,
/// `signal.rs`): the same lines as the panel, without running the other sources. `miss` decides
/// whether the unremembered deadlines of a source make the call escalate (a heavy group, the panel)
/// or are computed immediately (a light group in the refresh after a write).
#[expect(
    clippy::too_many_arguments,
    reason = "the scope of the panel: the organization, the horizon, the failures, the source, the miss"
)]
pub(crate) fn run_deadlines_of(
    read: &ReadCtx<'_>,
    caller: &Caller<'_>,
    org: &Id,
    to: NaiveDate,
    horizon: i64,
    failed: &mut Vec<NotDone>,
    only: Option<&str>,
    miss: Miss,
) -> Result<Vec<Deadline>> {
    let registry = ReviewRegistry::of(read.app());
    let mut all: Vec<Deadline> = Vec::new();
    for entry in &registry.deadlines {
        let meta = &entry.meta;
        if only.is_some_and(|c| c != meta.code) || !sees_check(caller.view, &meta.subjects) {
            continue;
        }
        // A failing source does not take down the panel: its deadlines are not returned, the others
        // are, and the panel names it (`failed`).
        let lines = match super::kept::deadlines(read, entry, org, caller.today, to, horizon, miss)
        {
            Ok(super::kept::SourceDeadlines::Skipped) => continue,
            Ok(super::kept::SourceDeadlines::Lines { deadlines }) => deadlines,
            Err(e) => {
                // The first phase of a read that must compute: the call runs again.
                if !crate::platform::verdict::escalation::escalated() {
                    tracing::error!(source = %meta.code, "джерело строків не виконалось: {e}");
                }
                failed.push(NotDone {
                    check: meta.code.clone(),
                    label: meta.label.clone(),
                    text: FAILED.to_string(),
                });
                continue;
            }
        };
        for super::kept::KeptDeadline(d) in lines {
            let gone = d.ends.is_some_and(|e| e < caller.today);
            // The same deadline twice (a previous year's debt carried into this one): keep the
            // first.
            let again = all.iter().any(|x| x.id == d.id);
            if !gone && !again && d.due <= to && sees_deadline(caller.view, &d) {
                all.push(d);
            }
        }
    }
    Ok(all)
}

/// One run of the deadline source `entry` for `org` on `today` up to `to`, on behalf of «Система»
/// (the unit of `super::kept::DEADLINES`). It gives nothing if the source does not apply to the
/// organization (its module, the switch of the law); otherwise its deadlines finished by the core,
/// without those of periods before the start of the books in this database. An error from the
/// source, from a deadline the core cannot finish or from the start of the books is the error of
/// the run.
pub(crate) fn source_deadlines(
    read: &ReadCtx<'_>,
    entry: &DeadlineEntry,
    org: &Id,
    today: NaiveDate,
    to: NaiveDate,
    horizon: i64,
) -> Result<super::kept::SourceDeadlines> {
    let meta = &entry.meta;
    if let Some(manifest) = read.app().manifest(&meta.owner)
        && let Some(profile) = read.profile_facts(org, to)?
        && manifest.not_applicable(profile.as_ref()).is_some()
    {
        return Ok(super::kept::SourceDeadlines::Skipped);
    }
    if let Some(switch) = &meta.in_force {
        let on = match read.norm_version(switch.code, to)? {
            None => false,
            Some(v) => v.value.trim() == "1",
        };
        if !on {
            return Ok(super::kept::SourceDeadlines::Skipped);
        }
    }
    // The books in this database start on this date (the accounting registers it): what is owed for
    // a period that ended before it was the business of the previous accounting. The database has
    // no journal of it, so «не подано» would be a claim, not a fact (the same rule as for the forms
    // of periods before the start, scenario `regforms/periods-before-start-of-accounting`). Without
    // this date the source is not given (a deadline for periods before the start would be a claim),
    // and the panel names it (`failed`); the remarks stay.
    let start = match ReviewRegistry::of(read.app()).start_of_books {
        Some(f) => f(read, org).inspect_err(|e| {
            tracing::error!("початок обліку в базі не прочитано: {e}");
        })?,
        None => None,
    };
    let rctx = super::kept::review_ctx(read)?;
    let mut out: Vec<Deadline> = Vec::new();
    read_only(read, &meta.code, || {
        crate::platform::acting::as_system(|| entry.source.list(&rctx, org, today, to, &mut out))
    })?;
    let mut finished = Vec::new();
    for d in out {
        if start.is_some_and(|s| period_end(&d) < s) {
            continue;
        }
        if let Some(d) = finish_deadline(entry, d, org, today, horizon)? {
            finished.push(super::kept::KeptDeadline(d));
        }
    }
    Ok(super::kept::SourceDeadlines::Lines {
        deadlines: finished,
    })
}

impl Subjects {
    /// The subjects of the check `code` of the registry (the panel filters the findings by
    /// them).
    pub(crate) fn of_check(read: &ReadCtx<'_>, code: &str) -> Option<Subjects> {
        ReviewRegistry::of(read.app())
            .get(code)
            .map(|e| e.meta.subjects)
    }
}
