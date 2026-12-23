//! `engine.period_lock_movements` (level L0): the platform write API does not insert or delete GL
//! entries, register movements, costing requests or information records of an organization dated on
//! or before its lock date, whoever writes them (a document, a calculator, a closing step, a
//! module's RPC). `check_period_open` guards the documents themselves
//! (`engine.period_lock_documents`); this rule closes the paths that do not go through a document
//! of the locked period.
//!
//! Each write is judged by the lock date in force at that moment (seeding a year closes its months
//! one by one inside one transaction). Deleting a row of the closed period is no change if the same
//! transaction writes it back unchanged (a document of the closed month recomputed for an event of
//! an open day, such as the registration of its tax invoice in the ЄРПН); what stays deleted at the
//! commit is a violation. An information record of a document is judged by the date of the
//! document: an order of an open month may set terms from an earlier day, and the figures of the
//! closed period stay. A dry run is not judged, because its writes are always rolled back (a
//! verification recomputes a closed month to compare it with the stored rows).
//!
//! Changing the details of the order on the accounting policy for an edition in force from a locked
//! day (`policy.set`, [`PeriodOperation::OrderRequisites`]) rewrites its record with the options
//! unchanged: the number and the date of an administrative document are not figures.
//!
//! The one operation that legitimately rewrites a locked month is the closing run of that month
//! (re-closing it, with its steps and the recalculations they trigger). It runs inside an explicit
//! [`PeriodKey`] ([`WriteCtx::with_period_key`]), which opens the days from the first day of the
//! closed month for that call only; nothing about the lock is stored. A reopening first moves the
//! stored lock before the month (`closing.month.reopen`), and a migration respects the lock
//! (`mod-migration` reports `period_locked`), so neither needs a key.
//!
//! Закон № 996-XIV ст. 9 ч. 5 (операції відображаються в тому звітному періоді, в якому їх
//! здійснено), ч. 7 (запобігання несанкціонованому та непомітному виправленню записів); Положення
//! № 88 п. 4.11 (виправлення — у періоді, коли помилку виявлено).

use crate::platform::ledger::canonical::stored_line;
use crate::platform::ledger::columns::{GlEntryRow, RegMovementRow};
use crate::typed::{AnyDocRef, BookColumns};
use chrono::NaiveDate;
use kernel::Id;
use serde_json::json;

use super::{Finding, Violation};
use crate::ctx::{ReadCtx, WriteCtx};
use crate::error::{Error, Result};
use crate::platform::integrity::meta::Outcome;
use crate::platform::sql;

/// Days of a conditionally closed period that an operation opens to changes, with the reason
/// given for it (a year whose annual financial statements are filed).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuardedOpening {
    pub year: i32,
    pub reason: String,
}

/// Guards moving the lock date back (`period.lock.set`): decides whether opening the days
/// `from..=to` of `org` needs a reason. The accounting core sets it ([`PeriodGuardSlot`],
/// `accounting::closing::filed_year`): a year with filed annual statements opens only with a reason
/// (without one, an error on the field `reason`). Without a guard nothing is protected. It is not a
/// port but an inversion of the layers inside the core, which no module provides.
pub trait PeriodOpenGuard: Send + Sync {
    fn check(
        &self,
        ctx: &ReadCtx<'_>,
        org: &Id,
        from: NaiveDate,
        to: NaiveDate,
        reason: Option<&str>,
    ) -> Result<Option<GuardedOpening>>;
}

/// The guard of the accounting core (a slot of the core, not a point: a module cannot set it).
#[derive(Default)]
pub(crate) struct PeriodGuardSlot(pub Option<std::sync::Arc<dyn PeriodOpenGuard>>);

/// The rule code.
pub const PERIOD_LOCK_MOVEMENTS: &str = "engine.period_lock_movements";

