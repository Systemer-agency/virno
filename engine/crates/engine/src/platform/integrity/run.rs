//! Runs the rules: for one recorder ([`evaluate_recorder`]), for the recorders a commit touched,
//! and for an area of the full check ([`check_area_full`]). Also decides the effective outcome of a
//! finding ([`effective_outcome`]: the dates the norm is in force, the rule set of a closed
//! period).
//!
//! **A rule that fails does not stop the run**: its error (a norm not set on the date, a value of
//! the wrong type, a defect of the rule) becomes a finding of that rule («Перевірку «…» не
//! виконано: …», [`Evaluated::failed`]) about its document or organization, plus a line in the
//! server log, and the other rules go on. Only an error that ends the call propagates
//! ([`Error::is_fatal`], and 1009 «база зайнята», after which nothing of the call was done). A norm
//! the rule reads through the check without a version on the date ([`CheckCtx::norm`]) gives a Т11
//! finding of the same kind. Where such a finding counts: the full check and the page «Перевірка»
//! show it; the commit records it and does not block (`commit.rs`); the closing stops on it
//! whatever the outcome of the rule (`close.rs`), naming the rule, its norm and the error.

use std::collections::HashMap;

use chrono::{Datelike, NaiveDate};
use kernel::Id;

use super::findings::{FindingFilter, FindingRow};
use super::meta::{Outcome, RuleMeta};
use super::profile::Profile;
use super::{Area, CheckCtx, Finding, InvariantKind, RecorderData, Violation};
use crate::ctx::ReadCtx;
use crate::error::{Error, Result};
use crate::gl::EntryQuery;
use crate::platform::ledger::norms::GapWatch;

/// A finding of a rule with the rule (index in the [`super::Registry`]) and its effective
/// outcome.
#[derive(Debug, Clone)]
pub(crate) struct Evaluated {
    pub rule: usize,
    /// With the organization and, for a document rule, the recorder filled.
    pub finding: Finding,
    pub outcome: Outcome,
    /// [`Finding::effective_key`] as canonical JSON.
    pub key: String,
    /// Set when the finding says that the rule could not be run on something, not what it found:
    /// the rule failed ([`rule_failed`]) or a norm it reads has no version on the date
    /// ([`super::gap_finding`]). Such a finding does not stop a write; it stops the closing
    /// whatever the rule's outcome.
    pub failed: bool,
}

/// The finding of the failure of a rule's run; `None` if the run succeeded. An error that ends the
/// call ([`Error::is_fatal`], 1009) propagates.
fn isolated(meta: &RuleMeta, run: Result<()>) -> Result<Option<Finding>> {
    let Err(e) = run else {
        return Ok(None);
    };
    if e.is_fatal() || matches!(e, Error::Busy { .. }) {
        return Err(e);
    }
    tracing::warn!(rule = %meta.code, error = %e, "an integrity rule failed to run");
    Ok(Some(rule_failed(meta, &e)))
}

/// The findings of one run of a rule, each flagged with whether it says the rule was not run on
/// something ([`Evaluated::failed`]): what the rule found (these stay even if it failed later,
/// because they are true), the gaps of the norms it met ([`CheckCtx::norm`]: a gap of a norm
/// without a version on the date counts like a failure, so it does not stop a write but stops the
/// closing), and the finding of its failure. The gaps are taken whatever the run gave, so a failed
/// rule leaves none for the next one.
fn outcome_of_run(
    ctx: &CheckCtx<'_>,
    meta: &RuleMeta,
    run: Result<()>,
    found: Vec<Finding>,
    watched: Vec<(String, chrono::NaiveDate)>,
) -> Result<Vec<(Finding, bool)>> {
    let gaps = ctx.take_norm_gaps(meta, watched);
    let failure = isolated(meta, run)?;
    let gaps = match gaps {
        Ok(gaps) => gaps,
        // A read of an undeclared norm (debug builds): a defect of the rule, as any failure.
        Err(e) => isolated(meta, Err(e))?.into_iter().collect(),
    };
    Ok(found
        .into_iter()
        .map(|f| (f, false))
        .chain(gaps.into_iter().map(|f| (f, true)))
        .chain(failure.map(|f| (f, true)))
        .collect())
}

