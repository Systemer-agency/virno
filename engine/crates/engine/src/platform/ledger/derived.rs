//! The limits of the derived writers, and the balance control for every source (stage 7 «control»
//! of the posting pipeline).
//!
//! **A derived writer** ([`DerivedWriter`]) is the scope the write API knows while a calculator or
//! a closing step runs:
//!
//! * a **calculator** ([`WriteCtx::as_calculator`], set by the engine around every
//!   `Calculator::recalc_keys`) writes and deletes only rows with its own `source`, only in the
//!   registers of [`Writes::registers`], and entries only on the account groups of
//!   [`Writes::accounts`] (or on the accounts its costing requests name,
//!   [`Writes::request_accounts`]). A calculator that rewrites part of a document's own posting
//!   ([`Writes::reposts`]) may also write the document's own sources on its registers. The period
//!   lock of the write API (`engine.period_lock_movements`) judges a write in a closed period, and
//!   for a calculator it is reported under [`DERIVED_WRITE_SCOPE`]: a recalculation that changes a
//!   closed period is a defect of the program, not of the data. A calculator reads no `today()`
//!   ([`CALCULATOR_READS_NO_TODAY`]): a recalculation must give the same rows on any day (the
//!   idempotence of `Calculator::verify`, the purity of `integrity.repost.start`);
//! * a **closing step** (`WriteCtx::as_closing_step`, set by the closing orchestrator around
//!   `ClosingStep::run`) writes nothing itself: it gets a `StepCtx` (no write API in its type, a
//!   read-only connection) and returns its `StepOutcome`, which the orchestrator writes
//!   ([`STEP_WRITES_OUTCOME`] still guards against a row written in the scope of the step). A step
//!   whose result depends on what the calculators make of it runs a **trial pass**
//!   (`StepCtx::provisional` over [`WriteCtx::provisional`]); an example is a division consuming
//!   its own semi-finished product, where the costing revalues the issues only after the
//!   corrections of the batches are written. The pass writes the provisional rows in a dry run,
//!   reads what the calculators made of them, and rolls everything back; nothing of it stays, so
//!   the rule does not judge it. The step then returns its final outcome as usual. The derived rows
//!   of a calculator of its module (`StepCtx::derived`) are written in the scope of that
//!   calculator.
//!
//! **Balances after derived writes** ([`DERIVED_BALANCE_NOT_NEGATIVE`]): every change to a row of a
//! register with negative balance control is remembered with its source. At commit, every control
//! key that a calculator changed is walked from the earliest change, the same way as the receipts
//! of a document (`negative.rs`, rule 2): a moment whose balance is below the floor and lower than
//! before the transaction is a shortage that the recalculation caused.
//!
//! Закон № 996-XIV ст. 9 ч. 5, 7 (операції — у своєму звітному періоді; запобігання непомітному
//! виправленню записів); НП(С)БО 9 п. 16, Положення НБУ № 148 п. 39 (вибуття — з наявного залишку)
//! (unverified).

use std::cell::Cell;
use std::collections::{BTreeMap, HashMap};

use kernel::{Id, Moment};
use serde_json::json;

use crate::calc::{Calculator, Writes};
use crate::ctx::{ReadCtx, WriteCtx};
use crate::document::MovementSet;
use crate::error::{Error, Result};
use crate::gl::GlEntry;
use crate::platform::integrity::{Finding, LockedRow};
use crate::platform::ledger::accounts::Chart;
use crate::platform::ledger::registers::{Recorder, RegMovement};
use crate::platform::ledger::source::MovementSource;

/// `engine.derived_write_scope`: a calculator writes only its source, its registers and
/// accounts, after the lock date.
pub const DERIVED_WRITE_SCOPE: &str = "engine.derived_write_scope";

/// `engine.step_writes_outcome`: a closing step writes through its outcome only.
pub const STEP_WRITES_OUTCOME: &str = "engine.step_writes_outcome";

/// `engine.calculator_reads_no_today`: a calculator does not depend on the business date.
pub const CALCULATOR_READS_NO_TODAY: &str = "engine.calculator_reads_no_today";

/// `engine.derived_balance_not_negative`: the negative balance control for derived writes.
pub const DERIVED_BALANCE_NOT_NEGATIVE: &str = "engine.derived_balance_not_negative";

/// The derived writer's token, which opens the writer of the books
/// ([`crate::platform::ledger::writer::LedgerCap`]): the calculators write the books only through
/// [`DerivedTx`], and the orchestrator of the closing writes the outcome of a step with the same
/// token. The token's constructor is private to this module.
pub struct DerivedCap(());

impl DerivedCap {
    /// The token of the derived writer (this module only).
    fn new() -> Self {
        DerivedCap(())
    }
}