/// What an explicit operation of a locked period is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PeriodOperation {
    /// The closing run of a month (`mod-closing`, the orchestrator): the month and what its
    /// steps recalculate after it.
    ClosingRun,
    /// A verification inside a dry run (`integrity.repost.start`): it reposts documents of a
    /// locked period to compare their rows, and everything is rolled back.
    Verification,
    /// Changes the details of the order on the accounting policy (number, date, place, ground of a
    /// change) for an edition in force from a locked day (`policy.set`): its record is written
    /// again with the options unchanged, so no figure of the closed period changes and nothing is
    /// recalculated.
    OrderRequisites,
}

/// An explicit operation that may write into the locked period of an organization: the days
/// from `from` are open for the call that runs it ([`WriteCtx::with_period_key`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PeriodKey {
    pub org: Id,
    /// The first open day (the first day of the month the closing runs for).
    pub from: NaiveDate,
    pub operation: PeriodOperation,
}

impl PeriodKey {
    /// The closing run of the month starting on `first_day`.
    pub fn closing_run(org: Id, first_day: NaiveDate) -> Self {
        PeriodKey {
            org,
            from: first_day,
            operation: PeriodOperation::ClosingRun,
        }
    }

    /// A verification from `from` inside a dry run (nothing it writes is kept).
    pub fn verification(org: Id, from: NaiveDate) -> Self {
        PeriodKey {
            org,
            from,
            operation: PeriodOperation::Verification,
        }
    }
}

/// The lock date of `org` under the explicit operation `key`: the stored lock date, or the day
/// before the key's first open day when the key opens part of the locked period.
pub(crate) fn effective_lock(
    key: Option<PeriodKey>,
    org: &Id,
    stored: Option<NaiveDate>,
) -> Option<NaiveDate> {
    match (key, stored) {
        (Some(k), Some(lock)) if k.org == *org && lock >= k.from => k.from.pred_opt(),
        _ => stored,
    }
}

/// A row of the closed period deleted by the transaction and not written again (yet).
#[derive(Debug, Clone)]
pub(crate) struct PendingDelete {
    pub(crate) recorder: Id,
    pub(crate) org: Id,
    pub(crate) what: LockedRow,
    pub(crate) date: NaiveDate,
    pub(crate) lock: NaiveDate,
    /// The canonical line of the row ([`crate::platform::ledger::canonical`]): the guarded columns
    /// without the row id and the line number (a rewrite of a document renumbers its rows).
    line: Vec<u8>,
    /// The calculator that deleted the row (`platform::ledger::derived`).
    derived: Option<String>,
}

impl WriteCtx<'_> {
    /// At the commit, the rows of the closed period that the transaction deleted and did not write
    /// again are violations of [`PERIOD_LOCK_MOVEMENTS`], the earliest one per (recorder, table):
    /// error 1002 with the outcome `BUSINESS`, a finding with `WARN`.
    pub(crate) fn judge_locked_deletes(&mut self, pending: Vec<PendingDelete>) -> Result<()> {
        let mut first: Vec<PendingDelete> = Vec::new();
        for p in pending {
            match first
                .iter_mut()
                .find(|f| f.recorder == p.recorder && f.what == p.what)
            {
                Some(f) if p.date < f.date => *f = p,
                Some(_) => {}
                None => first.push(p),
            }
        }
        for p in first {
            if let Some(calc) = &p.derived {
                let finding = Finding::new(format!(
                    "Вилучено {} з датою {} у закритому періоді (дата заборони змін {})",
                    p.what.text(),
                    kernel::format_date_ua(p.date),
                    kernel::format_date_ua(p.lock)
                ))
                .org(p.org)
                .document(p.recorder)
                .at(p.date)
                .key(json!({"table": p.what.code(), "date": p.date, "calculator": calc}))
                .details(
                    json!({"table": p.what.code(), "date": p.date, "lockDate": p.lock,
                    "deleted": true, "calculator": calc}),
                );
                self.write_rule_violation(
                    crate::platform::ledger::derived::DERIVED_WRITE_SCOPE,
                    finding,
                    Error::internal(format!(
                        "калькулятор «{calc}» вилучив рядки закритого періоду"
                    )),
                )?;
            }
            let error = Error::PeriodLocked {
                date: p.date,
                lock_date: p.lock,
                by: crate::audit::lock_author(&self.read(), &p.org)?
                    .map(|(name, at)| format!("{name}, {}", crate::audit::diff::when_text(&at))),
                hint: None,
            };
            let finding = Finding::new(format!(
                "Вилучено {} з датою {} у закритому періоді (дата заборони змін {})",
                p.what.text(),
                kernel::format_date_ua(p.date),
                kernel::format_date_ua(p.lock)
            ))
            .org(p.org)
            .document(p.recorder)
            .at(p.date)
            .key(json!({"table": p.what.code(), "date": p.date}))
            .details(json!({"table": p.what.code(), "date": p.date, "lockDate": p.lock, "deleted": true}));
            self.write_rule_violation(PERIOD_LOCK_MOVEMENTS, finding, error)?;
        }
        Ok(())
    }
}

