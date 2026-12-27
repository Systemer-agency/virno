//! Month/year closing step registry. The orchestrator lives in the accounting core
//! (`engine::accounting::closing`); modules register their steps with
//! `AppBuilder::closing_step`, and the core names the system document the steps write on behalf
//! of with `AppBuilder::closing_recorder`.

use chrono::NaiveDate;
use kernel::{Id, Period};
use serde::{Deserialize, Serialize};

use crate::ctx::{ReadCtx, WriteCtx};
use crate::document::MovementSet;
use crate::error::{Error, Result};
use crate::platform::ledger::derived::{CalcScope, DerivedTx};
use crate::platform::ledger::info::InfoSource;
use crate::platform::ledger::registers::Recorder;

/// When a step runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
#[schemars(rename = "ClosingStepScope")]
pub enum StepScope {
    EveryMonth,
    QuarterEnd,
    YearEnd,
}

impl StepScope {
    /// Whether the step applies to a period.
    pub fn applies_to(self, period: Period) -> bool {
        match self {
            StepScope::EveryMonth => true,
            StepScope::QuarterEnd => period.is_quarter_end(),
            StepScope::YearEnd => period.is_year_end(),
        }
    }
}

/// Severity of a diagnostic.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
#[schemars(rename = "DiagnosticSeverity")]
pub enum Severity {
    Info,
    Warning,
    Error,
}

impl Severity {
    /// The word in the «Стан» column of a report of deadlines and controls (a section's workplace):
    /// the tile tone in words, the same in every report (`ERROR`: «Прострочено», `WARNING`:
    /// «Потребує дії», `INFO`: «До відома»). The user never sees the tone code; it stays in a cell
    /// without a column, for the test cases and the API.
    pub const fn state_word(self) -> &'static str {
        match self {
            Severity::Error => "Прострочено",
            Severity::Warning => "Потребує дії",
            Severity::Info => "До відома",
        }
    }

    /// The tone code in a report cell (`error`, `warning`, `info`).
    pub const fn state_code(self) -> &'static str {
        match self {
            Severity::Error => "error",
            Severity::Warning => "warning",
            Severity::Info => "info",
        }
    }
}

/// Link from a diagnostic or a report cell to an object.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "SCREAMING_SNAKE_CASE")]
#[schemars(rename = "DiagnosticLink")]
pub enum Link {
    Document {
        id: Id,
    },
    Report {
        code: String,
        params: serde_json::Value,
    },
    Catalog {
        #[serde(rename = "type")]
        catalog_type: String,
        id: Id,
    },
    // An option of the accounting policy (`closing.doubtfulDebts.method`); a plain comment: the
    // schema of `meta.model` keeps its budget.
    Policy {
        option: String,
    },
}

/// A human-readable diagnostic (in Ukrainian) with its cause and fix suggestions: the shared
/// `Diagnostic` schema of results that carry diagnostics (closing, step previews).
///
/// Code outside the core cannot build it with a literal (`#[non_exhaustive]`): a module creates one
/// only from a notice in its catalogue (`Diagnostic::from(Notice)`). Its code and severity can be
/// read but not changed ([`Diagnostic::code`], [`Diagnostic::severity`]; `engine-seal`:
/// `diagnostic_code_rewritten`): a module raises it to an error only with [`Diagnostic::blocking`]
/// and cannot read it from JSON (no `Deserialize`; the core reads back the diagnostics it saved
/// itself).
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
#[non_exhaustive]
pub struct Diagnostic {
    pub(crate) severity: Severity,
    pub(crate) code: String,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cause: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<Link>,
    /// The last day on which a warning stays a warning; from the next day it is an error. A legal
    /// deadline the accountant can still meet (the notice to the ТЦК within 7 days, J3001005 before
    /// the first working day) is a warning until it passes and then blocks the closing. Set with
    /// [`Diagnostic::until`] and applied by [`Diagnostic::escalate`], which the engine calls on
    /// every outcome of a registered closing step.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deadline: Option<NaiveDate>,
    /// The calculation behind the message, row by row (such as the inventory of the vacation
    /// reserve by employee). It is saved with the step when the month is closed, so the breakdown
    /// shown after closing is the one that was posted, not a recalculation. It has the shape of a
    /// calculation explanation table (`ExplanationTable` in the client): column codes and units,
    /// canonical cells and totals.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub table: Option<DiagnosticTable>,
}

/// A serde mirror of [`Diagnostic`] for reading back the diagnostics that the core saved itself
/// (the steps of a closed month in the closing periods table), in the shape it serializes to. With
/// `remote`, the compiler checks that the fields match; there is no `Deserialize` impl, so only the
/// core reads a diagnostic from JSON and a module cannot create one with a different code that way.
#[derive(Deserialize)]
#[serde(remote = "Diagnostic")]
struct KeptDiagnostic {
    severity: Severity,
    code: String,
    message: String,
    #[serde(default)]
    cause: Option<String>,
    #[serde(default)]
    fix: Option<String>,
    #[serde(default)]
    link: Option<Link>,
    #[serde(default)]
    deadline: Option<NaiveDate>,
    #[serde(default)]
    table: Option<DiagnosticTable>,
}

/// Reads back the diagnostics that the core saved ([`KeptDiagnostic`]), for
/// `#[serde(deserialize_with = …)]` on a field of a structure the core reads from its own table.
pub(crate) fn kept_diagnostics<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Vec<Diagnostic>, D::Error> {
    #[derive(Deserialize)]
    struct One(#[serde(with = "KeptDiagnostic")] Diagnostic);
    Ok(Vec::<One>::deserialize(d)?
        .into_iter()
        .map(|o| o.0)
        .collect())
}

/// A column of a [`DiagnosticTable`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct DiagnosticColumn {
    pub key: String,
    pub label: String,
    /// The unit of the cells (`TEXT`, `MONEY`, `MONEY_EXACT`, `DAYS`, `RATE`…): the unit of a
    /// value of a trace, the named schema `TraceUnit`.
    pub unit: kernel::trace::Unit,
}

/// The table of a [`Diagnostic`]: one row per calculation item, with cells as canonical text in
/// their column's unit (`"1234.50"` money, `"988.909123"` an unrounded amount, `"0.22"` a rate) and
/// `null` for an empty cell; `totals` are keyed by column.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, schemars::JsonSchema)]
pub struct DiagnosticTable {
    pub code: String,
    pub label: String,
    pub columns: Vec<DiagnosticColumn>,
    pub rows: Vec<Vec<Option<String>>>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub totals: std::collections::BTreeMap<String, String>,
}

impl DiagnosticTable {
    pub fn new(code: &str, label: impl Into<String>) -> Self {
        DiagnosticTable {
            code: code.to_string(),
            label: label.into(),
            ..Default::default()
        }
    }

    /// Adds a column whose cells are in `unit`.
    pub fn column(mut self, key: &str, label: &str, unit: kernel::trace::Unit) -> Self {
        self.columns.push(DiagnosticColumn {
            key: key.to_string(),
            label: label.to_string(),
            unit,
        });
        self
    }

    /// Adds a row, its cells in the order of the columns.
    pub fn row(&mut self, cells: Vec<Option<String>>) {
        self.rows.push(cells);
    }

    /// Sets the total of a column.
    pub fn total(&mut self, key: &str, value: impl Into<String>) {
        self.totals.insert(key.to_string(), value.into());
    }

    /// The cell of row `row` in column `key`.
    pub fn cell(&self, row: usize, key: &str) -> Option<&str> {
        let i = self.columns.iter().position(|c| c.key == key)?;
        self.rows.get(row)?.get(i)?.as_deref()
    }
}

