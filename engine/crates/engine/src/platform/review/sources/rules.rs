//! `engine.rules`: the rules of the books in the light review. It evaluates the light rules (the
//! document rules for the documents of the period, the state rules at the end of `to`; not the
//! rules with a dry run, the heavy rules, the state rules for defects of the program, nor a
//! quarterly rule when `to` does not end a quarter) and adds the **recorded** findings of every
//! rule of the period (`led_core_integrity_findings`, including the rules with a dry run), with the
//! times a commit or a closing recorded them (`seen`). «Нетипове сальдо» is here too:
//! `engine.balance_side_by_kind` and related rules appear before the closing with the outcome their
//! code gives them.
//!
//! The adapter reads the evaluated findings ([`Evaluated`]: the finding with its rule and effective
//! outcome), not the violations trimmed for the API, and every field of a [`Finding`] goes into the
//! remark (the test `review_sources_complete`). The key is `{document, key}` for a document rule
//! and `{document?, key, period}` for a state rule, the same breakdown as in
//! `led_core_integrity_findings`.

use kernel::Id;
use serde_json::{Value, json};

use crate::error::Result;
use crate::platform::closing::{Link, Severity};
use crate::platform::integrity::{
    Area, CheckCtx, Evaluated, Finding, FindingFilter, Gate, InvariantKind, Outcome, RuleMeta,
    StoredFinding, Titles, evaluate_recorder, evaluate_state, recorder_data,
};
use crate::platform::review::remark::{Remark, RemarkObject, Seen, details_with};
use crate::platform::review::run::month_of;
use crate::platform::review::{
    Identity, MarkRule, Review, ReviewCtx, ReviewMeta, ReviewScope, Source,
};

/// Adapter code.
pub(crate) const CODE: &str = "engine.rules";

/// The version of the program that added the adapters of the rules (the `check_since` of a mark of
/// a rule without its own `since`).
pub(crate) const SINCE: &str = "0.18.0";

/// The severity of an outcome: `ERROR` for `BUG` and `BUSINESS`, `WARNING` for `WARN`, `INFO` for
/// `INFO`.
pub(crate) fn severity_of(outcome: Outcome) -> Severity {
    match outcome {
        Outcome::Bug | Outcome::Business => Severity::Error,
        Outcome::Warn => Severity::Warning,
        Outcome::Info => Severity::Info,
    }
}

/// The key of a finding.
pub(crate) fn key_of(
    kind: InvariantKind,
    document: Option<Id>,
    key: Value,
    period: Option<String>,
) -> Value {
    match kind {
        InvariantKind::Document => json!({"document": document, "key": key}),
        InvariantKind::State => match document {
            Some(d) => json!({"document": d, "key": key, "period": period}),
            None => json!({"key": key, "period": period}),
        },
    }
}

/// Turns a finding of a rule into a remark with every field of the finding and the rule metadata a
/// remark carries. `title` is the document's title; `seen` comes from the recorded row.
pub(crate) fn remark_of(
    meta: &RuleMeta,
    finding: &Finding,
    outcome: Outcome,
    title: Option<String>,
    seen: Option<Seen>,
) -> Remark {
    let Finding {
        org,
        document,
        message,
        details,
        key: _,
        magnitude: _,
        at,
        field,
        cause,
        fix,
        link,
        deadline,
    } = finding;
    let key = finding.effective_key();
    let magnitude = finding.effective_magnitude();
    let period = at.map(month_of);
    let blocks = (outcome.blocks() && meta.gate != Gate::Integrity).then_some(meta.gate);
    let object = document.map(|d| {
        let label = match &title {
            Some(t) => t.clone(),
            None => d.to_string(),
        };
        RemarkObject::document(d, label)
    });
    let link = match (link, document) {
        (Some(l), _) => Some(l.clone()),
        (None, Some(d)) => Some(Link::Document { id: *d }),
        (None, None) => None,
    };
    let rule = json!({
        "area": meta.area,
        "level": meta.level.code(),
        "owner": meta.owner,
        "outcome": outcome.code(),
        "gate": meta.gate.code(),
    });
    let mut r = Remark::of(severity_of(outcome), &meta.code, message.clone())
        .label_as(meta.label.clone())
        .org_of(*org)
        .key(key_of(meta.kind, *document, key, period))
        .details(details_with(details, &[("rule", rule)]))
        .maybe_why(cause.clone())
        .maybe_fix(fix.clone())
        .maybe_link(link)
        .maybe_deadline(*deadline)
        .maybe_field(field.clone())
        .maybe_object(object)
        .maybe_at(*at)
        .blocking(blocks)
        .defect(outcome == Outcome::Bug)
        .seen_at(seen)
        .requires_code(
            crate::platform::access::Perm::special(&crate::platform::access::AUDIT).code(),
        );
    if !magnitude.is_zero() {
        r = r.magnitude(magnitude);
    }
    if !meta.citation.is_empty() {
        r = r.norm(meta.citation.clone());
    }
    r.owner = meta.owner.clone();
    r
}