/// How the rows of a table are matched by their canonical line ([`LockedRow::lines`]).
#[derive(Clone, Copy)]
struct LineOf {
    table: &'static str,
    guarded: &'static str,
    read: fn(&rusqlite::Row<'_>, usize) -> Result<Vec<u8>>,
}

/// What the write API writes or deletes, for the text of a finding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LockedRow {
    Entry,
    Movement,
    CostingRequest,
    InfoRecord,
}

impl LockedRow {
    fn code(self) -> &'static str {
        match self {
            LockedRow::Entry => "led_core_gl_entries",
            LockedRow::Movement => "led_core_reg_movements",
            LockedRow::CostingRequest => "led_core_costing_requests",
            LockedRow::InfoRecord => "pri_core_info_records",
        }
    }

    /// For the rows that a deletion is matched against by canonical line
    /// ([`WriteCtx::guard_locked_delete`]), returns the table, the guarded columns and the line
    /// reader: entries and movements only. Costing requests and information register records are
    /// guarded as a whole ([`WriteCtx::guard_locked_period`]), so they have none.
    fn lines(self) -> Option<LineOf> {
        match self {
            LockedRow::Entry => Some(LineOf {
                table: <GlEntryRow<'static> as BookColumns>::TABLE,
                guarded: <GlEntryRow<'static> as BookColumns>::GUARDED_COLUMNS,
                read: stored_line::<GlEntryRow<'static>>,
            }),
            LockedRow::Movement => Some(LineOf {
                table: <RegMovementRow<'static> as BookColumns>::TABLE,
                guarded: <RegMovementRow<'static> as BookColumns>::GUARDED_COLUMNS,
                read: stored_line::<RegMovementRow<'static>>,
            }),
            LockedRow::CostingRequest | LockedRow::InfoRecord => None,
        }
    }

    fn text(self) -> &'static str {
        match self {
            LockedRow::Entry => "проводки",
            LockedRow::Movement => "рухи регістрів",
            LockedRow::CostingRequest => "запити собівартості",
            LockedRow::InfoRecord => "записи відомостей",
        }
    }
}