impl Diagnostic {
    /// A diagnostic of an integrity rule (a step's `check_rules`). Its code is the rule's code in
    /// the rule catalogue (`integrity.rules`), which holds the rule's norm and its cases of a
    /// violation and of a legal operation; it is a second catalogue, so this is not a notice
    /// outside a catalogue. Only the platform creates it.
    pub(crate) fn of_rule(severity: Severity, rule: &str, message: impl Into<String>) -> Self {
        Self::build(severity, rule, message.into())
    }

    /// The core's diagnostic for finding `f` of the registered integrity rule `rule`: its text,
    /// cause, action, link and deadline. A module uses [`Diagnostic::of_registered_finding`], which
    /// checks the code.
    pub(crate) fn of_finding(
        severity: Severity,
        rule: &str,
        f: &crate::platform::integrity::Finding,
    ) -> Self {
        let mut d = Self::of_rule(severity, rule, f.message.clone());
        d.cause = f.cause.clone();
        d.fix = f.fix.clone();
        d.link = f
            .link
            .clone()
            .or_else(|| f.document.map(|id| Link::Document { id }));
        d.deadline = f.deadline;
        d
    }

    /// The diagnostic for finding `f` of integrity rule `rule` shown outside the closing, in a read
    /// model that previews a step (`assets.depreciation.preview`): its text, cause, action, link
    /// and deadline. `rule` must be a rule code in `registry` (the rule catalogue, with each rule's
    /// norm and cases), so the diagnostic carries a catalogue code rather than text under an
    /// arbitrary code (anyone can create a [`crate::integrity::Finding`] with `Finding::new`); any
    /// other code is an internal error.
    pub fn of_registered_finding(
        registry: &crate::platform::integrity::Registry,
        severity: Severity,
        rule: &str,
        f: &crate::platform::integrity::Finding,
    ) -> crate::error::Result<Self> {
        if registry.position(rule).is_none() {
            return Err(crate::error::Error::internal(format!(
                "діагностика знахідки правила «{rule}», якого немає в реєстрі правил"
            )));
        }
        Ok(Self::of_finding(severity, rule, f))
    }

    /// A closing error that is a failure rather than a bookkeeping rule: a step returned an error
    /// (`engine.step_failed`, with the step's own error text), or a step's rows break an integrity
    /// rule (`engine.closing_rule_violated`, a program defect). No data triggers these through a
    /// condition that the catalogue could state and a case could prove, so, like internal errors,
    /// they are not catalogue notices. Only the closing orchestrator creates them.
    pub(crate) fn failure(code: &str, message: impl Into<String>) -> Self {
        Self::build(Severity::Error, code, message.into())
    }

    /// A diagnostic read back from a command receipt (`closing.year.close`,
    /// [`crate::usecase::Messages`]): the one the command emitted, with the same code. It is not a
    /// new notice, so the catalogue test does not count it. Only a receipt response creates it.
    pub(crate) fn restored(
        severity: Severity,
        code: &str,
        message: String,
        cause: Option<String>,
        fix: Option<String>,
    ) -> Self {
        Diagnostic {
            cause,
            fix,
            ..Self::build(severity, code, message)
        }
    }

    /// A diagnostic with a string code that is not a notice catalogue code, for the core only (a
    /// step failure, a restored diagnostic, a test stub `testing::diagnostic`). A module creates a
    /// diagnostic only from a notice, `Diagnostic::from(Notice)`.
    pub(crate) fn new(severity: Severity, code: &str, message: impl Into<String>) -> Self {
        Self::build(severity, code, message.into())
    }

    /// The code of a catalogue notice, an integrity rule or a core failure.
    pub fn code(&self) -> &str {
        &self.code
    }

    /// The severity: the notice's kind in its catalogue, possibly raised by
    /// [`Diagnostic::blocking`] or by a passed deadline ([`Diagnostic::escalate`]).
    pub fn severity(&self) -> Severity {
        self.severity
    }

    /// Turns the diagnostic into an error that blocks the closing, regardless of the kind of its
    /// code, for anything that must be dated in the closing month (the ПДВ rules of
    /// `BLOCK_AT_CLOSING`). It only raises the severity: the code, text and action stay.
    #[must_use]
    pub fn blocking(mut self) -> Self {
        self.severity = Severity::Error;
        self
    }

    fn build(severity: Severity, code: &str, message: String) -> Self {
        Diagnostic {
            severity,
            code: code.to_string(),
            message,
            cause: None,
            fix: None,
            link: None,
            deadline: None,
            table: None,
        }
    }
    pub fn cause(mut self, cause: impl Into<String>) -> Self {
        self.cause = Some(cause.into());
        self
    }
    /// The action of a diagnostic the core makes; a notice of a catalogue has the action of the
    /// catalogue.
    pub(crate) fn fix(mut self, fix: impl Into<String>) -> Self {
        self.fix = Some(fix.into());
        self
    }
    pub fn link(mut self, link: Link) -> Self {
        self.link = Some(link);
        self
    }
    /// The calculation behind the message ([`Diagnostic::table`]).
    pub fn table(mut self, table: DiagnosticTable) -> Self {
        self.table = Some(table);
        self
    }
    /// The warning stays a warning up to and including `deadline`, and becomes an error after
    /// it. Has no effect on info or error diagnostics.
    pub fn until(mut self, deadline: NaiveDate) -> Self {
        self.deadline = Some(deadline);
        self
    }
    /// Applies the deadline on the business date `today`: a warning whose deadline has passed
    /// becomes an error, with the passed deadline named in the cause.
    pub fn escalate(mut self, today: NaiveDate) -> Self {
        if let Some(deadline) = self.deadline
            && self.severity == Severity::Warning
            && today > deadline
        {
            self.severity = Severity::Error;
            let passed = format!(
                "Строк минув {} (сьогодні {})",
                kernel::format_date_ua(deadline),
                kernel::format_date_ua(today)
            );
            self.cause = Some(match self.cause.take() {
                Some(c) if !c.is_empty() => format!("{c}. {passed}"),
                _ => passed,
            });
        }
        self
    }
}

/// Result of a closing step: movements to write on behalf of the `month_closing` document
/// and diagnostics.
#[derive(Debug, Clone, Default, PartialEq)]
#[must_use = "a step outcome carries the movements and the diagnostics of the step"]
pub struct StepOutcome {
    pub movements: MovementSet,
    pub diagnostics: Vec<Diagnostic>,
    /// The step had nothing to do (e.g. no currency balances).
    pub skipped: bool,
}

impl StepOutcome {
    pub fn skipped() -> Self {
        StepOutcome {
            skipped: true,
            ..Default::default()
        }
    }

    /// A skipped outcome for a step that had nothing to do, with the reason as an information
    /// diagnostic `engine.step_skipped`, so the accountant sees why instead of «немає даних» (no
    /// silent skips). A step that skips a posted input reports it with a warning instead.
    pub fn skipped_because(reason: impl Into<String>) -> Self {
        StepOutcome {
            skipped: true,
            diagnostics: vec![
                crate::notice::Notice::new(
                    crate::platform::notices::PlatformNotice::StepSkipped,
                    reason,
                )
                .into(),
            ],
            ..Default::default()
        }
    }

    /// Whether any diagnostic has `Error` severity.
    pub fn has_errors(&self) -> bool {
        self.diagnostics
            .iter()
            .any(|d| d.severity == Severity::Error)
    }
}