/// Who is currently writing derived rows (see the module documentation).
#[derive(Debug, Clone)]
pub(crate) enum DerivedWriter {
    Calculator {
        code: String,
        label: String,
        writes: Writes,
        /// The application's valued registers, which the valuation provider
        /// ([`Calculator::values_costing_requests`]) writes in addition to its own registers.
        valued: Vec<&'static str>,
    },
    Step {
        code: String,
        label: String,
    },
    /// A trial pass ([`WriteCtx::provisional`]): its writes are rolled back, nothing is judged.
    Trial,
    /// The `Extension::after` hook of extension `extension` in module `module`: it writes the
    /// module's own tables, information records and cards, never a movement or an entry in the
    /// books ([`DERIVED_WRITE_SCOPE`]).
    After {
        extension: String,
        module: String,
    },
}

/// A change made in the transaction to a row of a register with negative balance control: the
/// control key, the change in the control resource at the row's moment, its recorder, and whether a
/// calculator's source wrote it.
#[derive(Debug, Clone)]
pub(crate) struct ControlMove {
    pub register: String,
    pub org: Id,
    pub key: Vec<Option<String>>,
    pub resource: usize,
    pub moment: Moment,
    pub delta: i64,
    pub recorder: Id,
    pub derived: bool,
}

thread_local! {
    /// How many calculators are running on this thread, and whether one of them has read `today()`.
    static CALCULATING: Cell<u32> = const { Cell::new(0) };
    static TODAY_READ: Cell<bool> = const { Cell::new(false) };
}

/// Called by `App::today`: notes a read of the business date by a running calculator.
pub(crate) fn note_today() {
    if CALCULATING.with(Cell::get) > 0 {
        TODAY_READ.with(|t| t.set(true));
    }
}

/// Lowers the calculation flag when a calculator returns, also by a panic.
#[repr(transparent)]
struct Calculating(bool);

impl Calculating {
    fn enter() -> Self {
        let outer = TODAY_READ.with(|t| t.replace(false));
        CALCULATING.with(|c| c.set(c.get() + 1));
        Calculating(outer)
    }

    /// Whether the calculator read `today()` (the flag of an outer calculator is restored when
    /// the guard drops).
    fn read_today(&self) -> bool {
        TODAY_READ.with(Cell::get)
    }
}

impl Drop for Calculating {
    fn drop(&mut self) {
        CALCULATING.with(|c| c.set(c.get().saturating_sub(1)));
        let outer = self.0;
        TODAY_READ.with(|t| t.set(outer || t.get()));
    }
}

/// What the scope of a calculator needs to know about it.
#[derive(Debug, Clone, Copy)]
pub(crate) struct CalcScope<'c> {
    pub code: &'c str,
    pub label: Option<&'c str>,
    pub writes: Writes,
    /// What it reads besides the books (`Calculator::reads`): checked while it runs.
    pub reads: crate::calc::Reads,
    /// Whether it values the costing requests of every valued register (`engine::stock::valued`).
    pub values_costing: bool,
}

/// The valued registers that the valuation provider writes (the same set it watches,
/// [`crate::platform::ledger::calc::watched`]); empty for any other calculator.
fn valued_registers(app: &crate::App, values_costing: bool) -> Vec<&'static str> {
    if !values_costing {
        return Vec::new();
    }
    app.slot::<crate::platform::ledger::calc::CostingRegisters>()
        .map(|v| v.0.clone())
        .unwrap_or_default()
}

impl<'c> CalcScope<'c> {
    pub(crate) fn of<C: Calculator + ?Sized>(calc: &'c C) -> Self {
        CalcScope {
            code: calc.code(),
            label: calc.label(),
            writes: calc.writes(),
            reads: calc.reads(),
            values_costing: calc.values_costing_requests(),
        }
    }
}

/// Collects the values of `attrs` (at any depth) that are account codes: 2–6 digits.
fn account_codes(attrs: &serde_json::Value, out: &mut Vec<String>) {
    match attrs {
        serde_json::Value::String(s)
            if (2..=6).contains(&s.len()) && s.chars().all(|c| c.is_ascii_digit()) =>
        {
            out.push(s.clone());
        }
        serde_json::Value::Array(items) => items.iter().for_each(|v| account_codes(v, out)),
        serde_json::Value::Object(map) => map.values().for_each(|v| account_codes(v, out)),
        serde_json::Value::Null
        | serde_json::Value::Bool(_)
        | serde_json::Value::Number(_)
        | serde_json::Value::String(_) => {}
    }
}

/// A module in a message: «модуль «inventory»», or that none is known (a call outside a method).
fn module_named(module: Option<&str>) -> String {
    match module {
        Some(m) => format!("модуль «{m}»"),
        None => "невідомий модуль".to_string(),
    }
}

/// Whether an account code starts with one of the prefixes.
fn under(account: &str, prefixes: &[&str]) -> bool {
    prefixes.iter().any(|p| account.starts_with(p))
}