/// Runs one rule and catches its panic: an index out of range or an overflow of a sum in a rule is
/// a defect of that rule and becomes its error («Перевірку … не виконано»), not the end of the
/// check, the write or the closing. The check only reads (`CheckCtx`), so unwinding leaves nothing
/// half-written, and its caches release their borrows as it unwinds.
fn guarded(meta: &RuleMeta, f: impl FnOnce() -> Result<()>) -> Result<()> {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)) {
        Ok(r) => r,
        Err(payload) => {
            let what = match (
                payload.downcast_ref::<&str>(),
                payload.downcast_ref::<String>(),
            ) {
                (Some(s), _) => (*s).to_string(),
                (None, Some(s)) => s.clone(),
                (None, None) => String::new(),
            };
            tracing::error!(rule = %meta.code, "an integrity rule panicked: {what}");
            Err(Error::internal(format!(
                "збій під час перевірки (паніка: {what})"
            )))
        }
    }
}

/// The finding of a rule that failed to run: the label of the rule and the error, with the norm the
/// rule rests on given as the cause. It has its own key, so other findings of the rule on the same
/// document are not compared with it.
pub(crate) fn rule_failed(meta: &RuleMeta, e: &Error) -> Finding {
    let text = e.to_string();
    let error = text.trim().trim_end_matches('.');
    let mut f = Finding::new(format!("Перевірку «{}» не виконано: {error}", meta.label));
    f.key = Some(serde_json::json!({"ruleFailed": meta.code}));
    f.details = serde_json::json!({
        "ruleFailed": true,
        "error": text,
        "errorKind": e.kind(),
    });
    f.cause = Some(format!(
        "Правило «{}» ({}) не змогло перевірити дані: {error}",
        meta.label, meta.citation
    ));
    f.fix = Some(
        "Усуньте причину (наприклад, задайте версію норми на цю дату в розділі «Норми») і повторіть перевірку. Якщо причина незрозуміла, повідомте про помилку (Ctrl+Shift+B)"
            .to_string(),
    );
    f
}

/// `YYYY-MM` of a date.
pub(crate) fn month_of(date: NaiveDate) -> String {
    format!("{:04}-{:02}", date.year(), date.month())
}

/// Reads the document type, organization, entries and movements of a recorder; `None` if the
/// document does not exist (any more) or is a test stub (`DocumentType::skips_invariants`).
pub(crate) fn recorder_data(ctx: &ReadCtx<'_>, id: &Id) -> Result<Option<RecorderData>> {
    let row: Option<(String, Id, NaiveDate)> = rusqlite::OptionalExtension::optional(
        ctx.conn()
            .prepare_cached("SELECT type, org_id, date FROM pri_core_documents WHERE id = ?1")?
            .query_row([id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))),
    )?;
    let Some((doc_type, org, date)) = row else {
        return Ok(None);
    };
    if ctx
        .app()
        .document_type(&doc_type)
        .is_ok_and(crate::platform::document::skips_rules)
    {
        return Ok(None);
    }
    // The calculator that values costing requests ([`crate::Calculator::values_costing_requests`])
    // writes some of the entries of a document that has them (the cost of goods issued, Дт 631 Кт
    // 281 of a return to the supplier). An application without such a calculator (a module tested
    // without its provider) never completes such a document, so the rules cannot judge it there.
    let costing = ctx
        .app()
        .calculators()
        .iter()
        .any(|c| c.values_costing_requests());
    if !costing && !ctx.recorder_costing_requests(id)?.is_empty() {
        return Ok(None);
    }
    let entries = ctx.gl_entries(&EntryQuery {
        recorder: Some(*id),
        ..Default::default()
    })?;
    let movements = ctx.recorder_movements(id)?;
    Ok(Some(RecorderData {
        id: *id,
        org,
        doc_type,
        date,
        entries,
        movements,
    }))
}

