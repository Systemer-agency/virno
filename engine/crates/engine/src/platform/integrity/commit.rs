//! The pre-commit check (stage 8 «integrity» of the posting pipeline): it runs the document rules
//! **differentially** for every recorder that the transaction wrote, replaced or deleted.
//!
//! * **The state before the transaction.** Before a transaction's first write of a recorder, the
//!   write API saves the recorder's rows ([`WriteCtx::integrity_before_write`]: two indexed reads,
//!   empty for a new document). A rule with the gate [`Gate::Commit`] and a blocking outcome stops
//!   the commit only when, for (rule, recorder, key), there are more findings or a larger
//!   discrepancy than with those rows. The negative balance control compares with the balance
//!   before the change in the same way (`negative.rs`). A back-dated purchase that makes the
//!   costing rewrite later documents is not blocked by an old finding in one of them; the finding
//!   stays recorded.
//! * **The blast radius of a module.** A business rule ([`Outcome::Business`]) of a module other
//!   than the core blocks only when a primary write of the transaction (not a recalculation by a
//!   calculator) touched a document of that module. Otherwise its finding is recorded and blocks
//!   the closing ([`super::RuleScope`]). A defect of the program ([`Outcome::Bug`]) blocks no
//!   matter whose write introduced it.
//! * **What does not block** (`Warn`/`Info`, a document rule of another gate, a tolerated or
//!   deferred violation, a newer rule in a closed period) is recorded in
//!   `led_core_integrity_findings` for the recorder and replaces its previous findings: reposting
//!   refreshes the findings of a document, unposting clears them.
//!
//! A violation of [`Outcome::Bug`] is error 1008 ([`Error::Integrity`]); a violation of
//! [`Outcome::Business`] is error 1001 with the field and the code of the rule. Either one rolls
//! back the whole transaction.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use kernel::{Decimal, Id};

use super::findings::{Replace, StoredFinding};
use super::index::CORE_MODULE;
use super::meta::{Gate, Outcome, RuleMeta};
use super::run::{Evaluated, Titles, evaluate_recorder, recorder_data, violation};
use super::{CheckCtx, InvariantKind, RecorderData};
use crate::ctx::{ReadCtx, WriteCtx};
use crate::error::{Error, FieldError, Result};

/// The rows of a recorder before its first write in a transaction.
struct Rows {
    entries: Vec<crate::gl::StoredGlEntry>,
    movements: Vec<crate::platform::ledger::registers::StoredMovement>,
}

/// What a transaction remembers for the check before its commit.
#[derive(Default)]
pub struct TxIntegrity {
    /// The rows of every recorder before its first write in the transaction (`None` if it had none,
    /// or if the rules do not judge it).
    baselines: HashMap<Id, Option<Rows>>,
    /// Recorders with a primary write (a document's own posting or unposting, a closing step), not
    /// a recalculation by a calculator: kept both in order and as a set.
    primary: Vec<Id>,
    primary_set: HashSet<Id>,
    /// The stored lock dates read by the write API (`period_lock.rs`), and whether any exists.
    pub(super) locks: HashMap<Id, Option<chrono::NaiveDate>>,
    pub(super) any_lock: Option<bool>,
    /// Non-blocking findings of the rules the write API checks itself (`Invariant::write_time`):
    /// the rule (index in the registry) and the finding, recorded at commit.
    pub(super) written: Vec<(usize, super::Finding)>,
    /// Rows of the closed period deleted by the write API and not written again yet
    /// (`period_lock.rs`).
    pub(super) pending: Vec<super::period_lock::PendingDelete>,
    /// The number of open probes (`WriteCtx::probe`). Their writes are always rolled back, so the
    /// period lock of the write API does not check them (a verification recalculates a closed month
    /// to compare it with the stored rows).
    pub(super) dry: usize,
    /// Ledger state for the guarantees of the write API: the total deltas, the derived writer and
    /// the changes of controlled keys (`platform::ledger::seal`).
    pub(crate) ledger: crate::platform::ledger::seal::LedgerTx,
    /// The documents the transaction wrote, as they were before its first write of each (`None` for
    /// a new one). Kept only when a rule checks the documents themselves
    /// ([`super::Invariant::judges_documents`], Т6 `Covers`): the evaluation of the state before
    /// the transaction reads them ([`CheckCtx::document_judged`]). Rolling back a savepoint or a
    /// dry run restores exactly this state, so the entries stay.
    docs_before: super::DocsBefore,
}