/// Turns a recorded finding (`led_core_integrity_findings`) into a remark of the same form, with
/// `seen`.
pub(crate) fn remark_of_stored(
    meta: &RuleMeta,
    f: &StoredFinding,
    title: Option<String>,
) -> Remark {
    let StoredFinding {
        rule: _,
        org,
        recorder,
        key,
        period,
        outcome,
        message,
        details,
        cause,
        fix,
        link,
        deadline,
        first_seen,
        last_seen,
    } = f;
    let key: Value = match serde_json::from_str(key) {
        Ok(v) => v,
        Err(_) => Value::String(key.clone()),
    };
    let mut finding = Finding::new(message.clone())
        .details(details.clone())
        .key(key);
    if *org != Id::from_u128(0) {
        finding = finding.org(*org);
    }
    if let Some(d) = recorder {
        finding = finding.document(*d);
    }
    finding.cause = cause.clone();
    finding.fix = fix.clone();
    finding.link = link.clone();
    finding.deadline = *deadline;
    // The row keeps the month of the finding: its date is the end of the month.
    if let Ok(p) = period.parse::<kernel::Period>() {
        finding.at = Some(p.last_day());
    }
    let mut r = remark_of(
        meta,
        &finding,
        *outcome,
        title,
        Some(Seen {
            first: first_seen.clone(),
            last: last_seen.clone(),
        }),
    );
    if !period.is_empty() {
        r.period = Some(period.clone());
        if let Value::Object(m) = &mut r.key
            && meta.kind == InvariantKind::State
        {
            m.insert("period".to_string(), json!(period));
        }
    }
    r
}

/// Adds an ordinal to the key of remarks that share a code and a key, which makes them not
/// markable. Nothing tells such remarks apart: two keyless findings of a rule in one recorder, two
/// problems of one field of a form, or two warnings of one field of a document.
pub fn ordinals(out: &mut [Remark]) {
    let mut seen: std::collections::HashMap<(String, String), usize> =
        std::collections::HashMap::new();
    let keys: Vec<(String, String)> = out
        .iter()
        .map(|r| {
            (
                r.code.clone(),
                crate::platform::review::canonical_json(&r.key),
            )
        })
        .collect();
    let mut counts: std::collections::HashMap<&(String, String), usize> =
        std::collections::HashMap::new();
    for k in &keys {
        *counts.entry(k).or_default() += 1;
    }
    for (r, k) in out.iter_mut().zip(keys.iter()) {
        if counts.get(k).is_some_and(|n| *n > 1) {
            let n = seen.entry(k.clone()).or_default();
            *n += 1;
            if let Value::Object(m) = &mut r.key {
                m.insert("ordinal".to_string(), json!(*n));
            }
        }
    }
}