/// The token that lets the trial of a closing step open the ledger writer
/// ([`crate::platform::ledger::writer::LedgerCap`]). It is minted only here, for rows that a trial
/// writes and rolls back.
pub struct TrialCap(());

/// The context of a closing step. The step **reads** everything, including the movements that
/// earlier steps of the run wrote ([`StepCtx::read`], and the methods of [`ReadCtx`] through
/// `Deref`), and returns its [`StepOutcome`]; the orchestrator writes it on behalf of the closing
/// document. The type does not expose the write API of the books (`engine/crates/engine-seal`,
/// `closing_step_writes.rs`), and the connection is read-only (`PRAGMA query_only`) for the whole
/// run. SQLite rejects a write by any route (a helper with the connection, a method called by its
/// name), and it is reported as an internal error naming the step, as for `DocumentType::post`.
///
/// Four delegates write what a step legitimately needs besides its outcome. Each lifts the
/// read-only mode only while it runs and writes through the write API, so the scopes of the derived
/// writers, the period lock and the transaction's bookkeeping apply as everywhere:
/// * [`StepCtx::check_rules`]: the closing gate's rules for the month (their stored findings);
/// * [`StepCtx::derived`]: the derived rows of a calculator of the step's module, in that
///   calculator's scope (`inventory.costing_check` finalizes the costing this way);
/// * [`StepCtx::provisional`]: a trial pass whose writes are always rolled back ([`TrialTx`]);
/// * [`StepCtx::clear_info`]: the records that an earlier run of the step computed in an
///   information register of its module.
///
/// ```
/// use engine::prelude::*;
/// // the step reads and returns; the orchestrator writes `out.movements`
/// fn run(cx: &mut StepCtx<'_, '_>, org: &Id, period: Period) -> Result<StepOutcome> {
///     let chart = cx.chart()?;
///     let _ = (chart, org, period.last_day());
///     Ok(StepOutcome::skipped())
/// }
/// ```
pub struct StepCtx<'t, 'a> {
    tx: &'t mut WriteCtx<'a>,
    /// The code of the step (the source of its movements on the closing document).
    code: &'t str,
    /// The read-only window of the run. When the platform made the connection read-only, the
    /// delegates lift the mode while they work; the window ends with the context, even if the step
    /// panics (within the orchestrator's hold the mode stays on for the next step,
    /// `crate::posting::ReadOnlyPhase`).
    window: crate::posting::ReadOnlyWindow<'a>,
}

/// The phrase in the error for a closing step that writes outside its context.
const WRITE_IN_STEP: &str = "намагався записати в базу даних";

impl<'t, 'a> StepCtx<'t, 'a> {
    /// Creates the context of step `code` on `tx`; the connection is read-only until the context is
    /// dropped.
    fn enter(tx: &'t mut WriteCtx<'a>, code: &'t str) -> Result<Self> {
        let window = crate::posting::ReadOnlyWindow::enter(tx.conn())?;
        Ok(StepCtx { tx, code, window })
    }

    /// The write context under it, for the tests only (`engine::testing::step_raw`).
    #[cfg(any(test, feature = "test-stubs"))]
    pub(crate) fn raw(&mut self) -> &mut WriteCtx<'a> {
        self.tx
    }

    pub fn code(&self) -> &str {
        self.code
    }

    /// The application registry, for the whole call.
    pub fn app(&self) -> &'a crate::App {
        self.tx.app()
    }

    /// A read-only view of the transaction, including the movements of earlier steps.
    pub fn read(&self) -> ReadCtx<'a> {
        self.tx.read()
    }

    /// Runs `f` with the connection writable (when the run made it read-only) and makes it
    /// read-only again afterwards.
    fn writable<R>(&mut self, f: impl FnOnce(&mut WriteCtx<'a>) -> Result<R>) -> Result<R> {
        let tx = &mut *self.tx;
        self.window.lifted(|| f(tx))
    }

    /// The rules of the gate `gate` and the scope `scope` for the documents and the balances of
    /// the month ([`WriteCtx::check_rules`]): their diagnostics, and their findings stored as
    /// the findings of the month.
    pub fn check_rules(
        &mut self,
        org: &Id,
        period: Period,
        scope: &crate::RuleScope,
        gate: crate::Gate,
    ) -> Result<Vec<Diagnostic>> {
        self.writable(|tx| tx.check_rules(org, period, scope, gate))
    }

    /// A trial pass: `f` writes provisional rows through [`TrialTx`] and reads what the calculators
    /// made of them, then everything is rolled back ([`WriteCtx::provisional`]). The step returns
    /// its final outcome as usual.
    ///
    /// ```ignore
    /// let (second, _) = cx.provisional(|c| {
    ///     c.replace_movements(&rec, PROVISIONAL, first.movements)?; // the costing revalues
    ///     self.pass(&c.read(), org, period)                        // read the revalued data
    /// })?;
    /// Ok(second) // the orchestrator writes the final outcome
    /// ```
    pub fn provisional<R>(
        &mut self,
        f: impl FnOnce(&mut TrialTx<'_, 'a>) -> Result<R>,
    ) -> Result<R> {
        self.writable(|tx| tx.provisional(|tx| f(&mut TrialTx { tx })))
    }

    /// Writes the derived rows of calculator `calc` of the step's module (such as the costing that
    /// `inventory.costing_check` makes final). `f` gets a [`DerivedTx`] with source `calc`, in that
    /// calculator's scope (its registers and accounts, the period lock, no `today()`), as in a
    /// calculator round ([`WriteCtx::derived`] for a use case). `calc` must be registered by the
    /// step's module, otherwise it is an internal error.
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
        let (owner, step) = (
            app.calculator_module(calc),
            app.closing_step_module(self.code),
        );
        if owner.is_none() || owner != step {
            return Err(Error::internal(format!(
                "крок закриття «{}» пише похідні рухи калькулятора «{calc}» чужого модуля: \
                 похідні рухи калькулятора пише лише його модуль",
                self.code
            )));
        }
        self.writable(|tx| tx.as_calculator(CalcScope::of(c.as_ref()), org, f))
    }

    /// Deletes the records of information register `register` of the step's module for `org` on
    /// `date` ([`WriteCtx::delete_info_records`]; `source` selects a recorder's records, manual
    /// ones or all): data that an earlier run of the step computed and this run no longer writes.
    /// Another module's register is an internal error.
    pub fn clear_info(
        &mut self,
        register: &str,
        org: &Id,
        date: NaiveDate,
        source: InfoSource,
    ) -> Result<usize> {
        let app = self.app();
        let (owner, step) = (
            app.info_register_module(register),
            app.closing_step_module(self.code),
        );
        if owner.is_none() || owner != step {
            return Err(Error::internal(format!(
                "крок закриття «{}» вилучає записи регістру відомостей «{register}» чужого \
                 модуля: лише регістр свого модуля",
                self.code
            )));
        }
        self.writable(|tx| tx.delete_info_records(register, Some(org), date, source))
    }
}

impl<'a> std::ops::Deref for StepCtx<'_, 'a> {
    type Target = ReadCtx<'a>;
    fn deref(&self) -> &ReadCtx<'a> {
        self.tx
    }
}

/// A closing step's trial pass ([`StepCtx::provisional`]). Everything written through it is rolled
/// back (`WriteCtx::provisional`, in the scope `DerivedWriter::Trial`, which the write API does not
/// check), so none of it reaches the books.
pub struct TrialTx<'t, 'a> {
    tx: &'t mut WriteCtx<'a>,
}