/// A point in a transaction to which the integrity state can be rolled back
/// ([`TxIntegrity::mark`]).
#[derive(Debug, Clone)]
pub(crate) struct Mark {
    primary: usize,
    written: usize,
    /// The rows of the closed period deleted as of the mark (a rollback restores both the rows and
    /// the list).
    pending: Vec<super::period_lock::PendingDelete>,
    ledger: crate::platform::ledger::seal::LedgerMark,
}

impl TxIntegrity {
    /// A probe starts ([`WriteCtx::probe`]).
    pub(crate) fn enter_dry(&mut self) {
        self.dry += 1;
    }

    /// A dry run ends.
    pub(crate) fn leave_dry(&mut self) {
        self.dry = self.dry.saturating_sub(1);
    }

    /// A mark to which the primary writes can be rolled back ([`WriteCtx::savepoint`], `probe`).
    /// The baselines stay: a rollback restores exactly the rows they hold.
    pub(crate) fn mark(&self) -> Mark {
        Mark {
            primary: self.primary.len(),
            written: self.written.len(),
            pending: self.pending.clone(),
            ledger: self.ledger.mark(),
        }
    }

    pub(crate) fn rollback_to(&mut self, mark: Mark) {
        if mark.primary < self.primary.len() {
            for id in self.primary.drain(mark.primary..) {
                self.primary_set.remove(&id);
            }
        }
        self.written.truncate(mark.written);
        self.pending = mark.pending;
        self.ledger.rollback_to(mark.ledger);
        // A rolled back savepoint may have changed a lock date.
        self.locks.clear();
        self.any_lock = None;
    }
}

impl crate::app::App {
    /// Runs `f` as code of `module` in a savepoint of `conn` and checks the rules of the books on
    /// what it wrote ([`WriteCtx::check_invariants`]) before releasing the savepoint. An error from
    /// `f` or from the rules rolls back everything `f` wrote. This is for the root of composition
    /// outside the dispatcher: the server runs the builders of a module's sample documents
    /// (`print::samples`) on behalf of that module, so the checks of who owns an information
    /// register, a calculator or a rule see the module, not «code without a module». The
    /// application is `&mut`, and module code only gets `&App` from its context, so it cannot write
    /// as another module this way. `&mut Connection` alone would not guarantee that, since a module
    /// can open its own connection to the same database (`App::open` with `Connection::path`;
    /// `engine-seal` `write_as_another_module.rs`). `module` must be a module of the application.
    pub fn write_as_module<R>(
        &mut self,
        conn: &mut rusqlite::Connection,
        module: &str,
        f: impl FnOnce(&mut WriteCtx<'_>) -> Result<R>,
    ) -> Result<R> {
        crate::platform::acting::refuse_in_module_code("App::write_as_module")?;
        if !self.modules().iter().any(|m| m.code == module) {
            return Err(Error::internal(format!(
                "модуль «{module}» не зареєстровано: від його імені писати нікому"
            )));
        }
        let conn: &rusqlite::Connection = conn;
        // The root of the composition writes as the module: its code may call methods
        // (`WriteCtx::call_method`, the print samples).
        let within = crate::platform::api::access::key::root(self);
        let mut ctx = WriteCtx::new(self, conn).within(within);
        ctx.savepoint(|c| {
            let r = c.as_module(module, f)?;
            c.check_invariants()?;
            Ok(r)
        })
    }
}

impl WriteCtx<'_> {
    /// Called by the write API before it writes or deletes rows of a recorder: on the first
    /// write of the recorder in this transaction its rows are kept for the differential check.
    pub(crate) fn integrity_before_write(&mut self, recorder: &Id) -> Result<()> {
        self.capture_before_write(recorder)?;
        // A dry run is rolled back and never checked: the recorder's first write after it saves the
        // same rows (a verification that recalculates the whole history reads no baselines).
        if self.integrity_state().dry > 0 || self.integrity_state().baselines.contains_key(recorder)
        {
            return Ok(());
        }
        let read = self.read();
        // Only the rows: the document (type, organization, date) is read at the commit.
        let rows = if read.app().rule_registry().has_commit_rules() {
            let movements = read.recorder_movements(recorder)?;
            let entries = read.gl_entries(&crate::gl::EntryQuery {
                recorder: Some(*recorder),
                ..Default::default()
            })?;
            (!movements.is_empty() || !entries.is_empty()).then_some(Rows { entries, movements })
        } else {
            None
        };
        self.integrity_state().baselines.insert(*recorder, rows);
        Ok(())
    }