/// The outcome a finding of `meta` has for an organization on a date, or `None` if the rule does
/// not apply then:
/// * if the norm is not in force on the date ([`RuleMeta::legal_effective`]), there is no finding;
/// * if the period of the date is closed under a rule set that did not have this rule (in this
///   version), a blocking outcome becomes [`Outcome::Warn`]: a newer, stricter rule does not block
///   the closing of a closed period until it is reopened (and closed again).
pub(crate) fn effective_outcome(
    ctx: &CheckCtx<'_>,
    meta: &RuleMeta,
    org: &Id,
    at: Option<NaiveDate>,
) -> Result<Option<Outcome>> {
    let Some(date) = at else {
        return Ok(Some(meta.outcome));
    };
    if !meta.legal_effective.contains(date) {
        return Ok(None);
    }
    if meta.outcome.blocks() && newer_than_closing(ctx, meta, org, date)? {
        return Ok(Some(Outcome::Warn));
    }
    Ok(Some(meta.outcome))
}

/// Whether the period of `date` is closed under a rule set without this rule
/// ([`super::RuleSetStamp`]).
fn newer_than_closing(
    ctx: &CheckCtx<'_>,
    meta: &RuleMeta,
    org: &Id,
    date: NaiveDate,
) -> Result<bool> {
    let key = (*org, month_of(date));
    if !ctx.stamps.borrow().contains_key(&key) {
        let stamp = ctx.read.rule_set_stamp_of(org, &key.1)?;
        ctx.stamps.borrow_mut().insert(key.clone(), stamp);
    }
    Ok(ctx
        .stamps
        .borrow()
        .get(&key)
        .and_then(Option::as_ref)
        .is_some_and(|s| !s.contains(meta)))
}

/// Runs the document rules selected by `select` (and the index) for one recorder.
pub(crate) fn evaluate_recorder(
    ctx: &CheckCtx<'_>,
    data: &RecorderData,
    select: &dyn Fn(&RuleMeta) -> bool,
) -> Result<Vec<Evaluated>> {
    let registry = ctx.read.app().rule_registry();
    let mut out = Vec::new();
    // A recorder without rows is judged only by the rules of the documents themselves (an unposted
    // basis of Т6 `Covers`).
    let rowless = data.entries.is_empty() && data.movements.is_empty();
    if rowless && !registry.judges_documents() {
        return Ok(out);
    }
    // A rule of a module that does not apply to the organization on the date of the
    // recorder (its dated facts: a non-payer and the rules of VAT) does not judge it
    let mut applies = std::collections::HashMap::new();
    for i in registry.candidates(&ctx.chart, data) {
        let meta = registry.meta(i);
        if meta.kind != InvariantKind::Document || !select(meta) {
            continue;
        }
        if !meta.owner.is_empty()
            && !crate::platform::manifest::module_applies_dated(
                &ctx.read,
                &meta.owner,
                &data.org,
                data.date,
                &mut applies,
            )?
        {
            continue;
        }
        if rowless && !registry.rule(i).judges_documents() {
            continue;
        }
        let mut found = Vec::new();
        // Collects the «не задано» gaps that calculations fail with during this run of this rule
        // only, not those of another check on the same thread or of the next rule.
        let watch = GapWatch::open();
        let run = Profile::time(ctx.profile.as_ref(), i, &meta.code, || {
            let r = guarded(meta, || {
                registry.rule(i).check_document(ctx, data, &mut found)
            });
            (r, found.len())
        });
        let watched = watch.take();
        drop(watch);
        for (f, is_failure) in outcome_of_run(ctx, meta, run, found, watched)? {
            let f = Finding {
                org: f.org.or(Some(data.org)),
                document: f.document.or(Some(data.id)),
                at: f.at.or(Some(data.date)),
                ..f
            };
            // saturate: a finding without its own organization belongs to the organization of the
            // document (set just above)
            let org = f.org.unwrap_or(data.org);
            let Some(outcome) = effective_outcome(ctx, meta, &org, f.at)? else {
                continue;
            };
            out.push(evaluated(i, f, outcome, is_failure));
        }
    }
    Ok(out)
}