impl<'a> TrialTx<'_, 'a> {
    /// The read-only view of the transaction (the provisional rows and what the calculators
    /// made of them included).
    pub fn read(&self) -> ReadCtx<'a> {
        self.tx.read()
    }

    /// [`WriteCtx::replace_movements`] inside the trial: removes the movements and entries of
    /// `source` of the recorder, writes `set` and runs the calculators (the costing revalues),
    /// all rolled back with the trial.
    pub fn replace_movements(
        &mut self,
        recorder: &Recorder,
        source: &str,
        set: MovementSet,
    ) -> Result<()> {
        self.tx
            .replace_movements(&TrialCap(()), recorder, &source.into(), set)
    }
}

/// The reason shown for a ФОП on a step of legal entity accounting (Закон № 996-XIV ст. 2 ч. 1;
/// [`ClosingStep::legal_entity_only`]).
pub const LEGAL_ENTITY: &str = "бухгалтерський облік юридичної особи";

/// A closing step that the orchestrator may run for an organization in a month. Only the run's
/// applicability rule creates it (`engine::closing::applicability::decide`), so a step that does
/// not apply cannot run: [`run_step`] accepts nothing else.
pub struct Applicable<'a> {
    step: &'a dyn ClosingStep,
    by_data: Option<Box<Diagnostic>>,
}

impl<'a> Applicable<'a> {
    /// The step to run, with the diagnostic of a step that runs only by the data of its area.
    pub(crate) fn new(step: &'a dyn ClosingStep, by_data: Option<Diagnostic>) -> Self {
        Applicable {
            step,
            by_data: by_data.map(Box::new),
        }
    }

    /// The step.
    pub fn step(&self) -> &'a dyn ClosingStep {
        self.step
    }

    /// The diagnostic of a step that runs only because its area has data
    /// (`engine.closing_area_data_despite_profile`); [`run_step`] adds it to the outcome.
    pub fn by_data(&self) -> Option<&Diagnostic> {
        self.by_data.as_deref()
    }
}

/// Runs closing step `step` for `org` and `period` (for the orchestrator and the recomputation dry
/// run), in the step's scope (`DerivedWriter::Step`) with its [`StepCtx`]. A write that bypasses
/// the context is an internal error naming the step, even if the step swallows the rejection that
/// SQLite gives it on the read-only connection. Only a step that applies to the organization in the
/// month runs ([`crate::closing::applicability::Applicable`] is created only by
/// `applicability::decide`); a step that runs only because its area has data gets a diagnostic
/// saying so.
pub(crate) fn run_step(
    tx: &mut WriteCtx<'_>,
    applicable: &Applicable<'_>,
    org: &Id,
    period: Period,
) -> Result<StepOutcome> {
    let step = applicable.step();
    let (code, label) = (step.code(), step.label());
    let by_data = applicable.by_data().cloned();
    tx.as_closing_step(code, label, |tx| {
        let refusals = crate::error::readonly_refusals();
        let result = {
            let mut cx = StepCtx::enter(tx, code)?;
            // A closing step works from «Система».
            crate::platform::acting::as_system(|| step.run(&mut cx, org, period))
        };
        let tried = crate::error::readonly_refusals() != refusals;
        match result {
            // A nested step already named itself.
            Err(Error::Internal(m)) if m.contains(WRITE_IN_STEP) => Err(Error::Internal(m)),
            Err(e) if tried || is_readonly_refusal(&e) => Err(write_in_step(code, label, Some(&e))),
            Ok(_) if tried => Err(write_in_step(code, label, None)),
            Ok(mut out) => {
                out.diagnostics.extend(by_data);
                Ok(out)
            }
            r => r,
        }
    })
}

/// Whether writing the outcome `set` of step `source` on closing document `recorder` would change
/// nothing. `WriteCtx::replace_movements` deletes the source's entries and movements, writes the
/// set and runs the calculators. With an empty set, no rows of the source on the document, no keys
/// waiting for the calculators and no derived writer to check the deletes (the orchestrator,
/// outside a step's scope), all of it is a no-op: it only runs write statements, which need a
/// writable connection. The orchestrator then skips it, and the steps' read-only mode stays on for
/// the next step (`crate::posting::ReadOnlyPhase`), so a closing toggles `query_only` only around
/// steps that write, not around each of its forty steps.
pub(crate) fn outcome_writes_nothing(
    tx: &mut WriteCtx<'_>,
    recorder: &Id,
    source: &str,
    set: &MovementSet,
) -> Result<bool> {
    let empty =
        set.gl.is_empty() && set.regs.is_empty() && set.costing.is_empty() && set.info.is_empty();
    if !empty || tx.has_dirty() || !tx.integrity_state().ledger.scopes.is_empty() {
        return Ok(false);
    }
    let stored: bool = tx
        .conn()
        .prepare_cached(
            "SELECT EXISTS(SELECT 1 FROM led_core_gl_entries WHERE recorder_id = ?1 AND source = ?2)
                 OR EXISTS(SELECT 1 FROM led_core_reg_movements WHERE recorder_id = ?1 AND source = ?2)",
        )?
        .query_row(rusqlite::params![recorder, source], |r| r.get(0))?;
    Ok(!stored)
}

/// Whether an error is SQLite's refusal of a write on a read-only connection that reached the
/// caller as text (a helper that formatted the `rusqlite` error itself).
fn is_readonly_refusal(e: &Error) -> bool {
    matches!(e, Error::Internal(m) if m.contains("attempt to write a readonly database"))
}

fn write_in_step(code: &str, label: &str, cause: Option<&Error>) -> Error {
    let cause = match cause {
        Some(e) => format!(" ({e})"),
        None => String::new(),
    };
    Error::internal(format!(
        "крок закриття «{label}» (`{code}`) {WRITE_IN_STEP}: ClosingStep::run \
         лише читає дані й повертає StepOutcome, а пише — лише через делегати StepCtx{cause}"
    ))
}

/// A closing step or milestone represented by a type: the steps a step runs after or before are
/// named by their markers instead of text
/// (`fn after(&self) -> &[&str] { &[FxRevaluation::CODE, stock::CostingClosed::CODE] }`), so a
/// misspelt marker does not compile. [`closing_step_kind!`](crate::closing_step_kind) declares a
/// marker next to its step (another module's step is reached through a core milestone).
pub trait StepKind {
    /// The code of the step ([`ClosingStep::code`]) or of the milestone
    /// ([`ClosingStep::completes`]).
    const CODE: &'static str;
}