/// Adds as remarks the findings of the rules `select` picks (the document rules over the documents
/// of the period, the state rules at its end), and the recorded findings of the period for the
/// rules `stored` picks.
pub(crate) fn run_rules(
    ctx: &ReviewCtx<'_>,
    scope: &ReviewScope,
    select: &dyn Fn(&RuleMeta) -> bool,
    stored: &dyn Fn(&RuleMeta) -> bool,
    out: &mut Vec<Remark>,
) -> Result<()> {
    let check: &CheckCtx<'_> = ctx.check();
    let read = ctx.read();
    let registry = read.app().rule_registry();
    if registry.is_empty() {
        return Ok(());
    }
    let mut titles = Titles::default();
    let mut live: Vec<Evaluated> = Vec::new();
    if registry
        .metas()
        .iter()
        .any(|m| m.kind == InvariantKind::Document && select(m))
    {
        let mut docs: Vec<Id> = Vec::new();
        {
            let mut stmt = read.conn().prepare_cached(
                "SELECT id FROM pri_core_documents WHERE org_id = ?1 AND date >= ?2 AND date <= ?3
                 ORDER BY date, seq, id",
            )?;
            let rows = stmt.query_map(rusqlite::params![scope.org, scope.from, scope.to], |r| {
                r.get(0)
            })?;
            for r in rows {
                docs.push(r?);
            }
        }
        for id in &docs {
            let Some(data) = recorder_data(&read, id)? else {
                continue;
            };
            live.extend(evaluate_recorder(check, &data, select)?);
        }
    }
    if registry
        .metas()
        .iter()
        .any(|m| m.kind == InvariantKind::State && select(m))
    {
        let area = Area {
            org: Some(scope.org),
            from: Some(scope.from),
            to: Some(scope.to),
        };
        live.extend(evaluate_state(check, &scope.org, &area, select)?);
    }
    let recorded: Vec<StoredFinding> = read.integrity_findings(&FindingFilter {
        org: Some(scope.org),
        ..Default::default()
    })?;
    let (from, to) = (month_of(scope.from), month_of(scope.to));
    let mut used = vec![false; recorded.len()];
    let mut remarks: Vec<Remark> = Vec::new();
    for e in &live {
        let meta = registry.meta(e.rule);
        let title = titles.of(check, e.finding.document)?;
        let row = crate::platform::integrity::FindingRow::of(check, e, &mut titles)?;
        let mut seen = None;
        if let Some(i) = recorded.iter().position(|r| r.matches(&row)) {
            if let Some(u) = used.get_mut(i) {
                *u = true;
            }
            if let Some(r) = recorded.get(i) {
                seen = Some(Seen {
                    first: r.first_seen.clone(),
                    last: r.last_seen.clone(),
                });
            }
        }
        remarks.push(remark_of(meta, &e.finding, e.outcome, title, seen));
    }
    for (i, f) in recorded.iter().enumerate() {
        if used.get(i).is_some_and(|u| *u) {
            continue;
        }
        let in_period = f.period.is_empty() || (f.period >= from && f.period <= to);
        let Some(position) = registry.position(&f.rule) else {
            continue;
        };
        let meta = registry.meta(position);
        if !in_period || !stored(meta) || !ctx.wants(&meta.code) {
            continue;
        }
        // A rule just evaluated live says what holds now, so its old row is not repeated.
        if select(meta) {
            continue;
        }
        let title = titles.of(check, f.recorder)?;
        remarks.push(remark_of_stored(meta, f, title));
    }
    ordinals(&mut remarks);
    out.extend(remarks);
    Ok(())
}