    /// Called by the write API before it inserts (`existed = false`) or updates the row of document
    /// `id`. On the document's first write in this transaction, its state is saved to evaluate the
    /// state before the transaction, but only when a rule checks the documents themselves (Т6
    /// `Covers`).
    pub(crate) fn integrity_before_document_write(&mut self, id: &Id, existed: bool) -> Result<()> {
        if !self.app().rule_registry().judges_documents()
            || self.integrity_state().docs_before.contains_key(id)
        {
            return Ok(());
        }
        let before = if existed {
            self.read().document_opt(id)?
        } else {
            None
        };
        self.integrity_state().docs_before.insert(*id, before);
        Ok(())
    }

    /// Called by the write API after it writes or deletes a recorder's rows with `source` (`None`
    /// means every source, as when a document's movements are removed): a write from any source
    /// other than a calculator is a primary write.
    pub(crate) fn integrity_after_write(&mut self, recorder: &Id, source: Option<&str>) {
        let recalculation =
            source.is_some_and(|s| self.app().calculators().iter().any(|c| c.code() == s));
        let state = self.integrity_state();
        if !recalculation && state.primary_set.insert(*recorder) {
            state.primary.push(*recorder);
        }
    }

    /// Checks the document rules for every recorder whose movements or entries this transaction
    /// wrote, replaced or deleted (including writes by calculators and closing steps), then forgets
    /// these recorders; see the module documentation. The dispatcher calls it before every commit,
    /// after the calculators. Before the rules it runs the balance control of the derived writes
    /// (stage 7 for every source), and after them it seals the ledger (stage 9: the monthly totals
    /// and the journal of the movements, `platform::ledger::seal`). Every path that commits writes
    /// of the ledger goes through here. Internal: if a use case called it mid-transaction, it would
    /// take the touched recorders and seal the ledger before the dispatcher does. The root of
    /// composition reaches it through [`crate::App::write_as_module`].
    pub(crate) fn check_invariants(&mut self) -> Result<()> {
        // The rules of the books are the same whoever made the call.
        crate::platform::acting::as_system(|| self.check_invariants_of_the_call())
    }

    fn check_invariants_of_the_call(&mut self) -> Result<()> {
        // A savepoint found the transaction lost, but the caller carried on: nothing commits.
        self.refuse_if_lost()?;
        // Rows of the closed period deleted and not written again.
        use store::perf::span;
        let pending = std::mem::take(&mut self.integrity_state().pending);
        if !pending.is_empty() {
            span("commit:locked_deletes").run(|| self.judge_locked_deletes(pending))?;
        }
        // Stage 7 control for every source: the keys the calculators changed.
        span("commit:derived_balances").run(|| self.control_derived_balances())?;
        let recorders = self.take_touched();
        let mut tx = std::mem::take(self.integrity_state());
        let ledger = std::mem::take(&mut tx.ledger);
        span("commit:judge").run(|| self.judge_commit(&recorders, tx))?;
        // 9 seal: the monthly totals and the journal of the movements
        span("commit:seal_ledger").run(|| self.seal_ledger(&recorders, ledger))?;
        // The module marks of the documents the call touched.
        span("commit:marks").run(|| self.refresh_marks(&recorders))
    }

