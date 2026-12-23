//! The registry rules for an organization's month at a closing step (gate [`Gate::Close`]) or at
//! the approval of the reporting ([`Gate::Approve`]), reported as closing diagnostics. Closing
//! diagnostics that are really invariants (`stock_gl_mismatch`, `wip_mismatch`, `balance_mismatch`,
//! …) move into the registry one by one, and the step calls [`WriteCtx::check_rules`] instead of
//! running its own check: one check, one rule.

use kernel::{Id, Period};

use super::findings::{Replace, StoredFinding};
use super::meta::{Gate, Outcome, RuleMeta};
use super::run::{Evaluated, evaluate_recorder, evaluate_state, month_of, recorder_data};
use super::{Area, CheckCtx, InvariantKind};
use crate::ctx::WriteCtx;
use crate::error::Result;
use crate::platform::closing::{Diagnostic, Link, Severity};

/// Which rules a closing step runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RuleScope {
    /// Every rule of the gate.
    All,
    /// The rules of an area ([`RuleMeta::area`]: `mirror`, `closing`, a module code).
    Area(String),
    /// The rules with these codes.
    Rules(Vec<String>),
}

impl RuleScope {
    pub fn area(area: &str) -> Self {
        RuleScope::Area(area.to_string())
    }

    pub fn rules(codes: &[&str]) -> Self {
        RuleScope::Rules(codes.iter().map(|c| c.to_string()).collect())
    }

    pub fn matches(&self, meta: &RuleMeta) -> bool {
        match self {
            RuleScope::All => true,
            RuleScope::Area(a) => meta.area == *a,
            RuleScope::Rules(codes) => codes.contains(&meta.code),
        }
    }
}

fn severity(outcome: Outcome) -> Severity {
    match outcome {
        Outcome::Bug | Outcome::Business => Severity::Error,
        Outcome::Warn => Severity::Warning,
        Outcome::Info => Severity::Info,
    }
}

impl WriteCtx<'_> {
    /// Runs the rules of `scope` that block at `gate` or earlier (for [`Gate::Close`], the rules of
    /// the commit and of the closing; for [`Gate::Approve`], those and the rules of the approval)
    /// for month `period` of `org`, and returns their findings as closing diagnostics:
    /// * document rules run for every document of the organization dated in the month, and state
    ///   rules for the month's balances (`Area {org, from: 1st, to: last day}`). A violation that
    ///   the commit tolerated (it was older than the transaction) or deferred (a business rule of a
    ///   module whose documents were touched only by recalculation) is found again here and stops
    ///   the closing;
    /// * severity follows the effective outcome: Bug and Business are errors (they block the
    ///   closing); Warn is a warning (with its deadline: an error after it, `Diagnostic::until`,
    ///   applied to the outcome of a registered step); Info is info. A finding that the rule was
    ///   not run on something ([`super::run::Evaluated::failed`]: the rule failed, or a norm it
    ///   reads has no version on the date) is an error whatever the outcome. A rule added after the
    ///   month was closed (per its rule set stamp) gives a warning until the month is reopened;
    /// * `code` is the code of the rule; `cause`, `fix`, `link`, `deadline` come from the finding
    ///   (the link defaults to its document).
    ///
    /// The findings are recorded in `led_core_integrity_findings`, replacing what the month's
    /// documents and balances had for these rules.
    pub fn check_rules(
        &mut self,
        org: &Id,
        period: Period,
        scope: &RuleScope,
        gate: Gate,
    ) -> Result<Vec<Diagnostic>> {
        let read = self.read();
        let registry = read.app().rule_registry();
        let select = |m: &RuleMeta| m.gate.blocks() && m.gate <= gate && scope.matches(m);
        // The rules the write API checks itself are not evaluated here: their findings stay.
        let codes = |kind: InvariantKind| -> Vec<String> {
            registry
                .metas()
                .iter()
                .enumerate()
                .filter(|(i, m)| m.kind == kind && select(m) && !registry.is_write_time(*i))
                .map(|(_, m)| m.code.clone())
                .collect()
        };
        let (doc_codes, state_codes) =
            (codes(InvariantKind::Document), codes(InvariantKind::State));
        // The state rules read the totals instead of every row; the totals include this
        // transaction's rows too (`ledger::folds`).
        let check = CheckCtx::new(read)?;
        let (from, to) = (period.first_day(), period.last_day());
        let mut found: Vec<Evaluated> = Vec::new();
        let mut by_recorder: Vec<(Id, Vec<StoredFinding>)> = Vec::new();
        if !doc_codes.is_empty() {
            let docs: Vec<Id> = {
                let mut stmt = read.conn().prepare_cached(
                    "SELECT id FROM pri_core_documents WHERE org_id = ?1 AND date >= ?2 AND date <= ?3
                     ORDER BY date, seq, id",
                )?;
                let rows = stmt.query_map(rusqlite::params![org, from, to], |r| r.get(0))?;
                rows.collect::<rusqlite::Result<_>>()?
            };
            for id in docs {
                let Some(data) = recorder_data(&read, &id)? else {
                    continue;
                };
                let list = evaluate_recorder(&check, &data, &select)?;
                by_recorder.push((
                    id,
                    list.iter().map(|e| StoredFinding::of(&check, e)).collect(),
                ));
                found.extend(list);
            }
        }
        let area = Area {
            org: Some(*org),
            from: Some(from),
            to: Some(to),
        };
        let state = if state_codes.is_empty() {
            Vec::new()
        } else {
            evaluate_state(&check, org, &area, &select)?
        };
        // A finding about the balances belongs to the month, not to a recorder (it may name the
        // closing document: then that is its link).
        let state_rows: Vec<StoredFinding> = state
            .iter()
            .map(|e| {
                let mut r = StoredFinding::of(&check, e);
                if r.link.is_none() {
                    r.link = r.recorder.map(|id| Link::Document { id });
                }
                r.recorder = None;
                r
            })
            .collect();
        found.extend(state);
        let out = found
            .iter()
            .map(|e| {
                let meta = registry.meta(e.rule);
                // A rule not run on something (it failed, a norm it reads has no version on the
                // date) stops the closing whatever its outcome: the month is not closed on a check
                // that was not made.
                let level = if e.failed {
                    Severity::Error
                } else {
                    severity(e.outcome)
                };
                Diagnostic::of_finding(level, &meta.code, &e.finding)
            })
            .collect();
        for (id, rows) in by_recorder {
            self.replace_findings(Replace::Recorder(id, Some(&doc_codes)), rows)?;
        }
        if !state_codes.is_empty() {
            self.replace_findings(
                Replace::Period(*org, month_of(from), &state_codes),
                state_rows,
            )?;
        }
        Ok(out)
    }
}