/// A calculator's context. It writes and deletes only the derived rows of **its own source** (the
/// calculator's code) and reads everything ([`DerivedTx::read`], and the [`ReadCtx`] methods
/// through `Deref`). Its type has no way to write a row of another source, a costing request, a
/// document, a catalog item or anything else a [`WriteCtx`] writes (`engine/crates/engine-seal`,
/// `derived_*.rs`).
///
/// The engine passes it to [`crate::Calculator::recalc_keys`] inside the calculator's scope
/// (`DerivedWriter::Calculator`). The registers and accounts of [`Writes`], the period lock and the
/// purity of the run (`today()`) are still checked at run time. A use case of the calculator's
/// module gets one through [`WriteCtx::derived`].
///
/// ```
/// use engine::prelude::*;
/// // replace the derived row of line 1 of a document
/// fn rewrite(tx: &mut DerivedTx<'_, '_>, rec: &Recorder, m: &RegMovement) -> Result<()> {
///     tx.delete_movements(&rec.id(), Some(1))?;
///     tx.insert_movement(rec, m)?;
///     Ok(())
/// }
/// ```
pub struct DerivedTx<'t, 'a> {
    tx: &'t mut WriteCtx<'a>,
    /// The code of the calculator: the source of every row it writes.
    source: MovementSource,
}

impl<'t, 'a> DerivedTx<'t, 'a> {
    /// A context for the calculator `source` on `tx`, in the currently open scope (the engine opens
    /// the calculator's scope around a run, `WriteCtx::as_calculator`).
    pub(crate) fn new(tx: &'t mut WriteCtx<'a>, source: &str) -> Self {
        DerivedTx {
            tx,
            source: source.into(),
        }
    }

    /// The underlying write context, only for the writer of the books: the full recalculation of
    /// [`crate::calc::verify_full`] (removing the calculator's rows and capturing the digests are
    /// the engine's own work, not writes of a calculator). Nothing outside `platform::ledger` can
    /// access a calculator's write context.
    pub(in crate::platform::ledger) fn raw(&mut self) -> &mut WriteCtx<'a> {
        self.tx
    }

    /// The write context under it, for the tests only (`engine::testing::derived_raw`): a test
    /// calculator that breaks the scope of the derived writer on purpose.
    #[cfg(any(test, feature = "test-stubs"))]
    pub(crate) fn raw_for_tests(&mut self) -> &mut WriteCtx<'a> {
        self.tx
    }

    /// The code of the calculator: the source of the rows this context writes.
    pub fn code(&self) -> &str {
        self.source.as_str()
    }

    /// Reads the documents that have derived rows of the source `of`, shared by all the calculators
    /// of one call (`key` identifies what is read: the same read has the same key). The first
    /// caller reads; later ones get the result until `of` writes or deletes a movement or a
    /// savepoint rolls back (`WriteCtx::derived_memo`). So the minimum base and п. 198.5 ПКУ, which
    /// read the documents with cost corrections on the same keys of one posting, read them once.
    pub fn memo_recorders(
        &mut self,
        of: &str,
        key: String,
        read: impl FnOnce(&ReadCtx<'a>) -> Result<std::collections::BTreeSet<Id>>,
    ) -> Result<std::collections::BTreeSet<Id>> {
        let k = (of.to_string(), key);
        if let Some(v) = self.tx.derived_memo.get(&k) {
            return Ok(v.clone());
        }
        let v = read(&self.tx.read())?;
        self.tx.derived_memo.insert(k, v.clone());
        Ok(v)
    }

    /// The application registry, for the whole call.
    pub fn app(&self) -> &'a crate::App {
        self.tx.app()
    }

    /// The read-only view of the transaction (what the calculator wrote so far included).
    pub fn read(&self) -> ReadCtx<'a> {
        self.tx.read()
    }

    /// The type code of recorder `id` (`None` if there is no such document). The type of the
    /// document that the transaction posts is known without a read ([`WriteCtx::recorder_type`]).
    pub fn recorder_type(&self, id: &Id) -> Result<Option<String>> {
        self.tx.recorder_type(id)
    }

    /// Runs `f` and always rolls back its writes (to verify against a full recalculation,
    /// [`WriteCtx::probe`]); `f` gets a context of the same calculator.
    pub fn probe<R>(&mut self, f: impl FnOnce(&mut DerivedTx<'_, 'a>) -> Result<R>) -> Result<R> {
        let source = self.source.clone();
        self.tx.probe(|tx| f(&mut DerivedTx { tx, source }))
    }

    /// [`WriteCtx::write_movements`] with the calculator's source. The movement set must not carry
    /// a costing request: a request is what a document asks to write off, the document's own row
    /// (source `primary`), never a derived one. Such a set is rejected before anything is written.
    pub fn write_movements(&mut self, recorder: &Recorder, set: MovementSet) -> Result<()> {
        if !set.costing.is_empty() {
            return Err(Error::internal(format!(
                "калькулятор «{}» записав запит собівартості документа: запити собівартості \
                 пише лише проведення документа, а калькулятор — лише свої похідні рухи",
                self.source
            )));
        }
        self.tx
            .write_movements(&DerivedCap::new(), recorder, &self.source, set)
    }

    /// [`WriteCtx::insert_movement`] with the source of the calculator.
    pub fn insert_movement(&mut self, recorder: &Recorder, m: &RegMovement) -> Result<i64> {
        let mut books = self.tx.ledger(&DerivedCap::new());
        // The author of the row is the module of the calculator or step (`writer::author`).
        let author = books.author(&recorder.id, &self.source)?;
        books.insert_movement(recorder, &self.source, m, author)
    }

    /// [`WriteCtx::insert_gl_entry`] with the source of the calculator.
    pub fn insert_gl_entry(
        &mut self,
        recorder: &Recorder,
        e: &GlEntry,
        chart: &Chart,
    ) -> Result<Option<i64>> {
        let mut books = self.tx.ledger(&DerivedCap::new());
        // The author of the row is the module of the calculator or step (`writer::author`).
        let author = books.author(&recorder.id, &self.source)?;
        books.insert_gl_entry(recorder, &self.source, e, chart, author)
    }

    /// [`WriteCtx::delete_movements`] for the calculator's source (one line or all of them).
    pub fn delete_movements(&mut self, recorder_id: &Id, line_no: Option<i64>) -> Result<usize> {
        self.tx.ledger(&DerivedCap::new()).delete_movements(
            recorder_id,
            Some(&self.source),
            line_no,
        )
    }

    /// [`WriteCtx::delete_gl_entries`] for the calculator's source (one line or all of them).
    pub fn delete_gl_entries(&mut self, recorder_id: &Id, line_no: Option<i64>) -> Result<usize> {
        self.tx.ledger(&DerivedCap::new()).delete_gl_entries(
            recorder_id,
            Some(&self.source),
            line_no,
        )
    }
}