/// Runs the state rules selected by `select` for one organization.
pub(crate) fn evaluate_state(
    ctx: &CheckCtx<'_>,
    org: &Id,
    area: &Area,
    select: &dyn Fn(&RuleMeta) -> bool,
) -> Result<Vec<Evaluated>> {
    let registry = ctx.read.app().rule_registry();
    let mut out = Vec::new();
    let mut applies = std::collections::HashMap::new();
    for i in 0..registry.len() {
        let meta = registry.meta(i);
        if meta.kind != InvariantKind::State || !select(meta) {
            continue;
        }
        let mut found = Vec::new();
        // Collects the «не задано» gaps that calculations fail with during this run of this rule
        // only, not those of another check on the same thread or of the next rule.
        let watch = GapWatch::open();
        let run = Profile::time(ctx.profile.as_ref(), i, &meta.code, || {
            let r = guarded(meta, || {
                registry.rule(i).check_state(ctx, org, area, &mut found)
            });
            (r, found.len())
        });
        let watched = watch.take();
        drop(watch);
        for (f, is_failure) in outcome_of_run(ctx, meta, run, found, watched)? {
            let f = Finding {
                org: f.org.or(Some(*org)),
                at: f.at.or(area.to),
                ..f
            };
            // A finding of a module that does not apply to the organization on its
            // date (the dated facts) is not one
            if let Some(at) = f.at
                && !meta.owner.is_empty()
                && !crate::platform::manifest::module_applies_dated(
                    &ctx.read,
                    &meta.owner,
                    org,
                    at,
                    &mut applies,
                )?
            {
                continue;
            }
            let Some(outcome) = effective_outcome(ctx, meta, org, f.at)? else {
                continue;
            };
            out.push(evaluated(i, f, outcome, is_failure));
        }
    }
    Ok(out)
}

fn evaluated(rule: usize, finding: Finding, outcome: Outcome, failed: bool) -> Evaluated {
    let key = finding.effective_key().to_string();
    Evaluated {
        rule,
        finding,
        outcome,
        key,
        failed,
    }
}

/// Document titles, read once per check.
#[derive(Default)]
pub(crate) struct Titles(HashMap<Id, Option<String>>);

impl Titles {
    pub(crate) fn of(&mut self, ctx: &CheckCtx<'_>, id: Option<Id>) -> Result<Option<String>> {
        let Some(id) = id else {
            return Ok(None);
        };
        if let Some(t) = self.0.get(&id) {
            return Ok(t.clone());
        }
        let t = ctx.read.document_title(&id)?;
        self.0.insert(id, t.clone());
        Ok(t)
    }
}

/// A finding as a violation of the API.
pub(crate) fn violation(
    ctx: &CheckCtx<'_>,
    e: &Evaluated,
    titles: &mut Titles,
) -> Result<Violation> {
    let rule = ctx.read.app().rule_registry().rule(e.rule);
    let f = &e.finding;
    Ok(Violation {
        code: rule.code().to_string(),
        label: rule.label().to_string(),
        norm: rule.norm().to_string(),
        message: f.message.clone(),
        org: f.org,
        document: f.document,
        document_title: titles.of(ctx, f.document)?,
        details: f.details.clone(),
    })
}

/// Runs the document rules for the given recorders and returns the violations (findings with a
/// blocking outcome), recorder by recorder, with the rules in their order.
pub fn check_recorders(ctx: &ReadCtx<'_>, recorders: &[Id]) -> Result<Vec<Violation>> {
    check_recorders_where(ctx, recorders, &|_| true)
}

/// [`check_recorders`] with only the rules `select` picks (before it keeps the month, the closing
/// runs the commit-gate rules that find defects of the program: `closing::orchestrator`).
pub fn check_recorders_where(
    ctx: &ReadCtx<'_>,
    recorders: &[Id],
    select: &dyn Fn(&RuleMeta) -> bool,
) -> Result<Vec<Violation>> {
    if ctx.app().rule_registry().is_empty() || recorders.is_empty() {
        return Ok(Vec::new());
    }
    let check = CheckCtx::new(*ctx)?;
    let mut titles = Titles::default();
    let mut out = Vec::new();
    for id in recorders {
        let Some(data) = recorder_data(ctx, id)? else {
            continue;
        };
        for e in evaluate_recorder(&check, &data, select)? {
            if e.outcome.blocks() {
                out.push(violation(&check, &e, &mut titles)?);
            }
        }
    }
    Ok(out)
}