    /// Stage 8 of the commit: the verdict of the document rules for the touched recorders and
    /// the findings they record.
    fn judge_commit(&mut self, recorders: &[Id], tx: TxIntegrity) -> Result<()> {
        if recorders.is_empty() && tx.written.is_empty() {
            return Ok(());
        }
        let read = self.read();
        // The rules only read here (the findings are written below), so every version of a norm is
        // read once for all of them, not once per row of a document (otherwise a payroll of 200
        // people reads the versions of its norms 2 282 times).
        let memo = crate::platform::ledger::norms::NormMemo::enter(self.conn());
        let mut verdict = judge(&read, recorders, &tx)?;
        let unbound = written_findings(&read, recorders, &tx.written, &mut verdict)?;
        drop(memo);

        if !verdict.bugs.is_empty() {
            for v in &verdict.bugs {
                tracing::error!(
                    rule = %v.code,
                    document = ?v.document,
                    title = ?v.document_title,
                    details = %v.details,
                    "integrity violation: {}",
                    v.message
                );
            }
            return Err(Error::Integrity {
                violations: verdict.bugs,
            });
        }
        if !verdict.business.is_empty() {
            return Err(Error::Validation {
                messages: verdict.business,
            });
        }
        let any_recorded = !verdict.recorded.is_empty() || !unbound.is_empty();
        if !any_recorded && !read.has_integrity_findings()? {
            return Ok(());
        }
        let mut by_recorder: BTreeMap<usize, Vec<StoredFinding>> = BTreeMap::new();
        for (i, f) in verdict.recorded {
            by_recorder.entry(i).or_default().push(f);
        }
        // The rules the commit ran; the findings of the other rules (those of the approval) stay.
        let codes: Vec<String> = self
            .app()
            .rule_registry()
            .metas()
            .iter()
            .filter(|m| m.kind == InvariantKind::Document && at_commit(m))
            .map(|m| m.code.clone())
            .collect();
        for (i, id) in recorders.iter().enumerate() {
            // saturate: a recorder no rule found anything for gets an empty list, which clears its old findings
            let rows = by_recorder.remove(&i).unwrap_or_default();
            self.replace_findings(Replace::Recorder(*id, Some(&codes)), rows)?;
        }
        // Findings of the write API without a recorder of this transaction (an information record
        // without a recorder): kept for the month of their date.
        let mut by_period: BTreeMap<(Id, String, String), Vec<StoredFinding>> = BTreeMap::new();
        for f in unbound {
            by_period
                .entry((f.org, f.period.clone(), f.rule.clone()))
                .or_default()
                .push(f);
        }
        for ((org, period, rule), rows) in by_period {
            self.replace_findings(Replace::Period(org, period, &[rule]), rows)?;
        }
        Ok(())
    }
}

/// The findings the write API recorded in this transaction (`TxIntegrity::written`): those of a
/// touched recorder join its findings, the others are returned (kept for their month).
fn written_findings(
    read: &ReadCtx<'_>,
    recorders: &[Id],
    written: &[(usize, super::Finding)],
    verdict: &mut Verdict,
) -> Result<Vec<StoredFinding>> {
    let mut unbound = Vec::new();
    if written.is_empty() {
        return Ok(unbound);
    }
    let check = CheckCtx::new(*read)?;
    for (rule, finding) in written {
        let e = super::run::Evaluated {
            rule: *rule,
            key: finding.effective_key().to_string(),
            outcome: read.app().rule_registry().meta(*rule).outcome,
            finding: finding.clone(),
            failed: false,
        };
        let row = StoredFinding::of(&check, &e);
        match finding
            .document
            .and_then(|d| recorders.iter().position(|r| *r == d))
        {
            // Record each key of a recorder only once (several calculators may rewrite a document).
            Some(pos) => {
                if !verdict
                    .recorded
                    .iter()
                    .any(|(p, f)| *p == pos && f.rule == row.rule && f.key == row.key)
                {
                    verdict.recorded.push((pos, row));
                }
            }
            None => {
                if !unbound.iter().any(|f: &StoredFinding| {
                    f.rule == row.rule && f.key == row.key && f.org == row.org
                }) {
                    unbound.push(row);
                }
            }
        }
    }
    Ok(unbound)
}

/// What the check decided.
#[derive(Default)]
struct Verdict {
    /// Violations of [`Outcome::Bug`] that stop the commit (1008).
    bugs: Vec<crate::platform::integrity::Violation>,
    /// Violations of [`Outcome::Business`] that stop the commit (1001).
    business: Vec<FieldError>,
    /// Findings to record, with the position of their recorder in the touched list.
    recorded: Vec<(usize, StoredFinding)>,
}

/// The number of findings and the sum of their discrepancies for one (rule, key).
#[derive(Default, Clone, Copy)]
struct Size {
    count: usize,
    total: Decimal,
}

fn sizes(found: &[Evaluated]) -> HashMap<(usize, String), Size> {
    let mut out: HashMap<(usize, String), Size> = HashMap::new();
    for e in found {
        let s = out.entry((e.rule, e.key.clone())).or_default();
        s.count += 1;
        s.total += e.finding.effective_magnitude();
    }
    out
}

/// Document rules the commit runs: those of the commit gate, and of the closing gate (their
/// findings are recorded for the closing).
fn at_commit(meta: &RuleMeta) -> bool {
    matches!(meta.gate, Gate::Commit | Gate::Close)
}