impl<'a> DerivedTx<'_, 'a> {
    /// The writer of the books for a calculator that rewrites a document's own posting
    /// (`Writes::reposts`: the settlement split writes the document's sources). The calculator's
    /// scope judges these writes at run time, not this context's type.
    pub(crate) fn reposts(&mut self) -> crate::platform::ledger::writer::LedgerWriter<'_, 'a> {
        self.tx.ledger(&DerivedCap::new())
    }

    /// Writes rows of the derived table `table` of the calculator's own module (checkpoints that a
    /// calculation keeps and rebuilds, `drv_<module>_…`). The core's derived writer opens it only
    /// for a calculator of the module that registered it; no other code writes a derived table. `f`
    /// gets the statements for the module's own tables
    /// ([`OwnConn`](crate::platform::ledger::writer::OwnConn)), not a connection.
    pub fn write_own_derived<R>(
        &mut self,
        table: crate::platform::storage::Table,
        f: impl FnOnce(&crate::platform::ledger::writer::OwnConn<'_>) -> rusqlite::Result<R>,
    ) -> Result<R> {
        let owner = self.tx.app().calculator_module(&self.source);
        if table.tier() != crate::platform::storage::Tier::Derived || owner != Some(table.owner()) {
            return Err(Error::internal(format!(
                "калькулятор «{}» пише «{}»: похідну таблицю модуля пише лише калькулятор її модуля",
                self.source,
                table.name()
            )));
        }
        let conn = self.tx.conn();
        // The derived table of the module is open to its statements only here: the opening of a
        // primary table of the module (`write_own`) does not write it (`write_guard::own_rule`).
        Ok(crate::platform::write_guard::dated_write(
            table.name(),
            || f(&crate::platform::ledger::writer::OwnConn::new(conn)),
        )?)
    }
}

impl<'a> std::ops::Deref for DerivedTx<'_, 'a> {
    type Target = ReadCtx<'a>;
    fn deref(&self) -> &ReadCtx<'a> {
        self.tx
    }
}

/// Replaces the movements of closing step `source` on the closing document `recorder` with the
/// step's outcome `set` (for the closing orchestrator, `accounting::closing`). A closing step is a
/// derived writer, so its rows are written with this module's token.
pub(crate) fn write_step_outcome(
    tx: &mut WriteCtx<'_>,
    recorder: &Recorder,
    source: &str,
    set: MovementSet,
) -> Result<()> {
    tx.replace_movements(&DerivedCap::new(), recorder, &source.into(), set)
}

impl<'a> WriteCtx<'a> {
    /// Opens the scope of calculator `calc` outside an engine run, so that a use case of the
    /// calculator's module can write its derived rows (the full recalculation of the cost,
    /// `inventory.costing.recalculate`; the verification in a dry run, `inventory.costing.check`).
    /// The scope is the same as in a calculator round (`DerivedWriter::Calculator`: its `writes`,
    /// the valued registers, no `today()`); `f` gets a [`DerivedTx`] whose source is `calc`.
    ///
    /// `calc` must be registered, and by the module of the call (the module of the method that the
    /// dispatcher runs); otherwise this is an internal error. Calculators that the writes make
    /// dirty run as usual: at the end of the call or on the next `run_calculators`.
    pub fn derived<R>(
        &mut self,
        calc: &str,
        org: &Id,
        f: impl FnOnce(&mut DerivedTx<'_, 'a>) -> Result<R>,
    ) -> Result<R> {
        let app = self.app();
        let Some(c) = app.calculators().iter().find(|c| c.code() == calc) else {
            return Err(Error::internal(format!(
                "калькулятор «{calc}» не зареєстровано: похідні рухи пише лише зареєстрований калькулятор"
            )));
        };
        let owner = app.calculator_module(calc);
        let caller = self.integrity_state().ledger.modules.last().cloned();
        match (owner, caller.as_deref()) {
            (Some(owner), Some(caller)) if owner == caller => {}
            (owner, caller) => {
                return Err(Error::internal(format!(
                    "калькулятор «{calc}» зареєстрував {}, а пише {}: похідні рухи калькулятора \
                     пише лише його модуль",
                    module_named(owner),
                    module_named(caller)
                )));
            }
        }
        self.as_calculator(CalcScope::of(c.as_ref()), org, f)
    }