/// What the approval gate would reject now (`ReviewCtx::refusals`): the live findings of the state
/// rules of the module `owner` whose outcome blocks, at the end of the period of `scope`.
pub(crate) fn refusals(
    ctx: &ReviewCtx<'_>,
    scope: &ReviewScope,
    owner: &str,
) -> Result<Vec<crate::platform::review::Refusal>> {
    let check: &CheckCtx<'_> = ctx.check();
    let read = ctx.read();
    let registry = read.app().rule_registry();
    // Selects only the approval rules of the running check's module (no check of the core shows
    // these, because its owner is not a module with approval rules).
    let select = |m: &RuleMeta| {
        m.kind == InvariantKind::State
            && m.gate == Gate::Approve
            && !owner.is_empty()
            && m.owner == owner
            && m.outcome.blocks()
            && ctx.wants(&m.code)
    };
    // The rules are evaluated as the gate does it: over the month in which the period ends (an
    // approval calls `check_rules(org, Period::of(to), …)`).
    let month = kernel::Period::of(scope.to);
    let scope_area = Area {
        org: Some(scope.org),
        from: Some(month.first_day()),
        to: Some(month.last_day()),
    };
    let mut titles = Titles::default();
    let mut remarks = Vec::new();
    for e in evaluate_state(check, &scope.org, &scope_area, &select)? {
        if !e.outcome.blocks() {
            continue;
        }
        let meta = registry.meta(e.rule);
        let title = titles.of(check, e.finding.document)?;
        let mut r = remark_of(meta, &e.finding, e.outcome, title, None);
        // The right is the source's of the review that shows it, not `special:audit` of the rules.
        r.requires.clear();
        r.adapted = true;
        remarks.push(r);
    }
    ordinals(&mut remarks);
    Ok(remarks
        .into_iter()
        .map(crate::platform::review::Refusal::new)
        .collect())
}

/// The adapter `engine.rules` (light).
pub(crate) struct Rules;

impl Review for Rules {
    fn meta(&self) -> ReviewMeta {
        ReviewMeta::new(
            CODE,
            "Правила цілісності обліку",
            "Порушення й знахідки правил цілісності обліку за період: регістри проти проводок, нетипове сальдо рахунків, розрахунки й каса в мінусі, записані знахідки закриття",
            Identity::PerPeriod,
            MarkRule::Same,
            Source::audit(),
        )
        .area("Цілісність обліку")
        .norm(crate::platform::integrity::Basis::new("Закон № 996-XIV", "ст. 9 ч. 3"))
        .cost(crate::platform::integrity::Cost::PerRecorder)
        .since(SINCE)
        .default_on(true)
        .on_panel(false)
    }

    fn run(&self, ctx: &ReviewCtx<'_>, scope: &ReviewScope, out: &mut Vec<Remark>) -> Result<()> {
        let heavy = &crate::platform::review::ReviewRegistry::of(ctx.read().app()).heavy_rules;
        let wants = |m: &RuleMeta| light(m, scope.to, heavy) && ctx.wants(&m.code);
        run_rules(ctx, scope, &wants, &|_| true, out)
    }
}

/// Whether the light review evaluates a rule live. The light review of a month has a budget: what
/// does not fit goes to the heavy review, and the bound is never raised. For a rule it does not
/// evaluate live, the light review shows what a commit or a closing recorded
/// (`led_core_integrity_findings`), and the heavy review evaluates it. These rules are not
/// evaluated live:
/// * a rule with a dry run;
/// * a state rule for a defect of the program (`BUG`: the books against themselves over the whole
///   history, that is the registers against the ledger and the reports against the ledger): the
///   most expensive kind, and nothing the accountant fixes in the data;
/// * a rule of quarterly or annual reporting (`RuleMeta::quarterly`, which the rule declares: the
///   financial statements): it is live only when `to` ends a quarter or a year, the dates of that
///   reporting; a monthly return (the VAT declaration, the payroll reports of a month) is live
///   every month;
/// * a rule the core names for the heavy review (`ReviewRegistry::heavy_rules`: every closed month
///   and its inputs, `engine.closed_month_is_current`).
pub(crate) fn light(m: &RuleMeta, to: chrono::NaiveDate, heavy: &[&str]) -> bool {
    let defect_of_state = m.kind == InvariantKind::State && m.outcome == Outcome::Bug;
    !m.is_recalculation()
        && !defect_of_state
        && !heavy.contains(&m.code.as_str())
        && (!m.is_quarterly() || ends_quarter(to))
}

/// Whether `date` is the last day of a quarter (a date of the reporting).
pub(crate) fn ends_quarter(date: chrono::NaiveDate) -> bool {
    use chrono::Datelike;
    date.month().is_multiple_of(3) && date.succ_opt().is_some_and(|n| n.day() == 1)
}