fn judge(read: &ReadCtx<'_>, recorders: &[Id], tx: &TxIntegrity) -> Result<Verdict> {
    let mut verdict = Verdict::default();
    let registry = read.app().rule_registry();
    if registry.is_empty() {
        return Ok(verdict);
    }
    let check = CheckCtx::new(*read)?;
    // The state before the transaction for the rules that judge the documents themselves: the
    // documents read as they were before it (made once, when a rule needs it).
    let mut before_check: Option<CheckCtx<'_>> = None;
    let docs_before = std::rc::Rc::new(tx.docs_before.clone());
    let mut titles = Titles::default();
    let mut primary_modules: Option<BTreeSet<String>> = None;
    for (pos, id) in recorders.iter().enumerate() {
        let Some(data) = recorder_data(read, id)? else {
            continue;
        };
        let found = evaluate_recorder(&check, &data, &at_commit)?;
        if found.is_empty() {
            continue;
        }
        // A rule that failed to run does not stop the write: its finding is recorded, and the
        // closing stops on it.
        let blocking = |e: &Evaluated| {
            let meta = registry.meta(e.rule);
            meta.gate == Gate::Commit && e.outcome.blocks() && !e.failed
        };
        // The state before the transaction, evaluated only when something may block.
        let before = if found.iter().any(blocking) {
            let rows = tx.baselines.get(id).and_then(Option::as_ref);
            if rows.is_none() && !registry.judges_documents() {
                HashMap::new()
            } else {
                // With no rows before, only the rules on the documents themselves check the
                // recorder (an unposted or new document: the state before says what it was).
                let (entries, movements) = match rows {
                    Some(r) => (r.entries.clone(), r.movements.clone()),
                    None => (Vec::new(), Vec::new()),
                };
                let before = RecorderData {
                    entries,
                    movements,
                    ..data.clone()
                };
                if registry.judges_documents() && before_check.is_none() {
                    before_check = Some(CheckCtx::before_transaction(
                        *read,
                        std::rc::Rc::clone(&docs_before),
                    )?);
                }
                let ctx = match &before_check {
                    Some(c) => c,
                    None => &check,
                };
                sizes(&evaluate_recorder(ctx, &before, &|m| {
                    m.gate == Gate::Commit && m.outcome.blocks()
                })?)
            }
        } else {
            HashMap::new()
        };
        let after = sizes(&found);
        for e in found {
            if !blocking(&e) {
                verdict.recorded.push((pos, StoredFinding::of(&check, &e)));
                continue;
            }
            let key = (e.rule, e.key.clone());
            // saturate: a key without findings after the write has a zero size (no findings, no total)
            let now = after.get(&key).copied().unwrap_or_default();
            // saturate: a key without findings before the write has a zero size, so any finding of it now is worse
            let was = before.get(&key).copied().unwrap_or_default();
            let worse = now.count > was.count || now.total > was.total;
            let meta = registry.meta(e.rule);
            if primary_modules.is_none() && e.outcome != Outcome::Bug && meta.owner != CORE_MODULE {
                primary_modules = Some(modules_of(read, &tx.primary)?);
            }
            let eligible = e.outcome == Outcome::Bug
                || meta.owner == CORE_MODULE
                || primary_modules
                    .as_ref()
                    .is_some_and(|m| m.contains(&meta.owner));
            if !(worse && eligible) {
                verdict.recorded.push((pos, StoredFinding::of(&check, &e)));
            } else if e.outcome == Outcome::Bug {
                verdict.bugs.push(violation(&check, &e, &mut titles)?);
            } else {
                let mut m = FieldError::new(
                    // saturate: a finding without a field is a message of the whole document (an empty field path)
                    e.finding.field.clone().unwrap_or_default(),
                    e.finding.message.clone(),
                );
                m.code = Some(meta.code.clone());
                verdict.business.push(m);
            }
        }
    }
    Ok(verdict)
}

/// The modules of the document types of the recorders with a primary write. A recorder deleted in
/// the transaction no longer has a type. A database error is returned as an error, not treated as
/// «no module», which would let a business rule of the module pass.
fn modules_of(read: &ReadCtx<'_>, recorders: &[Id]) -> Result<BTreeSet<String>> {
    let mut out = BTreeSet::new();
    for id in recorders {
        let ty: Option<String> = rusqlite::OptionalExtension::optional(
            read.conn()
                .prepare_cached("SELECT type FROM pri_core_documents WHERE id = ?1")?
                .query_row([id], |r| r.get(0)),
        )?;
        if let Some(meta) = ty.and_then(|t| read.app().document_meta(&t)) {
            out.insert(meta.module.clone());
        }
    }
    Ok(out)
}