    /// Runs `f` (a recalculation of `calc`) in the scope of the calculator: the write API checks
    /// its writes ([`DERIVED_WRITE_SCOPE`]), a read of `today()` is reported
    /// ([`CALCULATOR_READS_NO_TODAY`]); `f` gets the calculator's context ([`DerivedTx`]).
    pub(crate) fn as_calculator<R>(
        &mut self,
        calc: CalcScope<'_>,
        org: &Id,
        f: impl FnOnce(&mut DerivedTx<'_, 'a>) -> Result<R>,
    ) -> Result<R> {
        let label = calc
            .label
            .map(str::to_string)
            .unwrap_or_else(|| format!("Розрахунок «{}»", calc.code));
        let valued = valued_registers(self.app(), calc.values_costing);
        self.integrity_state()
            .ledger
            .scopes
            .push(DerivedWriter::Calculator {
                code: calc.code.to_string(),
                label: label.clone(),
                writes: calc.writes,
                valued,
            });
        self.integrity_state().ledger.requests.clear();
        let guard = Calculating::enter();
        // A calculator runs as «Система», so every role gets the same books. What it reads besides
        // the books must be what it declares (`calc_reads`), and for a calculator that reads the
        // cards its documents name, those cards must be the ones the document bodies name
        // (`calc_reads::unnamed`). Only a test build captures the reads and checks this (the cases
        // there run every calculator); a release does not pay for it.
        let (result, undeclared, unnamed) = if cfg!(debug_assertions) {
            let key = self.read().capture_key();
            let (result, inputs, tables, cards) =
                crate::platform::verdict::capture::capturing_calculator(key, org, || {
                    crate::platform::acting::as_system(|| f(&mut DerivedTx::new(self, calc.code)))
                });
            (
                result,
                crate::platform::ledger::calc_reads::undeclared(calc.reads, &inputs, &tables),
                crate::platform::ledger::calc_reads::unnamed(calc.reads, &cards, &|k, f| {
                    self.app()
                        .catalog_meta(k)
                        .is_some_and(|m| m.found_by.iter().any(|x| x == f))
                }),
            )
        } else {
            let result =
                crate::platform::acting::as_system(|| f(&mut DerivedTx::new(self, calc.code)));
            (result, Vec::new(), Vec::new())
        };
        let read_today = guard.read_today();
        drop(guard);
        self.integrity_state().ledger.scopes.pop();
        let value = result?;
        if !undeclared.is_empty() {
            return Err(Error::internal(format!(
                "калькулятор «{}» прочитав {}, не оголосивши цього в `Calculator::reads`: зміна \
                 цього не зробила б його ключі брудними",
                calc.code,
                undeclared.join(", ")
            )));
        }
        if !unnamed.is_empty() {
            return Err(Error::internal(format!(
                "калькулятор «{}» прочитав {}: цих карток не називає тіло жодного документа, \
                 який він прочитав, тож їхня зміна не зробила б його ключі брудними — оголосіть \
                 довідник у `Calculator::reads`",
                calc.code,
                unnamed.join(", ")
            )));
        }
        if read_today {
            let finding = Finding::new(format!(
                "{label}: перерахунок прочитав поточну дату (today), тож його результат залежить від дня перерахунку"
            ))
            .org(*org)
            .key(json!({"calculator": calc.code}))
            .details(json!({"calculator": calc.code}));
            self.write_rule_violation(
                CALCULATOR_READS_NO_TODAY,
                finding,
                Error::internal(format!("калькулятор «{}» читає поточну дату", calc.code)),
            )?;
        }
        Ok(value)
    }