/// The result of the full check of an area.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AreaCheck {
    /// Findings with a blocking outcome (Bug, Business).
    pub violations: Vec<Violation>,
    /// Findings that do not block (Warn, Info; a newer rule in a closed period), with the time
    /// a commit or a closing recorded them first and last (`led_core_integrity_findings`).
    pub findings: Vec<FindingRow>,
}

/// The full check of an area: the document rules for each of its documents and the state rules for
/// each of its organizations. Returns violations only.
pub fn check_area(ctx: &ReadCtx<'_>, area: &Area) -> Result<Vec<Violation>> {
    Ok(check_area_full(ctx, area)?.violations)
}

/// [`check_area`] with the non-blocking findings too. It runs [`check_area_documents`], then
/// [`check_area_state`]. Violations come in the order: documents, state. Findings come in the
/// order: recorded by writes, documents, state.
pub fn check_area_full(ctx: &ReadCtx<'_>, area: &Area) -> Result<AreaCheck> {
    let mut docs = check_area_documents(ctx, area)?;
    let state = check_area_state(ctx, area)?;
    docs.violations.extend(state.violations);
    let mut findings = state.recorded;
    findings.append(&mut docs.findings);
    findings.extend(state.findings);
    Ok(AreaCheck {
        violations: docs.violations,
        findings,
    })
}