impl<'a> WriteCtx<'a> {
    /// Runs `f` with the days of `key` open: for every read and write of `f` the organization's
    /// lock date reads as the day before `key.from`, so documents of the month may be posted and
    /// entries and movements dated in it written. Nothing is stored, and the previous key is
    /// restored afterwards, also on an error. Internal to the engine (the closing run, the
    /// verification of the posting, the details of the policy order): a module does not open a
    /// closed period.
    pub(crate) fn with_period_key<R>(
        &mut self,
        key: PeriodKey,
        f: impl FnOnce(&mut WriteCtx<'a>) -> Result<R>,
    ) -> Result<R> {
        let previous = self.swap_period_key(Some(key));
        let result = f(self);
        self.swap_period_key(previous);
        result
    }

    /// The stored lock date of an organization, read once per transaction (forgotten when the
    /// lock changes or a savepoint rolls back).
    fn stored_lock_cached(&mut self, org: &Id) -> Result<Option<NaiveDate>> {
        if let Some(lock) = self.integrity_state().locks.get(org) {
            return Ok(*lock);
        }
        let lock = self.read().stored_lock_date(org)?;
        self.integrity_state().locks.insert(*org, lock);
        Ok(lock)
    }

    /// Whether any organization has a lock date (one read per transaction).
    fn any_lock_cached(&mut self) -> Result<bool> {
        if let Some(any) = self.integrity_state().any_lock {
            return Ok(any);
        }
        let any: bool = self
            .conn()
            .prepare_cached("SELECT EXISTS(SELECT 1 FROM pri_core_period_locks)")?
            .query_row([], |r| r.get(0))?;
        self.integrity_state().any_lock = Some(any);
        Ok(any)
    }

    /// Forgets the lock dates read by this transaction (`set_period_lock`).
    pub(crate) fn forget_lock_dates(&mut self) {
        let state = self.integrity_state();
        state.locks.clear();
        state.any_lock = None;
    }

    /// The write API calls this before it writes or deletes `what` of `org` dated `date` (for a
    /// recorder, if given). A date on or before the effective lock date violates
    /// [`PERIOD_LOCK_MOVEMENTS`]: with the outcome `BUSINESS` the call fails with 1002 (the text of
    /// `check_period_open`), with `WARN` the finding is recorded.
    pub(crate) fn guard_locked_period(
        &mut self,
        org: &Id,
        date: NaiveDate,
        recorder: Option<AnyDocRef>,
        what: LockedRow,
    ) -> Result<()> {
        let Some(lock) = self.lock_for_write(org)? else {
            return Ok(());
        };
        if date > lock {
            return Ok(());
        }
        let error = match self.read().check_period_open(org, date) {
            Err(e) => e,
            Ok(()) => Error::PeriodLocked {
                date,
                lock_date: lock,
                by: None,
                hint: None,
            },
        };
        let mut finding = Finding::new(format!(
            "Записано {} з датою {} у закритому періоді (дата заборони змін {})",
            what.text(),
            kernel::format_date_ua(date),
            kernel::format_date_ua(lock)
        ))
        .org(*org)
        .at(date)
        .key(json!({"table": what.code(), "date": date}))
        .details(json!({"table": what.code(), "date": date, "lockDate": lock}));
        if let Some(r) = recorder {
            finding = finding.document(r.id());
        }
        // A calculator writing into the closed period is a defect of the program, reported first
        // under its own rule; the period lock still judges the write.
        self.derived_locked_write(
            finding.clone(),
            Error::internal(format!(
                "калькулятор записує {} у закритому періоді",
                what.text()
            )),
        )?;
        self.write_rule_violation(PERIOD_LOCK_MOVEMENTS, finding, error)
    }

    /// [`WriteCtx::guard_locked_period`] for an information record of `org` valid from `period`. A
    /// record written by a document of an open period may be valid from an earlier day, for example
    /// an order of an open month that changes the terms of employment from the 1st of the previous
    /// one. The operation is the document (Закон № 996-XIV ст. 9 ч. 5: the period of the
    /// operation), so the figures of the closed period stay and a recalculation goes into the open
    /// period (Положення № 88 п. 4.11). The date of the recorder therefore decides when there is
    /// one; a record without a recorder is judged by its own date.
    pub(crate) fn guard_locked_info(
        &mut self,
        org: &Id,
        period: NaiveDate,
        recorder: Option<AnyDocRef>,
    ) -> Result<()> {
        let Some(lock) = self.lock_for_write(org)? else {
            return Ok(());
        };
        let date = match recorder {
            Some(r) => {
                if period > lock {
                    return Ok(());
                }
                let doc_date: Option<NaiveDate> = rusqlite::OptionalExtension::optional(
                    self.conn()
                        .prepare_cached("SELECT date FROM pri_core_documents WHERE id = ?1")?
                        .query_row([r.id()], |row| row.get(0)),
                )?;
                // saturate: a recorder that is not a stored document is judged like a record without a recorder: by the date the record is valid from
                doc_date.map_or(period, |d| d.max(period))
            }
            None => period,
        };
        self.guard_locked_period(org, date, recorder, LockedRow::InfoRecord)
    }

    /// Like [`WriteCtx::guard_locked_period`] for the rows of a recorder about to be deleted:
    /// `(organization, earliest date)` of the rows.
    pub(crate) fn guard_locked_rows(
        &mut self,
        rows: &[(Id, NaiveDate)],
        recorder: Option<AnyDocRef>,
        what: LockedRow,
    ) -> Result<()> {
        if rows.is_empty() || self.integrity_state().dry > 0 || !self.any_lock_cached()? {
            return Ok(());
        }
        let mut earliest: Vec<(Id, NaiveDate)> = Vec::new();
        for (org, date) in rows {
            match earliest.iter_mut().find(|(o, _)| o == org) {
                Some((_, d)) if *date < *d => *d = *date,
                Some(_) => {}
                None => earliest.push((*org, *date)),
            }
        }
        for (org, date) in earliest {
            self.guard_locked_period(&org, date, recorder, what)?;
        }
        Ok(())
    }

    /// Whether the write API should look up the dates of rows it deletes (a lock exists).
    pub(crate) fn period_locks_exist(&mut self) -> Result<bool> {
        self.any_lock_cached()
    }

    /// The effective lock date of `org` for the write API (the stored one, opened by the
    /// explicit operation of this call).
    fn lock_for_write(&mut self, org: &Id) -> Result<Option<NaiveDate>> {
        if self.integrity_state().dry > 0 || !self.any_lock_cached()? {
            return Ok(None);
        }
        let stored = self.stored_lock_cached(org)?;
        Ok(effective_lock(self.read().period_key, org, stored))
    }

    /// Remembers the rows of a recorder's GL entries or register movements that are about to be
    /// deleted (`what` tells the table; `source` and `line_no` narrow the rows down). The rows
    /// dated on or before the lock date of their organization at this moment are recorded as
    /// deleted from the closed period. Writing the same row again in this transaction cancels that
    /// ([`WriteCtx::guard_locked_insert`]): a document of the closed period recomputed for an event
    /// of an open day (the registration of its tax invoice in the ЄРПН) rewrites its rows of the
    /// closed period unchanged. What stays deleted at the commit is a change of the closed period
    /// (`TxIntegrity::pending`).
    pub(crate) fn guard_locked_delete(
        &mut self,
        what: LockedRow,
        recorder: &Id,
        source: Option<&str>,
        line_no: Option<i64>,
    ) -> Result<()> {
        if self.integrity_state().dry > 0 || !self.any_lock_cached()? {
            return Ok(());
        }
        let Some(line_of) = what.lines() else {
            return Ok(());
        };
        let table = line_of.table;
        let orgs: Vec<(Id, NaiveDate)> = {
            let mut stmt = self.conn().prepare_cached(&format!(
                "SELECT org_id, MIN(date) FROM {} WHERE recorder_id = ?1
                   AND (?2 IS NULL OR source = ?2) AND (?3 IS NULL OR line_no = ?3)
                 GROUP BY org_id",
                sql::table(table)
            ))?;
            let rows = stmt.query_map(rusqlite::params![recorder, source, line_no], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        for (org, earliest) in orgs {
            let Some(lock) = self.lock_for_write(&org)? else {
                continue;
            };
            if earliest > lock {
                continue;
            }
            let lines: Vec<(NaiveDate, Vec<u8>)> = {
                let mut stmt = self.conn().prepare_cached(&format!(
                    "SELECT date, {} FROM {} WHERE recorder_id = ?1
                       AND (?2 IS NULL OR source = ?2) AND (?3 IS NULL OR line_no = ?3)
                       AND org_id = ?4 AND date <= ?5",
                    sql::col(line_of.guarded),
                    sql::table(table)
                ))?;
                let mut rows =
                    stmt.query(rusqlite::params![recorder, source, line_no, org, lock])?;
                let mut out = Vec::new();
                while let Some(r) = rows.next()? {
                    out.push((r.get(0)?, (line_of.read)(r, 1)?));
                }
                out
            };
            let derived = self.running_calculator();
            for (date, line) in lines {
                self.integrity_state().pending.push(PendingDelete {
                    recorder: *recorder,
                    org,
                    what,
                    date,
                    lock,
                    line,
                    derived: derived.clone(),
                });
            }
        }
        Ok(())
    }

    /// Checks a GL entry or register movement just inserted (`rowid`) for `recorder` of `org`,
    /// dated `date`. On or before the lock date it is a violation, unless it writes back a row of
    /// the closed period that the transaction deleted ([`WriteCtx::guard_locked_delete`]).
    pub(crate) fn guard_locked_insert(
        &mut self,
        what: LockedRow,
        recorder: AnyDocRef,
        org: &Id,
        date: NaiveDate,
        rowid: i64,
    ) -> Result<()> {
        let Some(lock) = self.lock_for_write(org)? else {
            return Ok(());
        };
        if date > lock {
            return Ok(());
        }
        let Some(line_of) = what.lines() else {
            return self.guard_locked_period(org, date, Some(recorder), what);
        };
        let text: Vec<u8> = {
            let mut stmt = self.conn().prepare_cached(&format!(
                "SELECT {} FROM {} WHERE rowid = ?1",
                sql::col(line_of.guarded),
                sql::table(line_of.table)
            ))?;
            let mut rows = stmt.query([rowid])?;
            let row = rows
                .next()?
                .ok_or_else(|| Error::internal("щойно записаного рядка немає"))?;
            (line_of.read)(row, 0)?
        };
        let pending = &mut self.integrity_state().pending;
        if let Some(i) = pending
            .iter()
            .position(|p| p.recorder == recorder.id() && p.what == what && p.line == text)
        {
            pending.remove(i);
            return Ok(());
        }
        self.guard_locked_period(org, date, Some(recorder), what)
    }

    /// Reports a violation of a module's write-time rule (`Invariant::write_time`) that the
    /// module's own use case checks, as the write API checks the rules of the platform. The outcome
    /// of the registered rule decides: `error` for `BUSINESS`, 1008 for `BUG`, a finding recorded
    /// with the commit for `WARN` / `INFO` (`migration.import_idempotent`). Only the module that
    /// registered the rule (the module of the RPC method now running) may report it; reporting
    /// another module's rule is an internal error.
    pub fn report_rule_violation(
        &mut self,
        code: &str,
        finding: Finding,
        error: Error,
    ) -> Result<()> {
        let registry = self.app().rule_registry();
        if let Some(i) = registry.position(code) {
            let owner = registry.meta(i).owner.clone();
            let acting = self.integrity_state().ledger.modules.last().cloned();
            if acting.is_some_and(|m| m != owner) {
                return Err(Error::internal(format!(
                    "правило «{code}» належить модулю «{owner}»: його порушення повідомляє лише власник"
                )));
            }
        }
        self.write_rule_violation(code, finding, error)
    }

    /// Reports a violation of a rule that the platform write API checks itself
    /// (`Invariant::write_time`). With a blocking outcome of the registered rule the write fails
    /// (`error` for `BUSINESS`, 1008 for `BUG`); with `WARN`/`INFO` the finding is recorded with
    /// the commit (`led_core_integrity_findings`) and listed by `integrity.start`. Nothing happens
    /// if the rule is not registered (an application without the core rules) or is out of its dates
    /// (`legal_effective`).
    pub(crate) fn write_rule_violation(
        &mut self,
        code: &str,
        finding: Finding,
        error: Error,
    ) -> Result<()> {
        match verdict(&self.read(), code, finding, error)? {
            Verdict::None => Ok(()),
            Verdict::Block(e) => Err(e),
            Verdict::Record(i, finding) => {
                self.integrity_state().written.push((i, *finding));
                Ok(())
            }
        }
    }
}

impl dyn crate::posting::PostingReads + '_ {
    /// Reports a violation of a document rule that a check of the document type finds before an
    /// action of the core (`DocumentType::check(Phase::Withdraw)`: a tax invoice the ЄРПН holds
    /// cannot be unposted, `vat.registered_document_frozen`). The outcome of the registered rule
    /// decides, as for a write: `error` for `BUSINESS` (1001 with the field and the text), 1008 for
    /// `BUG`. With `WARN` / `INFO` the action goes on; nothing is written before the action, and
    /// the state rules of the owner show the state. Only a rule that belongs to the document type's
    /// module may be reported (otherwise an internal error); nothing happens for a rule that is not
    /// registered or is out of its dates.
    pub fn reject_by_rule(
        &self,
        doc: &crate::document::Document,
        code: &str,
        finding: Finding,
        error: Error,
    ) -> Result<()> {
        let ctx = crate::posting::read_ctx(self);
        let app = ctx.app();
        let registry = app.rule_registry();
        if let Some(i) = registry.position(code) {
            let owner = &registry.meta(i).owner;
            let module = app.document_meta(&doc.doc_type).map(|m| m.module.as_str());
            if module.is_some_and(|m| m != owner) {
                return Err(Error::internal(format!(
                    "правило «{code}» належить модулю «{owner}»: документ «{}» його не повідомляє",
                    doc.doc_type
                )));
            }
        }
        let finding = Finding {
            org: finding.org.or(Some(doc.org)),
            document: finding.document.or(Some(doc.id)),
            at: finding.at.or(Some(doc.date)),
            ..finding
        };
        match verdict(ctx, code, finding, error)? {
            Verdict::Block(e) => Err(e),
            Verdict::None | Verdict::Record(..) => Ok(()),
        }
    }
}

/// What a reported violation of a rule does.
enum Verdict {
    /// The rule is not registered or not in force on the date.
    None,
    /// `BUSINESS` / `BUG`: the action fails with this error.
    Block(Error),
    /// `WARN` / `INFO`: the finding of the rule at this position of the registry.
    Record(usize, Box<Finding>),
}

fn verdict(
    read: &dyn crate::posting::BoundedReads,
    code: &str,
    finding: Finding,
    error: Error,
) -> Result<Verdict> {
    let registry = read.app().rule_registry();
    let Some(i) = registry.position(code) else {
        return Ok(Verdict::None);
    };
    let meta = registry.meta(i);
    if finding
        .at
        .is_some_and(|d| !meta.legal_effective.contains(d))
    {
        return Ok(Verdict::None);
    }
    Ok(match meta.outcome {
        Outcome::Business => Verdict::Block(error),
        Outcome::Bug => {
            let rule = registry.rule(i);
            let title = match finding.document {
                Some(id) => read.document_title(&id)?,
                None => None,
            };
            Verdict::Block(Error::Integrity {
                violations: vec![Violation {
                    code: rule.code().to_string(),
                    label: rule.label().to_string(),
                    norm: rule.norm().to_string(),
                    message: finding.message.clone(),
                    org: finding.org,
                    document: finding.document,
                    document_title: title,
                    details: finding.details.clone(),
                }],
            })
        }
        Outcome::Warn | Outcome::Info => Verdict::Record(i, Box::new(finding)),
    })
}

/// The lock date is written here only (`Writer::Closing`, the check `writer-sql`).
impl crate::ctx::WriteCtx<'_> {
    /// Sets (`Some`) or removes (`None`) the period lock date of an organization.
    pub(crate) fn set_period_lock(&mut self, org: &Id, date: Option<NaiveDate>) -> Result<()> {
        self.require_org(org)?;
        let before = self.lock_date(org)?;
        // None of the months whose lock this change flips may be reserved by another task
        // (`crate::platform::steps`): the months after the earlier date through the later one, or
        // every month through the date when the lock is set or removed
        // saturate: the last day of the calendar has no next day, so it gives its own month.
        let after = |d: NaiveDate| kernel::Period::of(d.succ_opt().unwrap_or(d));
        let turned = match (before, date) {
            (Some(b), Some(d)) if b == d => None,
            (Some(b), Some(d)) => Some((Some(after(b.min(d))), Some(kernel::Period::of(b.max(d))))),
            (Some(d), None) | (None, Some(d)) => Some((None, Some(kernel::Period::of(d)))),
            (None, None) => None,
        };
        if let Some((from, through)) = turned {
            crate::platform::steps::guard_lock_date(self, org, from, through)?;
        }
        // The write API reads the lock date once per transaction.
        self.forget_lock_dates();
        match date {
            Some(d) => {
                crate::platform::write_guard::platform_write(|| {
                    self.conn().execute(
                        "INSERT INTO pri_core_period_locks(org_id, lock_date) VALUES (?1, ?2)
                     ON CONFLICT(org_id) DO UPDATE SET lock_date = excluded.lock_date",
                        rusqlite::params![org, d],
                    )
                })?;
            }
            None => {
                crate::platform::write_guard::platform_write(|| {
                    self.conn()
                        .execute("DELETE FROM pri_core_period_locks WHERE org_id = ?1", [org])
                })?;
            }
        }
        // Note the organization's `Lock` change from the day after the earlier of the two lock
        // dates: the days between them went from open to locked or back.
        let moved = match (before, date) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (Some(a), None) | (None, Some(a)) => Some(a),
            (None, None) => None,
        };
        if let Some(day) = moved {
            let from = day
                .succ_opt()
                .ok_or_else(|| Error::internal(format!("дата заборони змін {day} — остання")))?;
            self.tx_changes_mut().note(
                crate::platform::ledger::writer::Scope::Org(*org),
                crate::platform::ledger::writer::InputClass::Lock,
                from.into(),
            );
        }
        // `require_org` above: the organization exists
        let label = self.catalog_item(org)?.name;
        self.audit_entry(crate::audit::AuditEntry {
            action: "SET_LOCK",
            entity: crate::audit::AuditEntity::Organization.into(),
            entity_id: org.to_string(),
            object_type: "organization".into(),
            label,
            org: Some(*org),
            version: None,
            details: serde_json::json!({"lockDate": date, "before": before, "after": date}),
        })?;
        self.notify(crate::audit::AuditEntity::Period, org, "CHANGED");
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    #[test]
    fn a_closing_run_opens_the_days_from_its_month() {
        let org = Id::from_u128(7);
        let other = Id::from_u128(8);
        let key = PeriodKey::closing_run(org, day(2026, 3, 1));
        // Re-closing March in a database locked through March 31: open from March 1.
        assert_eq!(
            effective_lock(Some(key), &org, Some(day(2026, 3, 31))),
            Some(day(2026, 2, 28))
        );
        // Closing March after February: the lock date is before the key's first day, so nothing
        // changes.
        assert_eq!(
            effective_lock(Some(key), &org, Some(day(2026, 2, 28))),
            Some(day(2026, 2, 28))
        );
        // Another organization and no lock: as stored.
        assert_eq!(
            effective_lock(Some(key), &other, Some(day(2026, 3, 31))),
            Some(day(2026, 3, 31))
        );
        assert_eq!(effective_lock(Some(key), &org, None), None);
        assert_eq!(
            effective_lock(None, &org, Some(day(2026, 3, 31))),
            Some(day(2026, 3, 31))
        );
    }
}