/// Declares the marker of a closing step or a milestone:
/// `engine::closing_step_kind!(pub FxRevaluation = "fx");`.
#[macro_export]
macro_rules! closing_step_kind {
    ($(#[$m:meta])* $vis:vis $name:ident = $code:expr) => {
        $(#[$m])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        $vis struct $name;
        impl $crate::platform::closing::StepKind for $name {
            const CODE: &'static str = $code;
        }
    };
}

/// A step of month/year closing.
#[engine_macros::scoped]
pub trait ClosingStep: Send + Sync {
    fn code(&self) -> &str;
    fn label(&self) -> &str;
    /// The version of what the step computes. A closed month keeps the versions of the steps that
    /// closed it. A release that changes a step's result raises its version, and the months that
    /// step closed are then closed again as a trial (in short transactions while the database is
    /// free): identical movements leave the month current, different ones make it «потребує
    /// перезакриття» with the cause
    /// [`crate::accounting::closing::fingerprint::RecloseCause::StepVersion`]. There is no default:
    /// a new step starts at `1`, and a corrected step gets no «detector for the old bases».
    fn version(&self) -> u32;
    /// Execution order: 10, 20, … (unique). With `0` (the default) the step has no fixed number and
    /// is placed by the steps it names in [`ClosingStep::after`], so a module states what it
    /// depends on rather than the step numbers of other modules: `build` gives it the first free
    /// number after the latest of them.
    fn order(&self) -> u32 {
        0
    }

    /// Codes of the steps or milestones this step runs after (after a milestone means after every
    /// step that completes it, [`ClosingStep::completes`]). A step without a number
    /// ([`ClosingStep::order`] `0`) is placed by them; for a numbered step, `build` checks the
    /// order. A name that no step in the application has or completes is a `build` error.
    fn after(&self) -> &[&str] {
        &[]
    }

    /// Codes of the steps (or milestones) this one runs before (checked by `build`, the place
    /// of a step without a number included).
    fn before(&self) -> &[&str] {
        &[]
    }

    /// Closing milestones the step completes: names the core defines so that another module's step
    /// can depend on an outcome without naming this module's step (`engine::stock::COSTING_CLOSED`:
    /// the month's cost is final).
    fn completes(&self) -> &[&str] {
        &[]
    }

    fn scope(&self) -> StepScope;
    /// Computes the step for an organization and period. It may read anything (including the
    /// movements written by earlier steps in the same run) and returns movements + diagnostics;
    /// the orchestrator writes them. The step itself writes only through the delegates of its
    /// [`StepCtx`].
    fn run(&self, cx: &mut StepCtx<'_, '_>, org: &Id, period: Period) -> Result<StepOutcome>;

    /// Whether the step belongs to legal entity accounting (Закон № 996-XIV applies to legal
    /// entities, ст. 2 ч. 1). Such a step does not apply to a ФОП, and the closing screen and
    /// printout omit it while it has done nothing (`engine::closing::applicability`).
    fn legal_entity_only(&self) -> bool {
        false
    }

    /// The step's condition on the organization's profile as of the last day of the month. It
    /// narrows the applicability of the step's module; a step that does not apply is not run
    /// (`engine::closing::applicability::decide`). `None` means the step applies wherever its
    /// module does.
    fn applies(&self) -> Option<crate::platform::meta::sections::Visibility> {
        None
    }

    /// Accounts or account groups the step may post to (`"949"`, `"98"`, `"79"`, `"23"`).
    /// Declarative: the order rules of the closing registry
    /// ([`crate::AppBuilder::closing_order_rule`], test CONS-1) are checked against it. Empty means
    /// the step makes no entries.
    fn posts_to(&self) -> &[&str] {
        &[]
    }

    /// Registers the step writes movements to (on behalf of the closing document). Declarative:
    /// `AppBuilder::build` checks that they exist and adds them to the closing recorder's `moves`
    /// ([`crate::AppBuilder::closing_recorder`]), so the closing document never names module
    /// registers. Empty means entries only.
    fn registers(&self) -> &[&str] {
        &[]
    }

    /// Whether the step only checks: it declares no entries and no registers, so skipping it means
    /// that the check passed, not that there was nothing to do.
    fn is_check(&self) -> bool {
        self.posts_to().is_empty() && self.registers().is_empty()
    }

    /// The reason a skipped step did nothing (the `skipReason` of its result, shown instead of an
    /// empty diagnostic, because a bare «Пропущено» looks like a disabled check). By default, a
    /// step that writes nothing (a check: [`ClosingStep::posts_to`] and [`ClosingStep::registers`]
    /// empty) is skipped when it found nothing to report ([`SKIP_CHECK_PASSED`]), and a step that
    /// writes is skipped when the month has nothing for it ([`SKIP_NOTHING_TO_DO`]). A step can
    /// give its own, more precise reason.
    fn skip_reason(&self) -> &str {
        if self.is_check() {
            SKIP_CHECK_PASSED
        } else {
            SKIP_NOTHING_TO_DO
        }
    }

    /// Processors (обробки in `meta.sections`, by code) that the closing screen opens for this
    /// step: depreciation offers a preview of its accrual («Розрахунок за активами»). The step's
    /// owner names its own processors; `App::build` checks that each is registered. Published as
    /// the step's `processors` (`closing.month.get`, `meta.closingSteps`).
    fn processors(&self) -> &[&str] {
        &[]
    }

    /// Processors the closing screen offers for the whole year, next to its commands: the costing
    /// check offers «Перевірити собівартість» before the months are closed. Published as the step's
    /// `yearProcessors` (`meta.closingSteps`) and, collected from all steps in order, as the year's
    /// `processors` (`closing.month.list`).
    fn year_processors(&self) -> &[&str] {
        &[]
    }
}

/// [`ClosingStep::skip_reason`] of a check that found nothing to report.
pub const SKIP_CHECK_PASSED: &str = "Перевірку виконано: зауважень немає";
/// [`ClosingStep::skip_reason`] of a step that writes, when the month has nothing for it.
pub const SKIP_NOTHING_TO_DO: &str =
    "У місяці немає даних для цього кроку: проводок і рухів не потрібно";

/// A registered step: runs the module's step and applies its diagnostic deadlines as of the
/// business date, so every orchestrator sees the escalated severities.
pub(crate) struct RegisteredStep<S: ClosingStep>(pub S);

impl<S: ClosingStep> ClosingStep for RegisteredStep<S> {
    fn code(&self) -> &str {
        self.0.code()
    }
    fn label(&self) -> &str {
        self.0.label()
    }
    fn version(&self) -> u32 {
        self.0.version()
    }
    fn order(&self) -> u32 {
        self.0.order()
    }
    fn after(&self) -> &[&str] {
        self.0.after()
    }
    fn before(&self) -> &[&str] {
        self.0.before()
    }
    fn completes(&self) -> &[&str] {
        self.0.completes()
    }
    fn scope(&self) -> StepScope {
        self.0.scope()
    }
    fn run(&self, cx: &mut StepCtx<'_, '_>, org: &Id, period: Period) -> Result<StepOutcome> {
        let mut out = self.0.run(cx, org, period)?;
        let today = cx.today();
        out.diagnostics = std::mem::take(&mut out.diagnostics)
            .into_iter()
            .map(|d| d.escalate(today))
            .collect();
        Ok(out)
    }
    fn posts_to(&self) -> &[&str] {
        self.0.posts_to()
    }
    fn registers(&self) -> &[&str] {
        self.0.registers()
    }
    fn skip_reason(&self) -> &str {
        self.0.skip_reason()
    }
    fn legal_entity_only(&self) -> bool {
        self.0.legal_entity_only()
    }
    fn applies(&self) -> Option<crate::platform::meta::sections::Visibility> {
        self.0.applies()
    }
    fn processors(&self) -> &[&str] {
        self.0.processors()
    }
    fn year_processors(&self) -> &[&str] {
        self.0.year_processors()
    }
}

/// A step placed by [`ClosingStep::after`]: the step with the number `build` gave it.
struct Placed {
    step: std::sync::Arc<dyn ClosingStep>,
    order: u32,
}

impl ClosingStep for Placed {
    fn code(&self) -> &str {
        self.step.code()
    }
    fn label(&self) -> &str {
        self.step.label()
    }
    fn version(&self) -> u32 {
        self.step.version()
    }
    fn order(&self) -> u32 {
        self.order
    }
    fn after(&self) -> &[&str] {
        self.step.after()
    }
    fn before(&self) -> &[&str] {
        self.step.before()
    }
    fn completes(&self) -> &[&str] {
        self.step.completes()
    }
    fn scope(&self) -> StepScope {
        self.step.scope()
    }
    fn run(&self, cx: &mut StepCtx<'_, '_>, org: &Id, period: Period) -> Result<StepOutcome> {
        self.step.run(cx, org, period)
    }
    fn posts_to(&self) -> &[&str] {
        self.step.posts_to()
    }
    fn registers(&self) -> &[&str] {
        self.step.registers()
    }
    fn skip_reason(&self) -> &str {
        self.step.skip_reason()
    }
    fn legal_entity_only(&self) -> bool {
        self.step.legal_entity_only()
    }
    fn applies(&self) -> Option<crate::platform::meta::sections::Visibility> {
        self.step.applies()
    }
    fn processors(&self) -> &[&str] {
        self.step.processors()
    }
    fn year_processors(&self) -> &[&str] {
        self.step.year_processors()
    }
}

/// Gives each step without a number (`order` 0) the first free number after the latest of the steps
/// it names in [`ClosingStep::after`] (in registration order; a step may follow another placed
/// step), then checks `after` and `before` of every step. `modules` holds each step's module, for
/// the error messages.
pub(crate) fn place_steps(
    steps: &mut [std::sync::Arc<dyn ClosingStep>],
    modules: &[String],
    milestones: &[&str],
    errors: &mut Vec<String>,
) {
    // saturate: a step without a module (an index out of the list) is named by an empty module in the message
    let module = |i: usize| modules.get(i).map_or("", String::as_str);
    let mut used: std::collections::BTreeSet<u32> = steps
        .iter()
        .map(|s| s.order())
        .filter(|o| *o != 0)
        .collect();
    // A step's order, or that of the steps completing a milestone (the latest for `after`, the
    // earliest for `before`); `Some(0)` means one of them is not placed yet.
    let resolve =
        |steps: &[std::sync::Arc<dyn ClosingStep>], name: &str, latest: bool| -> Option<u32> {
            if let Some(s) = steps.iter().find(|s| s.code() == name) {
                return Some(s.order());
            }
            let orders: Vec<u32> = steps
                .iter()
                .filter(|s| s.completes().contains(&name))
                .map(|s| s.order())
                .collect();
            if orders.contains(&0) {
                return Some(0);
            }
            // Also `None` for a declared milestone that no step completes: there is nothing to wait
            // for.
            if latest {
                orders.into_iter().max()
            } else {
                orders.into_iter().min()
            }
        };
    let order_of =
        |steps: &[std::sync::Arc<dyn ClosingStep>], code: &str| resolve(steps, code, true);
    let first_of =
        |steps: &[std::sync::Arc<dyn ClosingStep>], code: &str| resolve(steps, code, false);
    let exists = |steps: &[std::sync::Arc<dyn ClosingStep>], code: &str| {
        milestones.contains(&code)
            || steps
                .iter()
                .any(|s| s.code() == code || s.completes().contains(&code))
    };
    let mut pending: Vec<usize> = (0..steps.len())
        .filter(|i| steps[*i].order() == 0)
        .collect();
    loop {
        let mut progress = false;
        let mut left = Vec::new();
        for i in pending {
            let step = &steps[i];
            if step.after().is_empty() {
                errors.push(format!(
                    "D05 [{}] крок закриття «{}» не має номера й не називає кроку, після якого \
                     виконується (`order` або `after`)",
                    module(i),
                    step.code()
                ));
                continue;
            }
            if let Some(code) = step.after().iter().find(|c| !exists(steps, c)) {
                errors.push(format!(
                    "D05 [{}] крок закриття «{}»: крок чи віха «{code}» (after) не існує",
                    module(i),
                    step.code()
                ));
                continue;
            }
            let orders: Vec<u32> = step
                .after()
                .iter()
                .filter_map(|c| order_of(steps, c))
                .collect();
            if orders.contains(&0) {
                // After a step that is not placed yet.
                left.push(i);
                continue;
            }
            // saturate: the first order of a module without steps is 1
            let mut n = orders.iter().max().copied().unwrap_or(0) + 1;
            while used.contains(&n) {
                n += 1;
            }
            used.insert(n);
            steps[i] = std::sync::Arc::new(Placed {
                step: steps[i].clone(),
                order: n,
            });
            progress = true;
        }
        pending = left;
        if pending.is_empty() {
            break;
        }
        if !progress {
            let codes: Vec<String> = pending
                .iter()
                .map(|i| format!("«{}»", steps[*i].code()))
                .collect();
            errors.push(format!(
                "D12 кроки закриття: {} виконуються один після одного по колу (after) — \
                 приберіть одне з оголошень",
                codes.join(", ")
            ));
            break;
        }
    }
    // The steps left without a number are reported above.
    for (i, step) in steps.iter().enumerate().filter(|(_, s)| s.order() != 0) {
        for code in step.after() {
            match order_of(steps, code) {
                None => {
                    if !exists(steps, code) {
                        errors.push(format!(
                            "D05 [{}] крок закриття «{}»: крок чи віха «{code}» (after) не існує",
                            module(i),
                            step.code()
                        ));
                    }
                }
                Some(o) if o >= step.order() => errors.push(format!(
                    "D05 [{}] крок закриття «{}» (номер {}) має виконуватися після «{code}» \
                     (номер {o})",
                    module(i),
                    step.code(),
                    step.order()
                )),
                Some(_) => {}
            }
        }
        for code in step.before() {
            match first_of(steps, code) {
                None if exists(steps, code) => {}
                None => errors.push(format!(
                    "D05 [{}] крок закриття «{}»: крок чи віха «{code}» (before) не існує",
                    module(i),
                    step.code()
                )),
                Some(o) if o <= step.order() => errors.push(format!(
                    "D05 [{}] крок закриття «{}» (номер {}) має виконуватися до «{code}» \
                     (номер {o}): між кроками, після яких він іде, і «{code}» немає вільного \
                     номера",
                    module(i),
                    step.code(),
                    step.order()
                )),
                Some(_) => {}
            }
        }
    }
}

/// Errors for `AppBuilder::build` about the processors that closing steps name
/// ([`ClosingStep::processors`], [`ClosingStep::year_processors`]). Each must be one of the
/// application's processors (`registered`, after processors without their method are dropped), so
/// the closing screen never offers a button that opens nothing.
pub(crate) fn processor_errors(
    steps: &[(&dyn ClosingStep, &str)],
    registered: &dyn Fn(&str) -> bool,
) -> Vec<String> {
    let mut out = Vec::new();
    for (s, module) in steps {
        for code in s.processors().iter().chain(s.year_processors()) {
            if !registered(code) {
                out.push(format!(
                    "closing step `{}` (module `{module}`) names the processor `{code}`, which \
                     is not registered",
                    s.code()
                ));
            }
        }
    }
    out
}

/// The year's processors on the closing screen ([`ClosingStep::year_processors`]): those of all
/// steps in step order, each once.
pub fn year_processors(steps: &[std::sync::Arc<dyn ClosingStep>]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for code in steps.iter().flat_map(|s| s.year_processors()) {
        if !out.iter().any(|c| c == code) {
            out.push((*code).to_string());
        }
    }
    out
}

/// Closing step registry errors for `AppBuilder::build` (`steps`: `(step, module)` in registration
/// order):
/// * two steps with the same order: the module registration order would silently decide which runs
///   first;
/// * the registered order `rules` ([`crate::AppBuilder::closing_order_rule`]; the accounting core
///   registers rules over the accounts of its chart, CONS-1) checked against the declared
///   [`ClosingStep::posts_to`].
pub(crate) fn registry_errors(
    steps: &[(&dyn ClosingStep, &str)],
    rules: &[crate::app::ClosingOrderRule],
) -> Vec<String> {
    let mut out = Vec::new();
    let mut by_order: std::collections::BTreeMap<u32, Vec<(&str, &str)>> = Default::default();
    for (s, module) in steps {
        by_order
            .entry(s.order())
            .or_default()
            .push((s.code(), module));
    }
    let used: std::collections::BTreeSet<u32> = by_order.keys().copied().collect();
    for (order, same) in &by_order {
        if same.len() < 2 {
            continue;
        }
        let names: Vec<String> = same
            .iter()
            .map(|(code, module)| format!("`{code}` (module `{module}`)"))
            .collect();
        // The free orders between the neighbouring steps, at most three on each side
        // saturate: without a step below, the free orders start at 1.
        let below = used.range(..order).next_back().map_or(1, |b| b + 1);
        let above = used
            .range(order.saturating_add(1)..)
            .next()
            .copied()
            // saturate: without a step above, there are three free orders above
            .unwrap_or(order.saturating_add(4));
        let lower: Vec<u32> = (below..*order).rev().take(3).collect();
        let free: Vec<String> = lower
            .into_iter()
            .rev()
            .chain((order.saturating_add(1)..above).take(3))
            .map(|o| o.to_string())
            .collect();
        let hint = if free.is_empty() {
            "move a neighbouring step as well".to_string()
        } else {
            format!("free orders next to it: {}", free.join(", "))
        };
        out.push(format!(
            "closing steps {} have the same order {order}: give each a unique order in the \
             order it must run ({hint})",
            names.join(", ")
        ));
    }
    let posts: Vec<(&str, u32, Vec<String>)> = steps
        .iter()
        .map(|(s, _)| {
            let accounts = s.posts_to().iter().map(|a| a.to_string()).collect();
            (s.code(), s.order(), accounts)
        })
        .collect();
    let posts: Vec<(&str, u32, &[String])> = posts
        .iter()
        .map(|(c, o, a)| (*c, *o, a.as_slice()))
        .collect();
    for rule in rules {
        out.extend(
            rule(&posts)
                .into_iter()
                .map(|v| format!("closing step order (CONS-1): {v}")),
        );
    }
    out
}

/// The state of a month's last closing recorded in `pri_core_closing_periods` (the values of its
/// `CHECK`): closed, failed attempt or reopened. The code is the value of the `state` column (and
/// of the closing notification).
#[derive(Debug, Clone, Copy, PartialEq, Eq, crate::CodeEnum)]
#[code_enum(closed)]
pub(crate) enum ClosingState {
    #[value(code = "CLOSED")]
    Closed,
    #[value(code = "FAILED")]
    Failed,
    #[value(code = "REOPENED")]
    Reopened,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    struct Step(&'static str, u32, &'static [&'static str]);

    impl ClosingStep for Step {
        fn version(&self) -> u32 {
            1
        }
        fn code(&self) -> &str {
            self.0
        }
        fn label(&self) -> &str {
            self.0
        }
        fn order(&self) -> u32 {
            self.1
        }
        fn scope(&self) -> StepScope {
            StepScope::EveryMonth
        }
        fn run(&self, _: &mut StepCtx<'_, '_>, _: &Id, _: Period) -> Result<StepOutcome> {
            Ok(StepOutcome::skipped())
        }
        fn posts_to(&self) -> &[&str] {
            self.2
        }
    }

    /// A step placed by the steps it runs after.
    struct After(
        &'static str,
        &'static [&'static str],
        &'static [&'static str],
    );

    impl ClosingStep for After {
        fn version(&self) -> u32 {
            1
        }
        fn code(&self) -> &str {
            self.0
        }
        fn label(&self) -> &str {
            self.0
        }
        fn after(&self) -> &[&str] {
            self.1
        }
        fn before(&self) -> &[&str] {
            self.2
        }
        fn scope(&self) -> StepScope {
            StepScope::EveryMonth
        }
        fn run(&self, _: &mut StepCtx<'_, '_>, _: &Id, _: Period) -> Result<StepOutcome> {
            Ok(StepOutcome::skipped())
        }
    }

    /// A numbered step that completes a milestone.
    struct Completes(&'static str, u32, &'static [&'static str]);

    impl ClosingStep for Completes {
        fn version(&self) -> u32 {
            1
        }
        fn code(&self) -> &str {
            self.0
        }
        fn label(&self) -> &str {
            self.0
        }
        fn order(&self) -> u32 {
            self.1
        }
        fn completes(&self) -> &[&str] {
            self.2
        }
        fn scope(&self) -> StepScope {
            StepScope::EveryMonth
        }
        fn run(&self, _: &mut StepCtx<'_, '_>, _: &Id, _: Period) -> Result<StepOutcome> {
            Ok(StepOutcome::skipped())
        }
    }

    #[test]
    fn a_step_after_a_milestone_follows_every_step_that_completes_it() {
        use std::sync::Arc;
        let (orders, errors) = placed(vec![
            Arc::new(Completes("inventory.costing", 30, &["stock.costing"])),
            Arc::new(Completes("levels", 34, &["stock.costing"])),
            Arc::new(Step("overhead", 35, &[])),
            Arc::new(After("agents", &["stock.costing"], &["close"])),
            Arc::new(Step("close", 70, &[])),
        ]);
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(orders[3], ("agents".to_string(), 36));
        // A declared milestone no step completes: the first free number.
        let (orders, errors) = placed(vec![
            Arc::new(Step("checks", 1, &[])),
            Arc::new(After("agents", &["stock.costing"], &[])),
        ]);
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(orders[1], ("agents".to_string(), 2));
    }

    fn placed(steps: Vec<std::sync::Arc<dyn ClosingStep>>) -> (Vec<(String, u32)>, Vec<String>) {
        let mut steps = steps;
        let modules = vec!["m".to_string(); steps.len()];
        let mut errors = Vec::new();
        place_steps(&mut steps, &modules, &["stock.costing"], &mut errors);
        (
            steps
                .iter()
                .map(|s| (s.code().to_string(), s.order()))
                .collect(),
            errors,
        )
    }

    #[test]
    fn a_step_without_a_number_takes_the_first_free_one_after_the_steps_it_names() {
        use std::sync::Arc;
        // Costing 30, payroll 31, production 32, closing 70: after costing → 33; a step after that
        // one → 34.
        let (orders, errors) = placed(vec![
            Arc::new(Step("inventory.costing_check", 30, &[])),
            Arc::new(Step("payroll", 31, &[])),
            Arc::new(Step("production", 32, &[])),
            Arc::new(After("later", &["agent_checks"], &[])),
            Arc::new(After(
                "agent_checks",
                &["inventory.costing_check"],
                &["close"],
            )),
            Arc::new(Step("close", 70, &[])),
        ]);
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(orders[4], ("agent_checks".to_string(), 33));
        assert_eq!(orders[3], ("later".to_string(), 34));
        // No free number before the step it must precede.
        let (_, errors) = placed(vec![
            Arc::new(Step("inventory.costing_check", 30, &[])),
            Arc::new(Step("close", 31, &[])),
            Arc::new(After(
                "agent_checks",
                &["inventory.costing_check"],
                &["close"],
            )),
        ]);
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(
            errors[0].contains("має виконуватися до «close»"),
            "{errors:?}"
        );
        // An unknown step, no step named, a cycle.
        let (_, errors) = placed(vec![
            Arc::new(After("a", &["missing"], &[])),
            Arc::new(After("b", &[], &[])),
            Arc::new(After("c", &["d"], &[])),
            Arc::new(After("d", &["c"], &[])),
        ]);
        assert_eq!(errors.len(), 3, "{errors:?}");
        assert!(errors[0].contains("крок чи віха «missing» (after) не існує"));
        assert!(errors[1].contains("не має номера й не називає кроку"));
        assert!(errors[2].contains("по колу"));
    }

    fn registry(steps: &[(&Step, &str)]) -> Vec<String> {
        let steps: Vec<(&dyn ClosingStep, &str)> = steps
            .iter()
            .map(|(s, m)| (*s as &dyn ClosingStep, *m))
            .collect();
        registry_errors(&steps, &[crate::accounting::closing::order_rule])
    }

    #[test]
    fn registry_refuses_two_steps_with_one_order() {
        let checks = Step("period_checks", 5, &[]);
        let cash = Step("cash.control", 5, &[]);
        let fx = Step("fx_revaluation", 10, &["714", "945"]);
        let e = registry(&[(&cash, "cash"), (&fx, "closing"), (&checks, "closing")]);
        assert_eq!(e.len(), 1, "{e:?}");
        assert!(
            e[0].contains(
                "`cash.control` (module `cash`), `period_checks` (module `closing`) have the same order 5"
            ),
            "{e:?}"
        );
        assert!(
            e[0].contains("free orders next to it: 2, 3, 4, 6, 7, 8"),
            "{e:?}"
        );
        // unique orders pass
        let checks = Step("period_checks", 6, &[]);
        assert!(registry(&[(&cash, "cash"), (&fx, "closing"), (&checks, "closing")]).is_empty());
        // No free order between the neighbours.
        let a = Step("a", 29, &[]);
        let b = Step("b", 29, &[]);
        let before = Step("before", 28, &[]);
        let after = Step("after", 30, &[]);
        let e = registry(&[(&before, "m"), (&a, "m"), (&b, "n"), (&after, "m")]);
        assert_eq!(e.len(), 1, "{e:?}");
        assert!(e[0].contains("move a neighbouring step as well"), "{e:?}");
    }

    #[test]
    fn registry_enforces_the_order_rules_of_posts_to() {
        // ЄП on order 82 it would leave a balance on 949 after step 70
        let tax = Step("fop.single_tax", 82, &["949", "641"]);
        let close = Step("close_income_expense", 70, &["79", "70", "90", "92"]);
        let e = registry(&[(&tax, "fop"), (&close, "closing")]);
        assert_eq!(e.len(), 1, "{e:?}");
        assert!(e[0].starts_with("closing step order (CONS-1): крок «fop.single_tax» (order 82)"));
        let tax = Step("fop.single_tax", 64, &["949", "641"]);
        assert!(registry(&[(&tax, "fop"), (&close, "closing")]).is_empty());
    }

    #[test]
    fn scope_applies() {
        let mar: Period = "2026-03".parse().unwrap();
        let apr: Period = "2026-04".parse().unwrap();
        let dec: Period = "2026-12".parse().unwrap();
        assert!(StepScope::EveryMonth.applies_to(apr));
        assert!(StepScope::QuarterEnd.applies_to(mar));
        assert!(!StepScope::QuarterEnd.applies_to(apr));
        assert!(StepScope::YearEnd.applies_to(dec));
        assert!(!StepScope::YearEnd.applies_to(mar));
    }

    #[test]
    fn diagnostic_serializes_like_the_contract() {
        let id = Id::from_u128(7);
        let d = Diagnostic::new(
            crate::closing::Severity::Warning,
            "overhead_base_zero",
            "База розподілу дорівнює нулю",
        )
        .cause("Немає прямих витрат")
        .fix("Перевірте статті витрат")
        .link(Link::Document { id });
        assert_eq!(
            serde_json::to_value(&d).unwrap(),
            json!({"severity":"WARNING","code":"overhead_base_zero","message":"База розподілу дорівнює нулю",
                   "cause":"Немає прямих витрат","fix":"Перевірте статті витрат",
                   "link":{"kind":"DOCUMENT","id":"00000000-0000-0000-0000-000000000007"}})
        );
        let o = StepOutcome {
            diagnostics: vec![Diagnostic::new(crate::closing::Severity::Error, "x", "y")],
            ..Default::default()
        };
        assert!(o.has_errors());
        assert!(StepOutcome::skipped().skipped);
    }

    #[test]
    fn a_warning_with_a_deadline_becomes_an_error_after_it() {
        let day = |d: u32| NaiveDate::from_ymd_opt(2026, 10, d).unwrap();
        // The notice to the ТЦК is due within 7 days of the hiring order.
        let d = Diagnostic::new(
            crate::closing::Severity::Warning,
            "tck_notice_overdue",
            "Не подано повідомлення ТЦК",
        )
        .until(day(8));
        assert_eq!(
            serde_json::to_value(&d).unwrap()["deadline"],
            json!("2026-10-08")
        );
        let on_time = d.clone().escalate(day(8));
        assert_eq!(on_time.severity, Severity::Warning);
        assert_eq!(on_time.cause, None);
        let late = d
            .clone()
            .cause("Наказ № 5-к від 01.10.2026")
            .escalate(day(9));
        assert_eq!(late.severity, Severity::Error);
        assert_eq!(
            late.cause.as_deref(),
            Some("Наказ № 5-к від 01.10.2026. Строк минув 08.10.2026 (сьогодні 09.10.2026)")
        );
        // Info and error diagnostics are not changed; a warning without a deadline stays a warning.
        let info = Diagnostic::new(crate::closing::Severity::Info, "x", "y")
            .until(day(1))
            .escalate(day(9));
        assert_eq!(info.severity, Severity::Info);
        let plain = Diagnostic::new(crate::closing::Severity::Warning, "x", "y").escalate(day(9));
        assert_eq!(plain.severity, Severity::Warning);
        assert!(
            serde_json::to_value(&plain)
                .unwrap()
                .get("deadline")
                .is_none()
        );
    }
}

/// The time spent in each phase of a month closing (`accounting::closing::close_month`), for
/// logging long closings. Closing a month of a full database on a slow machine comes close to the
/// minute the client waits; the steps take 96–97 % of it.
#[derive(Debug, Default)]
pub(crate) struct ClosingPhases {
    /// The checks before the run (the sequence, the previous month current).
    pub(crate) checks: std::time::Duration,
    /// The steps of the closing.
    pub(crate) steps: std::time::Duration,
    /// The fingerprint of the inputs and the stamp of the norms.
    pub(crate) fingerprint: std::time::Duration,
    /// The snapshot of the amounts, which the impact report reads.
    pub(crate) snapshot: std::time::Duration,
}

/// A closing that takes longer than this (milliseconds) is logged with its phases (closing a month
/// of a full demo database takes 4–120 s on the development machine).
const LONG_CLOSING_MS: u64 = 10_000;

/// `d` in milliseconds, saturating: a duration of 584 million years would not matter.
fn ms(d: std::time::Duration) -> u64 {
    d.as_secs()
        .saturating_mul(1000)
        .saturating_add(u64::from(d.subsec_millis()))
}

impl ClosingPhases {
    /// Tells the closing of `period` of `org` that took `total`: with its phases when it was long.
    pub(crate) fn log(&self, org: &kernel::Id, period: kernel::Period, total: std::time::Duration) {
        if ms(total) >= LONG_CLOSING_MS {
            tracing::info!(
                %org, %period, total_ms = ms(total), checks_ms = ms(self.checks),
                steps_ms = ms(self.steps), fingerprint_ms = ms(self.fingerprint),
                snapshot_ms = ms(self.snapshot), "довге закриття місяця"
            );
        } else {
            tracing::debug!(%org, %period, total_ms = ms(total), "закриття місяця");
        }
    }
}