/// The organizations of an area that have documents in it, in the order of the books, with the
/// dates of their first and last document there: the span that the documents part of a check in
/// parts walks (`integrity.start`).
pub(crate) fn area_document_spans(
    ctx: &ReadCtx<'_>,
    area: &Area,
) -> Result<Vec<(Id, NaiveDate, NaiveDate)>> {
    let mut stmt = ctx.conn().prepare_cached(
        "SELECT org_id, min(date), max(date) FROM pri_core_documents
          WHERE (?1 IS NULL OR org_id = ?1)
            AND (?2 IS NULL OR date >= ?2) AND (?3 IS NULL OR date <= ?3)
          GROUP BY org_id ORDER BY org_id",
    )?;
    let rows = stmt.query_map(rusqlite::params![area.org, area.from, area.to], |r| {
        Ok((r.get(0)?, r.get(1)?, r.get(2)?))
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// The documents part of the full check of an area: runs the document rules for every document of
/// the area, in the order of the books. The non-blocking findings carry the times a commit or a
/// closing recorded them.
pub(crate) fn check_area_documents(ctx: &ReadCtx<'_>, area: &Area) -> Result<AreaCheck> {
    let mut out = AreaCheck::default();
    if ctx.app().rule_registry().is_empty() {
        return Ok(out);
    }
    let check = CheckCtx::new(*ctx)?;
    let mut titles = Titles::default();
    let mut quiet: Vec<Evaluated> = Vec::new();
    let mut docs: Vec<Id> = Vec::new();
    {
        let mut stmt = ctx.conn().prepare_cached(
            "SELECT id FROM pri_core_documents WHERE (?1 IS NULL OR org_id = ?1)
               AND (?2 IS NULL OR date >= ?2) AND (?3 IS NULL OR date <= ?3)
             ORDER BY org_id, date, seq, id",
        )?;
        let rows = stmt.query_map(rusqlite::params![area.org, area.from, area.to], |r| {
            r.get(0)
        })?;
        for r in rows {
            docs.push(r?);
        }
    }
    for id in &docs {
        let Some(data) = recorder_data(ctx, id)? else {
            continue;
        };
        for e in evaluate_recorder(&check, &data, &|_| true)? {
            if e.outcome.blocks() {
                out.violations.push(violation(&check, &e, &mut titles)?);
            } else {
                quiet.push(e);
            }
        }
    }
    out.findings = quiet_rows(ctx, &check, area, &quiet, &mut titles)?;
    Ok(out)
}

/// The state part of the full check of an area ([`check_area_state`]).
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct AreaState {
    /// The blocking findings of the state rules.
    pub violations: Vec<Violation>,
    /// What the writes recorded of the rules the write API checks itself.
    pub recorded: Vec<FindingRow>,
    /// Non-blocking findings of the state rules.
    pub findings: Vec<FindingRow>,
}

/// The state part of the full check of an area: the state rules for each of its organizations (all
/// organizations of the database if the area names none), plus what the writes recorded of the
/// rules the write API checks itself.
pub(crate) fn check_area_state(ctx: &ReadCtx<'_>, area: &Area) -> Result<AreaState> {
    let mut out = AreaState::default();
    let registry = ctx.app().rule_registry();
    if registry.is_empty() {
        return Ok(out);
    }
    let check = CheckCtx::new(*ctx)?;
    let mut titles = Titles::default();
    let mut quiet: Vec<Evaluated> = Vec::new();
    let orgs: Vec<Id> = match area.org {
        Some(o) => vec![o],
        None => {
            let mut stmt = ctx.conn().prepare_cached(
                "SELECT id FROM pri_core_catalog_items WHERE type = 'organization' AND is_group = 0
                 ORDER BY id",
            )?;
            let rows = stmt.query_map([], |r| r.get(0))?;
            rows.collect::<rusqlite::Result<_>>()?
        }
    };
    if registry
        .metas()
        .iter()
        .any(|m| m.kind == InvariantKind::State)
    {
        for org in &orgs {
            for e in evaluate_state(&check, org, area, &|_| true)? {
                if e.outcome.blocks() {
                    out.violations.push(violation(&check, &e, &mut titles)?);
                } else {
                    quiet.push(e);
                }
            }
        }
    }
    // The rules the write API checks itself: what the writes recorded.
    let write_time: Vec<&str> = registry
        .write_time_rules()
        .iter()
        .map(|i| registry.meta(*i).code.as_str())
        .collect();
    if !write_time.is_empty() && ctx.has_integrity_findings()? {
        let (from, to) = (area.from.map(month_of), area.to.map(month_of));
        for f in ctx.integrity_findings(&FindingFilter {
            org: area.org,
            ..Default::default()
        })? {
            let in_area = from.as_ref().is_none_or(|m| f.period >= *m)
                && to
                    .as_ref()
                    .is_none_or(|m| f.period.is_empty() || f.period <= *m);
            if write_time.contains(&f.rule.as_str())
                && in_area
                && let Some(row) = FindingRow::recorded(&check, &f, &mut titles)?
            {
                out.recorded.push(row);
            }
        }
    }
    out.findings = quiet_rows(ctx, &check, area, &quiet, &mut titles)?;
    Ok(out)
}

/// Rows for the non-blocking findings, with the times a commit or a closing recorded the same
/// findings.
fn quiet_rows(
    ctx: &ReadCtx<'_>,
    check: &CheckCtx<'_>,
    area: &Area,
    quiet: &[Evaluated],
    titles: &mut Titles,
) -> Result<Vec<FindingRow>> {
    let mut out = Vec::new();
    if quiet.is_empty() {
        return Ok(out);
    }
    let recorded = ctx.integrity_findings(&FindingFilter {
        org: area.org,
        ..Default::default()
    })?;
    for e in quiet {
        let mut row = FindingRow::of(check, e, titles)?;
        if let Some(r) = recorded.iter().find(|r| r.matches(&row)) {
            row.recorded = true;
            row.first_seen = Some(r.first_seen.clone());
            row.last_seen = Some(r.last_seen.clone());
        }
        out.push(row);
    }
    Ok(out)
}

/// The user-facing text of error 1008.
pub(crate) fn integrity_text(violations: &[Violation]) -> String {
    let Some(first) = violations.first() else {
        return "Операцію скасовано: порушено правило цілісності обліку. Це помилка програми — повідомте про неї (Ctrl+Shift+B)".into();
    };
    let mut s = format!(
        "Операцію скасовано: порушено правило цілісності «{}»",
        first.label
    );
    if let Some(t) = &first.document_title {
        s.push_str(&format!(" (документ «{t}»)"));
    }
    // Add what the rule found (the account, the counterparty or the contract named in its message),
    // because the label alone does not say where to look.
    let message = first.message.trim().trim_end_matches('.');
    if !message.is_empty() {
        s.push_str(&format!(": {message}"));
    }
    if violations.len() > 1 {
        s.push_str(&format!(
            " і ще {}",
            kernel::words::counted(violations.len() - 1, ["порушення", "порушення", "порушень"])
        ));
    }
    s.push_str(". Це помилка програми — повідомте про неї (Ctrl+Shift+B)");
    s
}