    /// Runs `f` (`ClosingStep::run` with its `StepCtx`, `closing::run_step`) in the scope of step
    /// `code`: the step returns its outcome and the orchestrator writes it. The step has no write
    /// API in its type and runs on a read-only connection. The write API still applies the rule
    /// [`STEP_WRITES_OUTCOME`] to a row written directly in this scope (the `StepCtx` delegates
    /// open their own scopes or write no rows of the books).
    pub(crate) fn as_closing_step<R>(
        &mut self,
        code: &str,
        label: &str,
        f: impl FnOnce(&mut WriteCtx<'a>) -> Result<R>,
    ) -> Result<R> {
        self.integrity_state()
            .ledger
            .scopes
            .push(DerivedWriter::Step {
                code: code.to_string(),
                label: label.to_string(),
            });
        let result = f(self);
        self.integrity_state().ledger.scopes.pop();
        result
    }

    /// A trial pass: runs `f` in a dry run, where its writes and the calculator recalculations they
    /// trigger are always rolled back, and returns its result. Inside it the write API does not
    /// judge the rows that the closing step writes ([`STEP_WRITES_OUTCOME`]), because none of them
    /// stays. The calculators that run inside keep their own limits ([`DERIVED_WRITE_SCOPE`]).
    ///
    /// A closing step uses it through `StepCtx::provisional`, whose `TrialTx` writes only the
    /// provisional rows.
    pub(crate) fn provisional<R>(
        &mut self,
        f: impl FnOnce(&mut WriteCtx<'a>) -> Result<R>,
    ) -> Result<R> {
        self.probe(|c| {
            c.integrity_state().ledger.scopes.push(DerivedWriter::Trial);
            let result = f(c);
            c.integrity_state().ledger.scopes.pop();
            result
        })
    }

    /// Runs `f` (`Extension::after` of the extension `extension` of `module`) in the scope
    /// `DerivedWriter::After`: a movement, an entry or a deletion of rows of the books inside is
    /// refused ([`DERIVED_WRITE_SCOPE`]).
    pub(crate) fn in_after_scope<R>(
        &mut self,
        extension: &str,
        module: &str,
        f: impl FnOnce(&mut WriteCtx<'a>) -> Result<R>,
    ) -> Result<R> {
        self.integrity_state()
            .ledger
            .scopes
            .push(DerivedWriter::After {
                extension: extension.to_string(),
                module: module.to_string(),
            });
        let result = f(self);
        self.integrity_state().ledger.scopes.pop();
        result
    }

    /// The code of the calculator whose scope is open now.
    pub(crate) fn running_calculator(&mut self) -> Option<String> {
        match self.integrity_state().ledger.scopes.last() {
            Some(DerivedWriter::Calculator { code, .. }) => Some(code.clone()),
            _ => None,
        }
    }

    /// Whether `source` is the source of a calculator of the application.
    pub(crate) fn is_calculator_source(&self, source: &str) -> bool {
        self.app().calculators().iter().any(|c| c.code() == source)
    }

    /// The accounts the costing requests of `recorder` name (debit and credit), read once per
    /// recorder and calculator run.
    fn request_accounts_have(&mut self, recorder: &Id, account: &str) -> Result<bool> {
        if let Some(a) = self.integrity_state().ledger.requests.get(recorder) {
            return Ok(a.iter().any(|x| x == account));
        }
        let mut accounts = Vec::new();
        {
            let mut stmt = self.conn().prepare_cached(
                "SELECT dr_account, cr_account, attrs FROM led_core_costing_requests WHERE recorder_id = ?1",
            )?;
            let mut rows = stmt.query([recorder])?;
            while let Some(r) = rows.next()? {
                accounts.push(r.get::<_, String>(0)?);
                accounts.push(r.get::<_, String>(1)?);
                // The accounts the request names in its attributes (`gainAccount` of a write-down).
                if let Some(attrs) = r.get::<_, Option<String>>(2)? {
                    let v = serde_json::from_str::<serde_json::Value>(&attrs).map_err(|e| {
                        Error::internal(format!(
                            "запит собівартості документа {recorder}: реквізити не читаються ({e})"
                        ))
                    })?;
                    account_codes(&v, &mut accounts);
                }
            }
        }
        let found = accounts.iter().any(|x| x == account);
        self.integrity_state()
            .ledger
            .requests
            .insert(*recorder, accounts);
        Ok(found)
    }

    /// The write API before it inserts a GL entry: the limits of the open derived scope.
    pub(crate) fn derived_entry_check(
        &mut self,
        recorder: &Id,
        source: &str,
        e: &GlEntry,
    ) -> Result<()> {
        let Some(scope) = self.integrity_state().ledger.scopes.last().cloned() else {
            return Ok(());
        };
        match scope {
            DerivedWriter::Trial => Ok(()),
            DerivedWriter::After { extension, .. } => self.after_write(recorder, &extension, "gl"),
            DerivedWriter::Step { code, label } => self.step_write(recorder, &code, &label, "gl"),
            DerivedWriter::Calculator {
                code,
                label,
                writes,
                ..
            } => {
                let own = source == code;
                if !own && !(writes.reposts && !self.is_calculator_source(source)) {
                    return self.scope_violation(
                        recorder,
                        &code,
                        &label,
                        "source",
                        source,
                        format!("записав проводку з чужим джерелом «{source}»"),
                    );
                }
                // A rewrite of the document's own posting keeps the accounts the posting chose; the
                // calculator's own entries are limited to its declared accounts.
                if !own {
                    return Ok(());
                }
                for account in [&e.dr, &e.cr] {
                    if account.is_empty() || under(account, writes.accounts) {
                        continue;
                    }
                    if writes.request_accounts && self.request_accounts_have(recorder, account)? {
                        continue;
                    }
                    return self.scope_violation(
                        recorder,
                        &code,
                        &label,
                        "account",
                        account,
                        format!("записав проводку на рахунок {account}, якого не оголосив (Calculator::writes)"),
                    );
                }
                Ok(())
            }
        }
    }

    /// The write API before it inserts a register movement: the limits of the open scope.
    pub(crate) fn derived_movement_check(
        &mut self,
        recorder: &Id,
        source: &str,
        register: &str,
    ) -> Result<()> {
        let Some(scope) = self.integrity_state().ledger.scopes.last().cloned() else {
            return Ok(());
        };
        match scope {
            DerivedWriter::Trial => Ok(()),
            DerivedWriter::After { extension, .. } => {
                self.after_write(recorder, &extension, "led_core_reg_movements")
            }
            DerivedWriter::Step { code, label } => {
                self.step_write(recorder, &code, &label, "led_core_reg_movements")
            }
            DerivedWriter::Calculator {
                code,
                label,
                writes,
                valued,
            } => {
                let own = source == code;
                if !own && !(writes.reposts && !self.is_calculator_source(source)) {
                    return self.scope_violation(
                        recorder,
                        &code,
                        &label,
                        "source",
                        source,
                        format!("записав рух регістру «{register}» з чужим джерелом «{source}»"),
                    );
                }
                if !writes.registers.contains(&register) && !valued.contains(&register) {
                    return self.scope_violation(
                        recorder,
                        &code,
                        &label,
                        "register",
                        register,
                        format!("записав рух регістру «{register}», якого не оголосив (Calculator::writes)"),
                    );
                }
                Ok(())
            }
        }
    }

    /// The check the write API runs before it deletes rows of a recorder (`source`: `None` means
    /// every source).
    pub(crate) fn derived_delete_check(
        &mut self,
        recorder: &Id,
        source: Option<&str>,
        what: LockedRow,
    ) -> Result<()> {
        let Some(scope) = self.integrity_state().ledger.scopes.last().cloned() else {
            return Ok(());
        };
        let table = match what {
            LockedRow::Entry => "gl",
            LockedRow::Movement => "led_core_reg_movements",
            LockedRow::CostingRequest => "led_core_costing_requests",
            LockedRow::InfoRecord => "pri_core_info_records",
        };
        match scope {
            DerivedWriter::Trial => Ok(()),
            DerivedWriter::After { extension, .. } => self.after_write(recorder, &extension, table),
            DerivedWriter::Step { code, label } => self.step_write(recorder, &code, &label, table),
            DerivedWriter::Calculator {
                code,
                label,
                writes,
                ..
            } => {
                let allowed = match source {
                    Some(s) => s == code || (writes.reposts && !self.is_calculator_source(s)),
                    None => false,
                };
                if allowed {
                    return Ok(());
                }
                let shown = source.unwrap_or("*");
                self.scope_violation(
                    recorder,
                    &code,
                    &label,
                    "deleteSource",
                    shown,
                    match source {
                        Some(s) => format!("вилучив рядки чужого джерела «{s}»"),
                        None => "вилучив рядки всіх джерел документа".to_string(),
                    },
                )
            }
        }
    }

    /// A write into a closed period: if the open scope is a calculator's (a derived writer),
    /// reports it here under [`DERIVED_WRITE_SCOPE`] and returns `true`.
    pub(crate) fn derived_locked_write(
        &mut self,
        mut finding: Finding,
        error: Error,
    ) -> Result<bool> {
        let Some(DerivedWriter::Calculator { code, label, .. }) =
            self.integrity_state().ledger.scopes.last().cloned()
        else {
            return Ok(false);
        };
        finding.message = format!("{label}: {}", finding.message);
        let mut key = finding.effective_key();
        key["calculator"] = json!(code);
        finding.key = Some(key);
        finding.details["calculator"] = json!(code);
        self.write_rule_violation(DERIVED_WRITE_SCOPE, finding, error)?;
        Ok(true)
    }

    fn scope_violation(
        &mut self,
        recorder: &Id,
        code: &str,
        label: &str,
        what: &str,
        value: &str,
        text: String,
    ) -> Result<()> {
        let finding = Finding::new(format!("{label}: {text}"))
            .document(*recorder)
            .key(json!({"calculator": code, "kind": what, "value": value}))
            .details(json!({"calculator": code, "kind": what, "value": value}));
        let org = self.document_org(recorder)?;
        let finding = match org {
            Some(o) => finding.org(o),
            None => finding,
        };
        self.write_rule_violation(
            DERIVED_WRITE_SCOPE,
            finding,
            Error::internal(format!(
                "калькулятор «{code}» пише поза оголошеним (Calculator::writes): {text}"
            )),
        )
    }

    fn step_write(&mut self, recorder: &Id, code: &str, label: &str, table: &str) -> Result<()> {
        let finding = Finding::new(format!(
            "Крок закриття «{label}» записав рядки сам, а не через свій результат (StepOutcome)"
        ))
        .document(*recorder)
        .key(json!({"step": code, "table": table}))
        .details(json!({"step": code, "table": table}));
        let finding = match self.document_org(recorder)? {
            Some(o) => finding.org(o),
            None => finding,
        };
        self.write_rule_violation(
            STEP_WRITES_OUTCOME,
            finding,
            Error::internal(format!(
                "крок закриття «{code}» пише рухи сам, а не через StepOutcome"
            )),
        )
    }

    /// Reports a row of the books written in the scope of `Extension::after`.
    fn after_write(&mut self, recorder: &Id, extension: &str, table: &str) -> Result<()> {
        let finding = Finding::new(format!(
            "Розширення «{extension}» після події документа записало рядки книг ({table}): \
             рухи й проводки пише лише проведення (Extension::contribute — рухи своїх регістрів)"
        ))
        .document(*recorder)
        .key(json!({"extension": extension, "table": table}))
        .details(json!({"extension": extension, "table": table}));
        let finding = match self.document_org(recorder)? {
            Some(o) => finding.org(o),
            None => finding,
        };
        self.write_rule_violation(
            DERIVED_WRITE_SCOPE,
            finding,
            Error::internal(format!(
                "розширення «{extension}» пише рядки книг ({table}) у after: Extension::after \
                 не пише рухів і проводок"
            )),
        )
    }

    fn document_org(&self, recorder: &Id) -> Result<Option<Id>> {
        Ok(rusqlite::OptionalExtension::optional(
            self.conn()
                .prepare_cached("SELECT org_id FROM pri_core_documents WHERE id = ?1")?
                .query_row([recorder], |r| r.get(0)),
        )?)
    }

    /// Remembers a change of a row of a register with negative balance control (insert: the
    /// signed resources; delete: their negation).
    #[expect(
        clippy::too_many_arguments,
        reason = "the separate inputs of one step; grouping them is a separate refactor"
    )]
    pub(crate) fn note_control_move(
        &mut self,
        register: &str,
        org: &Id,
        dims: &[Option<String>],
        values: &[i64],
        moment: Moment,
        recorder: &Id,
        source: &str,
    ) -> Result<()> {
        // The names of the control are checked when the application is built (`AppBuilder::build`):
        // a failed lookup here is an error, not a key left uncontrolled.
        let def = self.app().register_def(register)?;
        if !def.control_negative {
            return Ok(());
        }
        let derived = self.is_calculator_source(source);
        let key: Vec<Option<String>> = def
            .control_dims
            .iter()
            .map(|d| Ok(dims.get(def.dim_index(d)?).cloned().flatten()))
            .collect::<Result<_>>()?;
        let mut moves = Vec::new();
        for (idx, res) in def.control_resources.iter().enumerate() {
            let i = def.resource_index(res)?;
            let delta = *values.get(i).ok_or_else(|| {
                crate::error::Error::internal(format!(
                    "регістр «{register}»: рух без значення ресурсу «{res}»"
                ))
            })?;
            if delta == 0 {
                continue;
            }
            moves.push(ControlMove {
                register: register.to_string(),
                org: *org,
                key: key.clone(),
                resource: idx,
                moment,
                delta,
                recorder: *recorder,
                derived,
            });
        }
        self.integrity_state().ledger.moves.extend(moves);
        Ok(())
    }

    /// Stage 7 for every source, at commit: a control key that a calculator changed in this
    /// transaction must not end up below the floor and lower than it was before (see the module
    /// documentation).
    pub(crate) fn control_derived_balances(&mut self) -> Result<()> {
        let moves = std::mem::take(&mut self.integrity_state().ledger.moves);
        if !moves.iter().any(|m| m.derived) {
            return Ok(());
        }
        type Probe = (String, Id, Vec<Option<String>>, usize);
        let mut by_key: BTreeMap<Probe, (BTreeMap<Moment, i64>, bool, Id)> = BTreeMap::new();
        for m in moves {
            let slot = by_key
                .entry((m.register, m.org, m.key, m.resource))
                .or_insert_with(|| (BTreeMap::new(), false, m.recorder));
            *slot.0.entry(m.moment).or_default() += m.delta;
            if m.derived {
                slot.1 = true;
                slot.2 = m.recorder;
            }
        }
        let app = self.app();
        let mut cache = HashMap::new();
        for ((register, org, key, idx), (delta, derived, recorder)) in by_key {
            if !derived || delta.values().all(|d| *d == 0) {
                continue;
            }
            let def = app.register_def(&register)?.clone();
            let res_name = def.control_resources[idx].clone();
            let cache = cache
                .entry((org, register.clone()))
                .or_insert_with(HashMap::new);
            let Some(shortage) = self
                .read()
                .first_shortage(&def, &org, &key, &res_name, &recorder, &delta, true, cache)?
            else {
                continue;
            };
            let document = shortage.document.as_ref().map(|d| d.id).unwrap_or(recorder);
            let finding = Finding::new(format!(
                "Перерахунок похідних рухів залишив від'ємний залишок регістру «{}»: {}, {} {}",
                def.label, shortage.key, shortage.resource, shortage.balance_text
            ))
            .org(org)
            .document(document)
            .key(json!({"register": register, "key": shortage.dims, "resource": res_name}))
            .details(
                json!({"register": register, "key": shortage.dims, "resource": res_name,
                "balance": shortage.balance}),
            );
            self.write_rule_violation(
                DERIVED_BALANCE_NOT_NEGATIVE,
                finding,
                Error::InsufficientStock {
                    register: def.code.clone(),
                    register_label: def.label.clone(),
                    shortages: vec![shortage],
                },
            )?;
        }
        Ok(())
    }
}
