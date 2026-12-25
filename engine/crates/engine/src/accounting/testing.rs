//! Test harness: an in-memory application with chosen modules, RPC calls through the real
//! dispatcher and fixture helpers.
//!
//! ```
//! use engine::testing::TestApp;
//! use serde_json::json;
//! let mut t = TestApp::new();
//! let org = t.org("ТОВ «Тест»");
//! let info = t.ok("system.info.get", json!({}));
//! assert_eq!(info["today"], "2026-03-15");
//! let list = t.ok("catalog.list", json!({"type": "organization"}));
//! assert_eq!(list["total"], 1);
//! # let _ = org;
//! ```
#![allow(
    clippy::expect_used,
    clippy::panic,
    clippy::as_conversions,
    clippy::wildcard_enum_match_arm,
    reason = "the test harness: a failed fixture call stops the test with its message, as \
              `unwrap` in a test does; it is compiled only into the builds of the tests (the \
              feature `test-stubs`), so that the tests of every crate share it"
)]

use std::process::Command;
use std::sync::Arc;

use chrono::NaiveDate;
use kernel::{Amount, Id, MomentBound, Rate};
use rusqlite::Connection;
use serde_json::{Value, json};

use crate::EngineModule;
use crate::app::{App, AppBuilder, CoreBuilder, Module, ModuleBuilder, PlatformModule};
use crate::ctx::{Change, ReadCtx, WriteCtx};
use crate::document::{DocChecks, Document, DocumentType, MovementSet, Phase};
use crate::error::{Error, Result};
use crate::gl::{AccountQuery, StoredGlEntry};
use crate::info::AccountingPolicy;
use crate::meta::DocumentTypeMeta;
use crate::posting::{PostingCtx, PostingReads};
use crate::report::ReportResult;

/// A diagnostic with any string code, for testing code that reads diagnostics (grouping the days of
/// a limit, the rules of a set of forms). Outside tests, a module creates one only from a notice in
/// its catalogue (`Diagnostic::from(Notice)`).
pub fn diagnostic(
    severity: crate::closing::Severity,
    code: &str,
    message: impl Into<String>,
) -> crate::closing::Diagnostic {
    crate::closing::Diagnostic::new(severity, code, message)
}

/// [`diagnostic`] with a cause and an action, as the core makes a failure of a step.
pub fn diagnostic_with(
    severity: crate::closing::Severity,
    code: &str,
    message: impl Into<String>,
    cause: &str,
    fix: &str,
) -> crate::closing::Diagnostic {
    crate::closing::Diagnostic::new(severity, code, message)
        .cause(cause)
        .fix(fix)
}

/// Reads a text or a flag from a JSON object without a label, for test assertions on a call's
/// answer or a stored row. Production code reads a field with its label
/// ([`crate::fields::Fields::text_of`], [`crate::fields::Fields::flag_of`], a typed read), so an
/// error shows the accountant the label, not the code of the field. This trait is in the test
/// harness only (`test-stubs`).
pub trait TestFields {
    /// [`crate::fields::Fields::text_of`] named by the key.
    fn get_str(&self, key: &str) -> crate::error::Result<String>;
    /// [`crate::fields::Fields::opt_text_of`] named by the key.
    fn opt_str(&self, key: &str) -> crate::error::Result<Option<String>>;
    /// [`crate::fields::Fields::flag_of`] named by the key.
    fn get_bool(&self, key: &str) -> crate::error::Result<bool>;
    /// [`crate::fields::Fields::opt_flag_of`] named by the key.
    fn opt_bool(&self, key: &str) -> crate::error::Result<Option<bool>>;
}

impl<F: crate::fields::Fields + ?Sized> TestFields for F {
    fn get_str(&self, key: &str) -> crate::error::Result<String> {
        self.text_of(key, key)
    }
    fn opt_str(&self, key: &str) -> crate::error::Result<Option<String>> {
        self.opt_text_of(key, key)
    }
    fn get_bool(&self, key: &str) -> crate::error::Result<bool> {
        self.flag_of(key, key)
    }
    fn opt_bool(&self, key: &str) -> crate::error::Result<Option<bool>> {
        self.opt_flag_of(key, key)
    }
}

/// Writes the value of a field into a row as stored, including a damaged one (a text in a flag, a
/// word in a date, a list in a code), for tests of the strict readings. Typed writing cannot
/// produce such values, because [`crate::typed::TypedRow::write`] takes the type of the field. The
/// field is named by its typed identifier, not by a string (`no_string_fields`). In the test
/// harness only (`test-stubs`).
pub trait StoredFields {
    /// Writes `stored` as the JSON of `field`, whatever its type.
    fn store<T: ?Sized>(&mut self, field: crate::typed::FieldId<T, impl Sized>, stored: Value);
}

impl StoredFields for crate::fields::Row {
    fn store<T: ?Sized>(&mut self, field: crate::typed::FieldId<T, impl Sized>, stored: Value) {
        self.insert(field.name().to_string(), stored);
    }
}

/// The VAT rates on `date` from the built-in versions of the norm list `vat_rates` (the data file
/// of the core, no database): the [`crate::vat::VatRates`] that a pure function takes in a test.
pub fn vat_rates_on(date: NaiveDate) -> crate::vat::VatRates {
    let versions: Vec<crate::norms::NormVersion> = crate::platform::ledger::norm_data::parse(
        &crate::norm_data!("norms/engine.yaml"),
        "engine",
    )
    .expect("the data file of the norms of the core")
    .into_iter()
    .map(|b| b.version)
    .filter(|v| v.code == "vat_rates")
    .collect();
    crate::vat::VatRates::of_versions(&versions, date).expect("the rates of VAT on the date")
}

/// Writes a dimension set of «code of the analytic type → value» pairs once and returns its key as
/// stored, for tests of the R analytics format that run before the core splits entry sides into
/// sets itself. `None` if there are no pairs.
pub fn store_dim_set(
    conn: &rusqlite::Connection,
    pairs: &[(&str, kernel::Id)],
) -> crate::error::Result<Option<String>> {
    use crate::platform::analytics::AnalyticTypeCode;
    let mut typed = Vec::with_capacity(pairs.len());
    for (code, value) in pairs {
        let code = AnalyticTypeCode::parse(code).map_err(crate::error::Error::internal)?;
        typed.push((code, *value));
    }
    let Some(set) = crate::platform::analytics::dim_set::DimSet::new(typed)? else {
        return Ok(None);
    };
    Ok(Some(
        crate::platform::analytics::dim_set::store(conn, &set)?.text(),
    ))
}

/// [`store_dim_set`] inside the write transaction `tx`: a test module of the scenario runner writes
/// the sets that its entries carry before it posts them (the entries reference
/// `led_core_dim_sets`), as long as no document of the product splits the sides itself.
pub fn store_dim_set_in(
    tx: &WriteCtx<'_>,
    pairs: &[(&str, kernel::Id)],
) -> crate::error::Result<Option<String>> {
    store_dim_set(tx.conn(), pairs)
}

/// `e` with dimension sets made from the pairs `dr` and `cr` on its sides (the core computes the
/// keys; an empty list means no set), for tests of the set rules that run before the core splits
/// the sides of entries itself. The sets are not written; [`store_dim_set`] writes one.
pub fn entry_with_dims(
    mut e: crate::gl::GlEntry,
    dr: &[(&str, kernel::Id)],
    cr: &[(&str, kernel::Id)],
) -> crate::error::Result<crate::gl::GlEntry> {
    use crate::platform::analytics::AnalyticTypeCode;
    let key = |pairs: &[(&str, kernel::Id)]| -> crate::error::Result<_> {
        let mut typed = Vec::with_capacity(pairs.len());
        for (code, value) in pairs {
            typed.push((
                AnalyticTypeCode::parse(code).map_err(crate::error::Error::internal)?,
                *value,
            ));
        }
        Ok(crate::platform::analytics::dim_set::DimSet::new(typed)?.map(|s| s.key()))
    };
    e.dr_dims = key(dr)?;
    e.cr_dims = key(cr)?;
    Ok(e)
}

/// The impact report of a re-closing computed in one dry run of all its months: the reference that
/// the report built in parts (`closing.impact.start`) must equal.
pub use crate::accounting::closing::impact::impact_in_one_pass;

/// Lifts the guard of the core tables (`crate::platform::write_guard`) for the statements that `f`
/// prepares, for a test that damages a database on purpose. Only with the test features.
pub fn unguarded<R>(f: impl FnOnce() -> R) -> R {
    crate::platform::write_guard::unguarded(f)
}

/// The proof of a release seed, for a test that sets up a database with system roles as an older
/// release left them (`access::store::update_role` requires it for a system role). Only with the
/// test features: a product build writes a system role only in the roles seeder.
pub fn older_release_seed() -> crate::platform::access::store::ReleaseSeed {
    crate::platform::access::store::ReleaseSeed::older_release()
}

/// The write context under a calculator's [`crate::DerivedTx`], for a test calculator that breaks
/// the scope of the derived writer on purpose (with a row of another source) to show that the run
/// time still checks it (`engine.derived_write_scope`). Only with the test features: a calculator
/// writes only its own source.
pub fn derived_raw<'r, 'a>(tx: &'r mut crate::DerivedTx<'_, 'a>) -> &'r mut WriteCtx<'a> {
    tx.raw_for_tests()
}

/// Runs the closing step `step` the way the closing orchestrator does (the scope of the step, the
/// read-only connection, its [`crate::StepCtx`]; `closing::run_step`) and returns its outcome
/// without writing it, for tests of a step. Only with the test features: module code does not run
/// closing steps.
pub fn run_closing_step(
    tx: &mut WriteCtx<'_>,
    step: &dyn crate::ClosingStep,
    org: &Id,
    period: kernel::Period,
) -> Result<crate::StepOutcome> {
    crate::platform::closing::run_step(
        tx,
        &crate::platform::closing::Applicable::new(step, None),
        org,
        period,
    )
}

/// The write context under a closing step's [`crate::StepCtx`], for a test step that writes outside
/// its outcome on purpose, to show that the run time still rejects it: through the read-only
/// connection of the run and `engine.step_writes_outcome` of the write API. Only with the test
/// features: a step writes only through its outcome and the delegates of its context.
pub fn step_raw<'r, 'a>(cx: &'r mut crate::StepCtx<'_, 'a>) -> &'r mut WriteCtx<'a> {
    cx.raw()
}

/// Calls the registered RPC method `method` for reading inside a dry run (`ReadCtx::call_read`):
/// the tests of the mechanism; module code reads another module's data through a port. Only
/// with the test features.
pub fn call_read(ctx: &ReadCtx<'_>, method: &str, params: Value) -> Result<Option<Value>> {
    ctx.call_read(method, params)
}

/// The version of the norm `code` in force on `date` (`ReadCtx::norm_version`). Only with the
/// test features: module code reads a norm by its typed key (`engine::norms::keys`).
pub fn norm_version(
    ctx: &ReadCtx<'_>,
    code: &str,
    date: NaiveDate,
) -> Result<Option<crate::platform::ledger::norms::NormVersion>> {
    ctx.norm_version(code, date)
}

/// The number of the norm `code` on `date` (`ReadCtx::norm`). Only with the test features.
pub fn norm(ctx: &ReadCtx<'_>, code: &str, date: NaiveDate) -> Result<kernel::Decimal> {
    ctx.norm(code, date)
}

/// The text of the norm `code` on `date` (`ReadCtx::norm_str`). Only with the test features.
pub fn norm_str(ctx: &ReadCtx<'_>, code: &str, date: NaiveDate) -> Result<String> {
    ctx.norm_str(code, date)
}

/// The versions as the calculations see them, of one code or of all (`ReadCtx::norm_versions`).
/// Only with the test features.
pub fn norm_versions(
    ctx: &ReadCtx<'_>,
    code: Option<&str>,
) -> Result<Vec<crate::platform::ledger::norms::NormVersion>> {
    ctx.norm_versions(code)
}

/// The versions of both layers as stored (`ReadCtx::norm_version_rows`). Only with the test
/// features.
pub fn norm_version_rows(
    ctx: &ReadCtx<'_>,
    code: Option<&str>,
) -> Result<Vec<crate::platform::ledger::norms::NormVersion>> {
    ctx.norm_version_rows(code)
}

/// The versions of one layer (`ReadCtx::norm_layer`). Only with the test features.
pub fn norm_layer(
    ctx: &ReadCtx<'_>,
    origin: crate::platform::ledger::norms::Origin,
) -> Result<Vec<crate::platform::ledger::norms::NormVersion>> {
    ctx.norm_layer(origin)
}

/// The value of a monthly series for a month (`ReadCtx::norm_month`). Only with the test
/// features.
pub fn norm_month(
    ctx: &ReadCtx<'_>,
    code: &str,
    period: kernel::Period,
) -> Result<Option<kernel::Decimal>> {
    ctx.norm_month(code, period)
}

/// The values of a monthly series for `from..=to` (`ReadCtx::norm_series`). Only with the test
/// features.
pub fn norm_series(
    ctx: &ReadCtx<'_>,
    code: &str,
    from: kernel::Period,
    to: kernel::Period,
    with_proposed: bool,
) -> Result<Vec<crate::platform::ledger::norms::SeriesPoint>> {
    ctx.norm_series(code, from, to, with_proposed)
}

/// Runs `f` with the days of `key` open (`WriteCtx::with_period_key`: a month closing run in tests
/// of a closing step or of the locked period). Only with the test features: module code does not
/// open a closed period.
pub fn with_period_key<'a, R>(
    tx: &mut WriteCtx<'a>,
    key: crate::platform::integrity::PeriodKey,
    f: impl FnOnce(&mut WriteCtx<'a>) -> Result<R>,
) -> Result<R> {
    tx.with_period_key(key, f)
}

/// The raw write API of the books on `tx`: the movements and entries of any recorder with any
/// source, the removal of a recorder's rows, costing requests, a system document, a catalog row and
/// an account that bypass their validation, a trial pass, the lock date and the reposting of a
/// period, a round of the calculators. The engine writes the books through it (the posting
/// pipeline, the closing orchestrator, the calculators through their `DerivedTx`); a test uses it
/// to set up or break the books on purpose. Only with the test features: a use case of a module
/// writes the books by posting its documents, through its own calculator (`WriteCtx::derived`) and
/// by reposting its own posted document (`WriteCtx::repost_primary`).
pub fn raw<'t, 'a>(tx: &'t mut WriteCtx<'a>) -> Raw<'t, 'a> {
    Raw { tx }
}

/// A «Система» write context on `conn` (inside the caller's transaction) without a module, for
/// tests of the write API and of the mechanism. Only with the test features: module code gets its
/// context from the platform, on behalf of its module (`WriteCtx::new` is internal).
pub fn write_ctx<'a>(app: &'a App, conn: &'a Connection) -> WriteCtx<'a> {
    WriteCtx::new(app, conn)
}

/// [`write_ctx`] of `actor`.
pub fn write_ctx_of<'a>(
    app: &'a App,
    conn: &'a Connection,
    actor: &'a crate::ctx::Actor,
) -> WriteCtx<'a> {
    WriteCtx::with_actor(app, conn, actor)
}

/// The database of an earlier release updated by this one with everything through `last` closed or
/// filed: the start of the changed `rule` ([`crate::rule_start`]) for `org`, as the seeder of the
/// rule records it.
pub fn updated_with_rule(
    app: &App,
    conn: &Connection,
    org: &Id,
    rule: &str,
    last: NaiveDate,
) -> Result<()> {
    let mut ctx = write_ctx(app, conn);
    crate::rule_start::record(
        &mut ctx,
        org,
        rule,
        kernel::dates::next_day(last),
        Some(last),
    )?;
    ctx.run_calculators()?;
    ctx.check_invariants()
}

/// A simple migration of a later version (`store::Migration::generated`) for tests of database
/// upgrades. Its text is generated now from the declarations of `tables` over an empty schema
/// (`store::schema::missing_generated`, the generator that a product migration runs once and keeps
/// the result of), so the tables are created exactly as declared. Leaks the text (this is a test
/// process).
pub fn generated_migration(
    id: &'static str,
    tables: &'static [crate::platform::storage::Table],
) -> store::Migration {
    const PATH: &str = "(the test of an upgrade)";
    let missing =
        store::schema::missing_generated(&[store::Migration::generated(id, "", PATH, tables)])
            .expect("the change is simple");
    let block = &missing.first().expect("the text is generated").block;
    let file: &'static str = Box::leak(block.clone().into_boxed_str());
    store::Migration::generated(id, file, PATH, tables)
}

/// A recorder built from its parts (`Recorder::of` takes a document), for tests of the write API
/// that write rows of made-up recorders. Only with the test features.
pub fn recorder(doc: crate::typed::AnyDocRef, org: Id, moment: kernel::Moment) -> crate::Recorder {
    crate::Recorder::new(doc.id(), org, moment)
}

/// The raw write API of the books ([`raw`]), with methods named like those of `WriteCtx`.
pub struct Raw<'t, 'a> {
    tx: &'t mut WriteCtx<'a>,
}

impl<'a> Raw<'_, 'a> {
    /// `WriteCtx::set_core_info`: writes a record of a register that belongs to a core API (the
    /// accounting policy) without going through that API, for tests of a policy replaced with no
    /// recalculation. The keys that its readers would replay (`Calculator::reads`,
    /// `platform::ledger::calc_reads`) are dropped, so the books stay as they were (a stale cost on
    /// purpose); keys made dirty earlier stay dirty.
    pub fn set_core_info(
        &mut self,
        register: &str,
        org: Option<&Id>,
        period: NaiveDate,
        dims: &[&str],
        value: Value,
    ) -> Result<()> {
        let before = self.tx.take_dirty();
        let written = self.tx.set_core_info(register, org, period, dims, value);
        drop(self.tx.take_dirty());
        for e in before {
            self.tx.mark_dirty(e);
        }
        written
    }

    /// `WriteCtx::stamp_rule_set`: the rule set of a closed month without the closing.
    pub fn stamp_rule_set(&mut self, org: &Id, period: kernel::Period) -> Result<()> {
        self.tx.stamp_rule_set(org, period)
    }

    /// `WriteCtx::unstamp_rule_set`.
    pub fn unstamp_rule_set(&mut self, org: &Id, period: kernel::Period) -> Result<()> {
        self.tx.unstamp_rule_set(org, period)
    }

    /// `WriteCtx::insert_movement`.
    pub fn insert_movement(
        &mut self,
        recorder: &crate::Recorder,
        source: &str,
        m: &crate::RegMovement,
    ) -> Result<i64> {
        // The author in the form that the writer of `source` takes (`ledger::writer::author`).
        let source: crate::MovementSource = source.into();
        let mut books = self
            .tx
            .ledger(&crate::platform::ledger::writer::TestCap::new());
        let author = books.author(&recorder.id, &source)?;
        books.insert_movement(recorder, &source, m, author)
    }

    /// `WriteCtx::insert_gl_entry`.
    pub fn insert_gl_entry(
        &mut self,
        recorder: &crate::Recorder,
        source: &str,
        e: &crate::GlEntry,
        chart: &crate::Chart,
    ) -> Result<Option<i64>> {
        // The author in the form that the writer of `source` takes (`ledger::writer::author`).
        let source: crate::MovementSource = source.into();
        let mut books = self
            .tx
            .ledger(&crate::platform::ledger::writer::TestCap::new());
        let author = books.author(&recorder.id, &source)?;
        books.insert_gl_entry(recorder, &source, e, chart, author)
    }

    /// `WriteCtx::write_movements`.
    pub fn write_movements(
        &mut self,
        recorder: &crate::Recorder,
        source: &str,
        set: MovementSet,
    ) -> Result<()> {
        self.tx.write_movements(
            &crate::platform::ledger::writer::TestCap::new(),
            recorder,
            &source.into(),
            set,
        )
    }

    /// `WriteCtx::replace_movements`.
    pub fn replace_movements(
        &mut self,
        recorder: &crate::Recorder,
        source: &str,
        set: MovementSet,
    ) -> Result<()> {
        self.tx.replace_movements(
            &crate::platform::ledger::writer::TestCap::new(),
            recorder,
            &source.into(),
            set,
        )
    }

    /// `WriteCtx::replace_changed`.
    pub fn replace_changed(
        &mut self,
        recorder: &crate::Recorder,
        source: &str,
        set: MovementSet,
    ) -> Result<crate::platform::ledger::replace::Replaced> {
        self.tx.replace_changed(recorder, &source.into(), set)
    }

    /// `WriteCtx::clear_movements`.
    pub fn clear_movements(&mut self, recorder_id: &Id) -> Result<()> {
        self.tx.clear_movements(
            &crate::platform::ledger::writer::TestCap::new(),
            recorder_id,
        )
    }

    /// `WriteCtx::delete_movements`.
    pub fn delete_movements(
        &mut self,
        recorder_id: &Id,
        source: Option<&str>,
        line_no: Option<i64>,
    ) -> Result<usize> {
        self.tx
            .ledger(&crate::platform::ledger::writer::TestCap::new())
            .delete_movements(
                recorder_id,
                source.map(crate::MovementSource::from).as_ref(),
                line_no,
            )
    }

    /// `WriteCtx::delete_gl_entries`.
    pub fn delete_gl_entries(
        &mut self,
        recorder_id: &Id,
        source: Option<&str>,
        line_no: Option<i64>,
    ) -> Result<usize> {
        self.tx
            .ledger(&crate::platform::ledger::writer::TestCap::new())
            .delete_gl_entries(
                recorder_id,
                source.map(crate::MovementSource::from).as_ref(),
                line_no,
            )
    }

    /// `WriteCtx::insert_costing_request`.
    pub fn insert_costing_request(
        &mut self,
        recorder: &crate::Recorder,
        req: &crate::CostingRequest,
    ) -> Result<i64> {
        self.tx
            .ledger(&crate::platform::ledger::writer::TestCap::new())
            .insert_costing_request(recorder, req)
    }

    /// `WriteCtx::delete_costing_requests`.
    pub fn delete_costing_requests(&mut self, recorder_id: &Id) -> Result<usize> {
        self.tx
            .ledger(&crate::platform::ledger::writer::TestCap::new())
            .delete_costing_requests(recorder_id)
    }

    /// `WriteCtx::delete_info_by_recorder`.
    pub fn delete_info_by_recorder(&mut self, recorder_id: &Id) -> Result<usize> {
        self.tx.delete_info_by_recorder(recorder_id)
    }

    /// `WriteCtx::update_system_document_body`.
    pub fn update_system_document_body(
        &mut self,
        id: &Id,
        header: crate::Row,
        tables: indexmap::IndexMap<String, Vec<crate::Row>>,
        totals: crate::Row,
    ) -> Result<Document> {
        self.tx
            .update_system_document_body(id, header, tables, totals)
    }

    /// `WriteCtx::insert_catalog_row`.
    pub fn insert_catalog_row(&mut self, item: &crate::CatalogItem) -> Result<()> {
        self.tx.insert_catalog_row(item)
    }

    /// `WriteCtx::upsert_account`.
    pub fn upsert_account(&mut self, account: &crate::Account) -> Result<()> {
        self.tx.upsert_account(account)
    }

    /// `WriteCtx::provisional`.
    pub fn provisional<R>(&mut self, f: impl FnOnce(&mut WriteCtx<'a>) -> Result<R>) -> Result<R> {
        self.tx.provisional(f)
    }

    /// `WriteCtx::set_period_lock`.
    pub fn set_period_lock(&mut self, org: &Id, date: Option<NaiveDate>) -> Result<()> {
        self.tx.set_period_lock(org, date)
    }

    /// `WriteCtx::repost_range`.
    pub fn repost_range(
        &mut self,
        org: &Id,
        from: NaiveDate,
        to: NaiveDate,
    ) -> Result<crate::RepostResult> {
        self.tx.repost_range(org, from, to)
    }

    /// `WriteCtx::run_calculators`.
    pub fn run_calculators(&mut self) -> Result<()> {
        self.tx.run_calculators()
    }
}

/// Default "today" of the harness.
pub const TEST_TODAY: (i32, u32, u32) = (2026, 3, 15);

/// The most memory the process took over what it held before `work`, in bytes, and the result of
/// `work`: a test of a reader of files keeps a small hostile file from taking gigabytes. The kernel
/// counts the pages of the whole process, so a test whose neighbours take much memory measures in a
/// process of its own ([`in_own_process`]). `None` where the kernel does not say
/// (outside Linux).
pub fn peak_memory_of<T>(work: impl FnOnce() -> T) -> (T, Option<u64>) {
    let status = |key: &str| -> Option<u64> {
        let text = std::fs::read_to_string("/proc/self/status").ok()?;
        let line = text.lines().find_map(|l| l.strip_prefix(key))?;
        let kib: u64 = line.trim().strip_suffix("kB")?.trim().parse().ok()?;
        Some(kib * 1024)
    };
    // `5` resets the peak of the process to what it holds now (proc(5), `clear_refs`).
    let reset = std::fs::write("/proc/self/clear_refs", "5").is_ok();
    let before = status("VmRSS:").filter(|_| reset);
    let out = work();
    let peak = before
        .zip(status("VmHWM:"))
        .map(|(before, peak)| peak.saturating_sub(before));
    (out, peak)
}

/// Runs `work` of the test `name` of the module `module` (`module_path!()`) in a process of its own:
/// the test binary starts itself with this one test, and the outcome of that process is the outcome
/// of the test. What a test measures of its process is then its own work alone, under
/// `cargo test` as under nextest.
#[track_caller]
pub fn in_own_process(module: &str, name: &str, work: impl FnOnce()) {
    const CHILD: &str = "TEST_IN_OWN_PROCESS";
    // libtest names a test without the crate.
    let (_, path) = module
        .split_once("::")
        .expect("a test stands in a module of its crate");
    let test = format!("{path}::{name}");
    if std::env::var(CHILD).is_ok_and(|v| v == test) {
        return work();
    }
    let out = Command::new(std::env::current_exe().expect("the test binary"))
        .args([test.as_str(), "--exact", "--nocapture", "--test-threads=1"])
        .env(CHILD, &test)
        .output()
        .expect("the test binary starts");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    // A name that matches no test would pass without running anything.
    assert!(
        out.status.success() && stdout.contains("1 passed"),
        "{test} in its own process:\n{stdout}\n{stderr}"
    );
}

/// Date helper: `date("2026-03-15")`. Panics on malformed input (tests only).
pub fn date(s: &str) -> NaiveDate {
    kernel::parse_date(s).unwrap_or_else(|e| panic!("{e}"))
}

/// Amount helper: `amount("10.50")`.
pub fn amount(s: &str) -> Amount {
    s.parse().unwrap_or_else(|e| panic!("{e}"))
}

/// JSON-RPC error as seen by the client.
#[derive(Debug, Clone, PartialEq)]
pub struct RpcError {
    pub code: i64,
    pub message: String,
    pub data: Value,
}

impl From<Error> for RpcError {
    fn from(e: Error) -> Self {
        RpcError {
            code: e.code(),
            message: e.to_string(),
            data: e.data(),
        }
    }
}

/// Builder of a [`TestApp`].
pub struct TestAppBuilder {
    builder: AppBuilder,
    today: NaiveDate,
}

/// The module for test registrations (`test`): [`TestAppBuilder::configure`] and
/// [`TestAppBuilder::configure_core`] register under it, as one module however many times they are
/// called. Its manifest is marked `of_tests` (`Manifest::of_tests`), so the codes of the objects
/// that a test registers need no prefix (D03), and the obligations of an application module do not
/// apply to them (a print form, the marker, a menu place for every type: D13 of
/// `platform::declare`), because a test type stands in for a type of some module to exercise the
/// core.
const TEST_MODULE: &str = "test";

/// The kinds of objects that the test registrations write to the change log and the change feed
/// ([`crate::WriteCtx::notify`]); the manifest of the `test` module declares them
/// ([`crate::Manifest::audit_entities`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, crate::CodeEnum)]
pub enum TestEntity {
    #[value(code = "TEST", label = "Тестовий об'єкт")]
    Test,
}
crate::audit_entities!(TestEntity);

/// The module `test`, registered by the first [`TestAppBuilder::configure`] or
/// [`TestAppBuilder::configure_core`]. `F` is the type of that closure: the test registrations
/// belong to the test crate (the closure's crate), so its marker types (`engine::typed::Kind`) are
/// its own.
struct ConfigModule<F>(std::marker::PhantomData<F>);

impl<F> Module for ConfigModule<F> {
    fn manifest(&self) -> crate::platform::manifest::Manifest {
        let mut manifest =
            crate::platform::manifest::Manifest::new(TEST_MODULE, "Тестові реєстрації")
                .applies_to_all("тестова реєстрація")
                .version("0.1.0")
                .audit_entities::<TestEntity>();
        manifest.of_tests = true;
        manifest
    }
    fn register(&self, _m: &mut ModuleBuilder<'_>) {}
    fn type_path(&self) -> &'static str {
        std::any::type_name::<F>()
    }
}

/// Test registrations as the `test` module for the composition root's own builder
/// (`server::app_builder().module(test_module(|m| { m.document(X); }))`), with the module verbs
/// that [`TestAppBuilder::configure`] provides.
pub fn test_module<F: Fn(&mut ModuleBuilder<'_>)>(f: F) -> impl Module {
    struct TestModule<F>(F);
    impl<F: Fn(&mut ModuleBuilder<'_>)> Module for TestModule<F> {
        fn manifest(&self) -> crate::platform::manifest::Manifest {
            let mut manifest =
                crate::platform::manifest::Manifest::new(TEST_MODULE, "Тестові реєстрації")
                    .applies_to_all("тестова реєстрація")
                    .version("0.1.0")
                    .audit_entities::<TestEntity>();
            manifest.of_tests = true;
            manifest
        }
        fn register(&self, m: &mut ModuleBuilder<'_>) {
            (self.0)(m)
        }
        fn type_path(&self) -> &'static str {
            std::any::type_name::<F>()
        }
    }
    TestModule(f)
}

/// A test role set (`access::RoleSets`, the open version). An application with it seeds every role
/// that the core and the modules declare and gives a user any role of the database, as the
/// Enterprise build does with its roles module, but without writing roles, which that module does.
/// The tests of the seed, of a narrow role and of the permission views add it; the open program has
/// none.
pub struct RoleSetFixture;

impl Module for RoleSetFixture {
    fn manifest(&self) -> crate::platform::manifest::Manifest {
        let mut manifest =
            crate::platform::manifest::Manifest::new("role_set_fixture", "Набір ролей (тести)")
                .applies_to_all("тестова реєстрація")
                .version("0.1.0");
        manifest.of_tests = true;
        manifest
    }
    fn register(&self, m: &mut ModuleBuilder<'_>) {
        m.contribute::<crate::platform::access::RoleSets>(crate::platform::access::RoleSet::new(
            "Набір ролей тестів",
        ));
    }
}

/// The role set plus role writes, for tests of the open program that need their own narrow role,
/// like one that an Enterprise database would have (the open program cannot write roles). Two
/// methods over the role domain, shaped like the Enterprise methods: `role_fixture.save {role:
/// {id?, version?, code, name, description?, includes?, grants?, startSection?}}` (like
/// `access.role.save`) and `role_fixture.copy {code, newCode?, newName?}` (like
/// `access.role.copy`). The Enterprise methods and their tests belong to its roles module; a server
/// test adds this module to its composition
/// (`Composition::of(&edition_community::EDITION).with_module("engine", &RoleFixture)`).
pub struct RoleFixture;

impl Module for RoleFixture {
    fn manifest(&self) -> crate::platform::manifest::Manifest {
        let mut manifest =
            crate::platform::manifest::Manifest::new("role_fixture", "Ролі бази (тести)")
                .applies_to_all("тестова реєстрація")
                .version("0.1.0");
        manifest.of_tests = true;
        manifest
    }
    fn register(&self, m: &mut ModuleBuilder<'_>) {
        m.contribute::<crate::platform::access::RoleSets>(crate::platform::access::RoleSet::new(
            "Набір ролей тестів",
        ));
        m.usecase(role_fixture::Save).usecase(role_fixture::Copy);
    }
}

/// The methods of [`RoleFixture`].
mod role_fixture {
    use crate::ctx::WriteCtx;
    use crate::error::Result;
    use crate::platform::access::roles::RoleInput;
    use crate::usecase::{Access, Command, WriteEffect};
    use serde_json::Value;

    /// The answer: the card of the role written (`access.role.get`).
    fn view(done: &kernel::Id, ctx: &dyn crate::InteractiveReads) -> Result<Value> {
        let role = ctx.access_role_ref(Some(done), None)?;
        Ok(serde_json::to_value(ctx.access_role_view(&role)?)?)
    }

    const ACCESS: Access = Access::special(&crate::platform::access::ADMIN_USERS);

    crate::input! {
        #[derive(Debug)]
        pub struct SaveInput {
            role: ["required", {"nested_object": {
                id: "uuid",
                version: "integer",
                code: ["trim", "required", "string"],
                name: ["trim", "required", "string"],
                description: "string",
                includes: {"list_of": ["required", "string"]},
                grants: {"list_of": ["required", "string"]},
                startSection: ["trim", "string"],
            }}],
        }
    }

    pub struct Save;

    impl Command for Save {
        const EFFECT: WriteEffect = WriteEffect::Access;
        const NAME: &'static str = "role_fixture.save";
        const ACCESS: Access = ACCESS;
        const DESCRIPTION: &'static str = "Запис ролі бази (лише тести)";
        type Input = SaveInput;
        type Output = kernel::Id;

        fn respond(&self, done: &kernel::Id, ctx: &dyn crate::InteractiveReads) -> Result<Value> {
            view(done, ctx)
        }

        fn execute(&self, input: SaveInput, ctx: &mut WriteCtx<'_>) -> Result<kernel::Id> {
            let r = input.role;
            ctx.save_access_role(RoleInput {
                id: r.id.map(|i| i.into_inner()),
                version: r.version,
                code: r.code,
                name: r.name,
                // saturate: as in `access.role.save`, a missing description is empty
                description: r.description.unwrap_or_default(),
                // saturate: a missing list means none
                includes: r.includes.unwrap_or_default(),
                // saturate: a missing list means none
                grants: r.grants.unwrap_or_default(),
                start_section: r.start_section,
            })
            .map(|v| v.role.id)
        }
    }

    crate::input! {
        #[derive(Debug)]
        pub struct CopyInput {
            code: ["trim", "required", "string"],
            newCode: ["trim", "string"],
            newName: ["trim", "string"],
        }
    }

    pub struct Copy;

    impl Command for Copy {
        const EFFECT: WriteEffect = WriteEffect::Access;
        const NAME: &'static str = "role_fixture.copy";
        const ACCESS: Access = ACCESS;
        const DESCRIPTION: &'static str = "Копія ролі (лише тести)";
        type Input = CopyInput;
        type Output = kernel::Id;

        fn respond(&self, done: &kernel::Id, ctx: &dyn crate::InteractiveReads) -> Result<Value> {
            view(done, ctx)
        }

        fn execute(&self, input: CopyInput, ctx: &mut WriteCtx<'_>) -> Result<kernel::Id> {
            let source = ctx.access_role_ref(None, Some(&input.code))?;
            ctx.copy_access_role(
                &source,
                input.new_code.as_deref(),
                input.new_name.as_deref(),
            )
            .map(|v| v.role.id)
        }
    }
}

impl TestAppBuilder {
    /// A test application over an assembled builder (`server::app_builder()`, every module of the
    /// product), for the scans over every registered type; "today" is the default date.
    pub fn over(builder: AppBuilder) -> Self {
        let (y, m, d) = TEST_TODAY;
        Self {
            builder,
            today: NaiveDate::from_ymd_opt(y, m, d).expect("valid"),
        }
    }

    /// Adds the type rules for the scan of save errors ([`add_probe_rules`]): a recalculation rule
    /// for every document and a rule for each card of `catalog_types`.
    pub fn probe_rules(mut self, catalog_types: &[String]) -> Self {
        add_probe_rules(&mut self.builder, catalog_types);
        self
    }

    /// Adds a module (the engine module is always included first).
    pub fn module(mut self, module: impl Module) -> Self {
        self.builder.add_module(&module);
        self
    }

    /// Adds a crate of the platform level (`print::PrintModule`, `regforms::RegformsModule`,
    /// `report_builder::ReportBuilderModule`): its verbs and its registrations as the core.
    pub fn platform(mut self, module: impl PlatformModule) -> Self {
        self.builder.add_platform_module(&module);
        self
    }

    /// The build of the server (= `AppBuilder::server_build`).
    pub fn server_build(mut self, build: &str) -> Self {
        self.builder.server_build(build);
        self
    }

    /// Fixes "today" (default 2026-03-15).
    pub fn today(mut self, d: NaiveDate) -> Self {
        self.today = d;
        self
    }

    /// Test-only registrations by the verbs of a module (document types, registers,
    /// calculators, use cases, extensions, contributions …), registered as the module `test`.
    pub fn configure(mut self, f: impl Fn(&mut ModuleBuilder<'_>)) -> Self {
        let id = self.test_module(&f);
        let previous = std::mem::replace(&mut self.builder.current_module, TEST_MODULE.into());
        f(&mut ModuleBuilder::new(&mut self.builder, id));
        self.builder.current_module = previous;
        self
    }

    /// Test-only registrations of the core (raw RPC methods, extension points, `build` steps, print
    /// forms on any target …), also as the `test` module.
    pub fn configure_core(mut self, f: impl Fn(&mut CoreBuilder<'_>)) -> Self {
        self.test_module(&f);
        let previous = std::mem::replace(&mut self.builder.current_module, TEST_MODULE.into());
        f(&mut self.builder.core());
        self.builder.current_module = previous;
        self
    }

    /// The identity of the module `test`, registered on first use with the crate of `F`.
    fn test_module<F>(&mut self, _f: &F) -> crate::platform::manifest::ModuleId {
        if !self.builder.modules.iter().any(|m| m.code == TEST_MODULE) {
            self.builder
                .add_module(&ConfigModule::<F>(std::marker::PhantomData));
        }
        self.builder.current_id_of(TEST_MODULE)
    }

    /// The application that `build` returns, without opening a database, for tests of the `build`
    /// checks (`.try_build().err()`).
    pub fn try_build(self) -> Result<App> {
        self.builder.today(self.today).db_path(":memory:").build()
    }

    /// The text of the `build` error; panics if the application builds.
    pub fn build_error(self) -> String {
        match self.try_build() {
            Ok(_) => panic!("the application must not build"),
            Err(e) => e.to_string(),
        }
    }

    pub fn build(self) -> TestApp {
        let app = self
            .try_build()
            .unwrap_or_else(|e| panic!("cannot build test app: {e}"));
        let conn = app
            .open_in_memory()
            .unwrap_or_else(|e| panic!("cannot init database: {e}"));
        TestApp {
            app: Arc::new(app),
            conn,
            changes: Vec::new(),
            seq: 0,
            register_subconto: std::collections::HashMap::new(),
        }
    }
}

/// In-memory application for tests.
pub struct TestApp {
    pub app: Arc<App>,
    pub conn: Connection,
    /// Changes committed by RPC calls (what the change feed gives the clients).
    pub changes: Vec<Change>,
    seq: u64,
    /// Catalog items that [`TestApp::manual`] puts into the register subconto left blank in a row:
    /// `(org, kind, currency) → id`.
    register_subconto: std::collections::HashMap<(Id, &'static str, String), Id>,
}

impl Default for TestApp {
    fn default() -> Self {
        Self::new()
    }
}

impl TestApp {
    /// Engine only.
    pub fn new() -> Self {
        Self::builder().build()
    }

    /// Builder with the engine module already registered.
    pub fn builder() -> TestAppBuilder {
        let (y, m, d) = TEST_TODAY;
        TestAppBuilder {
            builder: AppBuilder::new().platform(EngineModule),
            today: NaiveDate::from_ymd_opt(y, m, d).expect("valid"),
        }
    }

    /// Calls an RPC method through the dispatcher (own transaction).
    pub fn call(&mut self, method: &str, params: Value) -> std::result::Result<Value, RpcError> {
        match self.app.call(&mut self.conn, method, params) {
            Ok((v, mut ch)) => {
                self.changes.append(&mut ch);
                Ok(v)
            }
            Err(e) => Err(e.into()),
        }
    }

    /// Calls an RPC method on behalf of `actor` (a user of the database).
    pub fn call_as(
        &mut self,
        actor: &crate::ctx::Actor,
        method: &str,
        params: Value,
    ) -> std::result::Result<Value, RpcError> {
        match self.app.call_as(&mut self.conn, actor, method, params) {
            Ok((v, mut ch)) => {
                self.changes.append(&mut ch);
                Ok(v)
            }
            Err(e) => Err(e.into()),
        }
    }

    /// Creates a user with all rights (`user.create` from «Система») and returns their actor: the
    /// first user of a database is «Адміністратор» automatically, the others are given that role if
    /// the database has it.
    #[track_caller]
    pub fn user(&mut self, name: &str) -> crate::ctx::Actor {
        use crate::platform::access::store;
        let mut params = serde_json::json!({"name": name, "password": "пароль-тесту"});
        let first = crate::ReadCtx::new(&self.app, &self.conn)
            .needs_first_user()
            .expect("the people of the base");
        if !first {
            let administrator = store::everything_role(&self.app.access_catalog()).filter(|code| {
                store::live_role_id(&self.conn, code)
                    .expect("roles")
                    .is_some()
            });
            params["roles"] = serde_json::json!(administrator.as_slice());
        }
        let u = self.ok("user.create", params);
        let id = Id::parse(u["id"].as_str().expect("id")).expect("uuid");
        // saturate: a fixture user without a name gets the given one
        crate::ctx::Actor::user(id, u["name"].as_str().unwrap_or(name))
    }

    /// Calls a method and panics with the error message on failure.
    #[track_caller]
    pub fn ok(&mut self, method: &str, params: Value) -> Value {
        match self.call(method, params.clone()) {
            Ok(v) => v,
            Err(e) => panic!(
                "{method}({params}) failed: [{}] {} {}",
                e.code, e.message, e.data
            ),
        }
    }

    /// Runs `closing.month.close` with `params`, which must succeed, and adds the month's steps
    /// read afterwards (`steps` of `closing.month.get`, with their entries and diagnostics): the
    /// command returns only the month, and the closing screen reads its steps after it.
    #[track_caller]
    pub fn close_month(&mut self, params: Value) -> Value {
        let mut r = self.ok("closing.month.close", params.clone());
        r["steps"] = self.month_steps(&params["org"], &params["period"]);
        r
    }

    /// `closing.year.close` with `params` that must answer, with the steps of each month it
    /// closed and, as `steps`, of the last one (December when none) read after it
    /// (`closing.month.get`).
    #[track_caller]
    pub fn close_year(&mut self, params: Value) -> Value {
        let mut r = self.ok("closing.year.close", params.clone());
        let org = params["org"].clone();
        let mut last = Value::String(format!("{}-12", params["year"]));
        let count = match r["months"].as_array() {
            Some(months) => months.len(),
            None => panic!("closing.year.close answered without months: {r:#}"),
        };
        for i in 0..count {
            let period = r["months"][i]["period"].clone();
            r["months"][i]["steps"] = self.month_steps(&org, &period);
            last = period;
        }
        r["steps"] = self.month_steps(&org, &last);
        r
    }

    /// The steps of a month (`closing.month.get`).
    #[track_caller]
    fn month_steps(&mut self, org: &Value, period: &Value) -> Value {
        #[derive(serde::Serialize)]
        struct MonthOf<'a> {
            org: &'a Value,
            period: &'a Value,
        }
        let params = serde_json::to_value(MonthOf { org, period }).expect("params");
        self.ok("closing.month.get", params)["steps"].clone()
    }

    /// Calls a method that must fail; returns the error.
    #[track_caller]
    pub fn err(&mut self, method: &str, params: Value) -> RpcError {
        match self.call(method, params.clone()) {
            Ok(v) => panic!("{method}({params}) unexpectedly succeeded: {v}"),
            Err(e) => e,
        }
    }

    /// Sends a raw JSON-RPC message (single or batch) and returns the raw response.
    pub fn raw(&mut self, message: &str) -> Option<Value> {
        let out = self.app.handle_message(&mut self.conn, message);
        self.changes.extend(out.changes);
        out.response
    }

    /// Runs read-only code against the database.
    pub fn read<R>(&self, f: impl FnOnce(&ReadCtx<'_>) -> Result<R>) -> R {
        // One snapshot of the read, as the server reads a message (`ReadSnapshot`).
        let _snapshot = crate::platform::ledger::saldo::ReadSnapshot::begin(&self.conn)
            .unwrap_or_else(|e| panic!("read snapshot: {e}"));
        // The test plays the composition root, so its code may call methods.
        let ctx = ReadCtx::new(&self.app, &self.conn)
            .within(crate::platform::api::access::key::test_root());
        f(&ctx).unwrap_or_else(|e| panic!("read failed: {e}"))
    }

    /// Runs code in a committed transaction (rolled back on error); returns the result.
    pub fn try_write<R>(&mut self, f: impl FnOnce(&mut WriteCtx<'_>) -> Result<R>) -> Result<R> {
        // A transaction of the connection that ended without a seal left no buffer of the folds.
        crate::platform::ledger::folds::forget(&self.conn);
        let tx = self.conn.transaction()?;
        let r = {
            let mut ctx = WriteCtx::new(&self.app, &tx)
                .within(crate::platform::api::access::key::test_root());
            let r = f(&mut ctx)
                .and_then(|v| ctx.run_calculators().map(|_| v))
                .and_then(|v| ctx.check_invariants().map(|_| v))
                .and_then(|v| ctx.check_change_entities().map(|_| v))
                .and_then(|v| ctx.finish_audit().map(|_| v));
            if r.is_ok() {
                self.changes.extend(ctx.take_changes());
            }
            r
        };
        match r {
            Ok(v) => {
                tx.commit()?;
                Ok(v)
            }
            Err(e) => {
                tx.rollback()?;
                Err(e)
            }
        }
    }

    /// Like [`try_write`](Self::try_write) but panics on error.
    pub fn write<R>(&mut self, f: impl FnOnce(&mut WriteCtx<'_>) -> Result<R>) -> R {
        self.try_write(f)
            .unwrap_or_else(|e| panic!("write failed: {e}"))
    }

    fn next_seq(&mut self) -> u64 {
        self.seq += 1;
        self.seq
    }

    /// Saves a catalog item through RPC; returns its id.
    #[track_caller]
    pub fn catalog(&mut self, catalog_type: &str, name: &str, data: Value) -> Id {
        let v = self.ok(
            "catalog.save",
            json!({"type": catalog_type, "item": {"name": name, "data": data}}),
        );
        v["id"]
            .as_str()
            // saturate(input): a value from a test fixture being loaded (written by its author): a
            // value that is not an id names no card, and the case that reads it fails on it
            .and_then(|s| Id::parse(s).ok())
            .expect("id in catalog.save result")
    }

    /// Creates an organization (VAT payer, general tax system) with a unique EDRPOU.
    pub fn org(&mut self, name: &str) -> Id {
        let n = self.next_seq();
        self.catalog(
            "organization",
            name,
            json!({"edrpou": format!("{:08}", 30_000_000 + n), "ipn": format!("{:012}", 300_000_000_000u64 + n),
                   "vatPayer": true, "taxSystem": "GENERAL"}),
        )
    }

    /// Creates a legal-entity counterparty with a unique EDRPOU.
    pub fn counterparty(&mut self, name: &str) -> Id {
        let n = self.next_seq();
        self.catalog(
            "counterparty",
            name,
            json!({"kind": "LEGAL", "edrpou": format!("{:08}", 40_000_000 + n)}),
        )
    }

    /// Creates a contract between an organization and a counterparty (`kind`: sale/purchase/other).
    pub fn contract(
        &mut self,
        org: Id,
        counterparty: crate::typed::Ref<crate::kinds::Counterparty>,
        kind: &str,
    ) -> Id {
        let n = self.next_seq();
        self.catalog(
            "contract",
            &format!("Договір №{n}"),
            json!({"org": org, "counterparty": counterparty.id(), "kind": kind, "number": n.to_string()}),
        )
    }

    /// Creates a goods item (VAT 20%, unit "шт").
    pub fn goods(&mut self, name: &str) -> Id {
        let unit = self.unit("pcs");
        self.catalog(
            "item",
            name,
            json!({"kind": "GOODS", "unit": unit, "vatRate": "20", "uktzed": "1701"}),
        )
    }

    /// Creates a service item (VAT 20%).
    pub fn service(&mut self, name: &str) -> Id {
        let unit = self.unit("service");
        self.catalog(
            "item",
            name,
            json!({"kind": "SERVICE", "unit": unit, "vatRate": "20", "uktzed": "62.01"}),
        )
    }

    /// Creates a wholesale warehouse.
    pub fn warehouse(&mut self, name: &str) -> Id {
        self.warehouse_of(name, crate::accounting::catalogs::WarehouseKind::Wholesale)
    }

    /// Creates a retail warehouse: the only kind on which the accounting policy may allow negative
    /// stock (`allowNegativeStock`, the scope of the register `stock`).
    pub fn retail_warehouse(&mut self, name: &str) -> Id {
        self.warehouse_of(name, crate::accounting::catalogs::WarehouseKind::Retail)
    }

    /// Creates a warehouse of the kind.
    fn warehouse_of(&mut self, name: &str, kind: crate::accounting::catalogs::WarehouseKind) -> Id {
        self.catalog("warehouse", name, json!({"kind": kind.code()}))
    }

    /// The organization's test hryvnia cash desk (`kind` = `cash_desk`) or bank account
    /// (`bank_account`) that [`TestApp::manual`] puts on a money account that has no subconto
    /// (created once). Fund it with [`TestApp::opening`] or on the «Грошові кошти» tab of an
    /// opening balance before a manual operation pays from it.
    pub fn test_holder(&mut self, org: Id, kind: &'static str) -> Id {
        self.generic_subconto(org, kind, "")
    }

    /// Creates a current bank account of an organization in `currency` (`UAH`, `USD`, …) with a
    /// unique test IBAN (the catalog of the core service «Гроші»); `extra` adds or overrides
    /// fields (`kind`, `account`, `overdraft`…).
    #[track_caller]
    pub fn bank_account(&mut self, org: Id, name: &str, currency: &str, extra: Value) -> Id {
        let n = self.next_seq();
        let currency = self.currency(currency);
        let mut data =
            json!({"org": org, "iban": test_iban(n), "kind": "CURRENT", "currency": currency});
        if let (Some(d), Some(e)) = (data.as_object_mut(), extra.as_object()) {
            for (k, v) in e {
                d.insert(k.clone(), v.clone());
            }
        }
        self.catalog("bank_account", name, data)
    }

    /// Creates a cash desk of an organization in `currency` (the catalog of the core service
    /// «Гроші»).
    #[track_caller]
    pub fn cash_desk(&mut self, org: Id, name: &str, currency: &str) -> Id {
        let currency = self.currency(currency);
        self.catalog("cash_desk", name, json!({"org": org, "currency": currency}))
    }

    /// Creates an organization's employee card (the core's base card `employee`, `engine::people`)
    /// with a unique valid test РНОКПП; `extra` adds or overrides fields (`position`, `division`,
    /// `hireDate`, `rnokpp`…; with mod-payroll, its fields too).
    #[track_caller]
    pub fn employee(&mut self, org: Id, name: &str, extra: Value) -> Id {
        let n = self.next_seq();
        let mut data = json!({"org": org, "rnokpp": test_rnokpp(n)});
        if let (Some(d), Some(e)) = (data.as_object_mut(), extra.as_object()) {
            for (k, v) in e {
                d.insert(k.clone(), v.clone());
            }
        }
        self.catalog(crate::accounting::people::EMPLOYEE, name, data)
    }

    /// Id of a seeded catalog item by code (currencies `UAH/USD/EUR`, units, taxes, …).
    #[track_caller]
    pub fn by_code(&self, catalog_type: &str, code: &str) -> Id {
        self.read(|ctx| ctx.require_catalog_by_code(catalog_type, code))
            .id
    }

    pub fn currency(&self, code: &str) -> Id {
        self.by_code("currency", code)
    }

    pub fn unit(&self, code: &str) -> Id {
        self.by_code("unit", code)
    }

    /// Builds a document JSON for `doc.save`.
    pub fn doc_json(
        &self,
        doc_type: &str,
        org: Id,
        date: &str,
        header: Value,
        tables: Value,
    ) -> Value {
        json!({"type": doc_type, "org": org, "date": date, "header": header, "tables": tables})
    }

    /// Saves (and optionally posts) a document; returns the stored document JSON.
    #[track_caller]
    pub fn save_doc(&mut self, mut doc: Value, post: bool) -> Value {
        // In manual operations of ledger tests, blank register subconto get test catalog items (see
        // `fill_register_subconto`).
        if doc["type"] == "manual_operation"
            // saturate(input): a value from a test fixture being loaded (written by its author): a
            // value that is not an id names no card, and the case that reads it fails on it
            && let Some(org) = doc["org"].as_str().and_then(|s| Id::parse(s).ok())
            && let Some(rows) = doc["tables"]["entries"].as_array().cloned()
        {
            let rows: Vec<Value> = rows
                .into_iter()
                .map(|mut r| {
                    self.fill_register_subconto(org, &mut r);
                    r
                })
                .collect();
            doc["tables"]["entries"] = json!(rows);
        }
        // In opening rows of such tests, the analytics that the law requires get a test item too.
        if doc["type"] == "opening_balance"
            // saturate(input): a value from a test fixture being loaded (written by its author): a
            // value that is not an id names no card, and the case that reads it fails on it
            && let Some(org) = doc["org"].as_str().and_then(|s| Id::parse(s).ok())
            && let Some(rows) = doc["tables"]["accounts"].as_array().cloned()
        {
            let chart = self.read(|c| c.chart());
            let rows: Vec<Value> = rows
                .into_iter()
                .map(|mut r| {
                    // saturate: a fixture row without an account is blank
                    let code = r["account"].as_str().unwrap_or_default().to_string();
                    if self.register_of(&code).is_none()
                        && let Some(acc) = chart.get(&code).cloned()
                    {
                        for kind in required_test_kinds(&chart, &code) {
                            let key = format!("sub{}", acc.subconto_index(kind).expect("kind") + 1);
                            if !r[&key].as_str().is_some_and(|s| !s.is_empty()) {
                                r[&key] = json!(self.generic_subconto(org, kind, ""));
                            }
                        }
                    }
                    r
                })
                .collect();
            doc["tables"]["accounts"] = json!(rows);
        }
        self.ok("doc.save", json!({"doc": doc, "post": post}))
    }

    /// Saves and posts a document built from parts; returns its id.
    #[track_caller]
    pub fn post_doc(
        &mut self,
        doc_type: &str,
        org: Id,
        date: &str,
        header: Value,
        tables: Value,
    ) -> Id {
        let doc = self.doc_json(doc_type, org, date, header, tables);
        let v = self.save_doc(doc, true);
        Id::parse(v["id"].as_str().expect("id")).expect("valid id")
    }

    /// Posts a `manual_operation` with entries `(dr, cr, amount)`.
    #[track_caller]
    pub fn manual(&mut self, org: Id, date: &str, entries: &[(&str, &str, &str)]) -> Id {
        // A debit of a stock account takes one unit of the test item, as the opening does
        // ([`TestApp::opening`]), because an amount without quantity on a key with no stock is
        // rejected.
        let rows: Vec<Value> = entries
            .iter()
            .map(|(dr, cr, a)| {
                let qty = matches!(self.register_of(dr), Some(RegisterSide::Stock)).then_some("1");
                json!({"dr": dr, "cr": cr, "amount": a, "qty": qty})
            })
            .collect();
        let mut doc = self.doc_json(
            "manual_operation",
            org,
            date,
            json!({}),
            json!({"entries": rows}),
        );
        doc["comment"] = json!("Тестова операція");
        let v = self.save_doc(doc, true);
        Id::parse(v["id"].as_str().expect("id")).expect("valid id")
    }

    /// An entry in a database written before the register rules: Дт `dr` [`dr_subs`] Кт 401
    /// `amount`, without the movement of the register that `dr` keeps. Current documents cannot
    /// create such a divergence (the integrity rules reject it), so the test posts a manual
    /// operation Дт 92 Кт 401, rewrites its debit side directly in SQLite and then rebuilds the
    /// derived data, as upgrading an old database does (the writer maintains the monthly totals:
    /// rewriting an entry alone would leave them on 92, and a read from the totals would miss the
    /// entry). The closing checks that must still find such entries in old databases use it.
    #[track_caller]
    pub fn legacy_entry(
        &mut self,
        org: Id,
        date: &str,
        dr: &str,
        dr_subs: [Option<Id>; 3],
        amount: &str,
    ) -> Id {
        let id = self.manual(org, date, &[("92", "401", amount)]);
        let [s1, s2, s3] = dr_subs.map(|s| s.map(|i| i.to_string()));
        let n = crate::platform::ledger::gl::rewrite_debit_for_tests(
            &self.conn,
            &id.to_string(),
            dr,
            [s1, s2, s3],
        )
        .expect("rewrite the entry");
        assert_eq!(n, 1, "one entry of the manual operation");
        crate::platform::storage::tiers::rebuild_all(&self.app, &mut self.conn)
            .expect("rebuild the derived data");
        id
    }

    /// Posts an `opening_balance` with account rows `(account, dr, cr)`. Debit rows on money
    /// accounts (30x / 31x) and rows on settlement accounts go to the «Грошові кошти» and
    /// «Розрахунки з контрагентами» tabs with the holders and parties [`TestApp::manual`] uses,
    /// so the registers that manual operations move start from the same balances.
    #[track_caller]
    pub fn opening(&mut self, org: Id, date: &str, rows: &[(&str, &str, &str)]) -> Id {
        let (mut accounts, mut cash, mut settlements) = (Vec::new(), Vec::new(), Vec::new());
        for (a, dr, cr) in rows {
            // saturate: a fixture amount that does not parse is zero
            let amount = |s: &str| s.trim().parse::<Amount>().unwrap_or(Amount::ZERO);
            let (d, c) = (amount(dr), amount(cr));
            match self.register_of(a) {
                Some(RegisterSide::Customer) | Some(RegisterSide::Supplier) => {
                    let customer = matches!(self.register_of(a), Some(RegisterSide::Customer));
                    let net = if customer { d - c } else { c - d };
                    let cp = self.generic_subconto(org, "counterparty", "");
                    let contract = self.generic_subconto(org, "contract", "");
                    settlements.push(json!({"counterparty": cp, "contract": contract,
                        "side": if customer { "CUSTOMER" } else { "SUPPLIER" },
                        "amount": net, "account": a}));
                }
                Some(RegisterSide::Money(kind)) if c.is_zero() && !self.is_currency_account(a) => {
                    let holder = self.generic_subconto(org, kind, "");
                    let (k, field) = if kind == "cash_desk" {
                        ("CASH", "cashDesk")
                    } else {
                        ("BANK", "bankAccount")
                    };
                    cash.push(json!({"kind": k, field: holder, "amount": d, "account": a}));
                }
                Some(RegisterSide::Stock) if c.is_zero() => {
                    // One unit of a test item at a test warehouse: the opening of a stock account
                    // names the item, the warehouse and the quantity.
                    let chart = self.read(|ctx| ctx.chart());
                    let acc = chart.get(a).expect("mirrored account").clone();
                    let mut row = json!({"account": a, "dr": dr, "cr": cr, "qty": "1"});
                    for kind in ["item", "warehouse"] {
                        let pos = acc.subconto_index(kind).expect("stock kind");
                        row[format!("sub{}", pos + 1)] =
                            json!(self.generic_subconto(org, kind, ""));
                    }
                    accounts.push(row);
                }
                Some(RegisterSide::Accountable) => {
                    let e = self.generic_subconto(org, "employee", "");
                    accounts.push(json!({"account": a, "dr": dr, "cr": cr, "sub1": e}));
                }
                _ => accounts.push(json!({"account": a, "dr": dr, "cr": cr})),
            }
        }
        self.post_doc(
            "opening_balance",
            org,
            date,
            json!({}),
            json!({"accounts": accounts, "cash": cash, "settlements": settlements}),
        )
    }

    /// The register that keeps an account's analytics, by the rules of the manual operation:
    /// settlement accounts 361/362/681 and 631/632/371, money accounts 30 / 31 when the holder
    /// catalogs are registered, and class 2 stock accounts kept per item and warehouse, except 282.
    fn register_of(&self, code: &str) -> Option<RegisterSide> {
        let accounts = self.read(crate::register_side::RegisterAccounts::of_chart);
        RegisterSide::of_account(&accounts, code)
    }

    fn is_currency_account(&self, code: &str) -> bool {
        self.read(|c| c.chart())
            .get(code)
            .is_some_and(|a| a.currency)
    }

    /// Fills with test catalog items of the organization the blank subconto that a register side of
    /// a manual entry needs (counterparty and contract, cash desk or bank account, item and
    /// warehouse of a stock debit) and the analytics that the law requires for the account
    /// (`engine.entry_required_subconto`: a counterparty on 36 / 37 / 63 / 68, an employee on 66 /
    /// 372). Tests about the ledger then keep their entries as they are, and the registers stay
    /// equal to the ledger.
    fn fill_register_subconto(&mut self, org: Id, row: &mut Value) {
        let chart = self.read(|c| c.chart());
        for (side, prefix) in [("dr", "drSub"), ("cr", "crSub")] {
            // saturate: a fixture row without this side is blank
            let code = row[side].as_str().unwrap_or_default().to_string();
            let register = self.register_of(&code);
            let mut kinds: Vec<&'static str> = match register {
                Some(RegisterSide::Customer) | Some(RegisterSide::Supplier) => {
                    vec!["counterparty", "contract"]
                }
                Some(RegisterSide::Money("cash_desk")) => vec!["cash_desk"],
                Some(RegisterSide::Money(_)) => vec!["bank_account"],
                Some(RegisterSide::Stock) if side == "dr" => vec!["item", "warehouse"],
                Some(RegisterSide::Accountable) => vec!["employee"],
                _ => Vec::new(),
            };
            // The stock accounts get theirs only on a debit (a credit is refused anyway), the money
            // accounts only with the catalogs of the holders.
            if register.is_none() {
                for k in required_test_kinds(&chart, &code) {
                    if !kinds.contains(&k) {
                        kinds.push(k);
                    }
                }
            }
            let currency = if chart.get(&code).is_some_and(|a| a.currency) {
                "USD"
            } else {
                ""
            };
            for kind in kinds {
                let Some(pos) = chart.get(&code).and_then(|a| a.subconto_index(kind)) else {
                    continue;
                };
                let key = format!("{prefix}{}", pos + 1);
                if row[&key].as_str().is_some_and(|s| !s.is_empty()) {
                    continue;
                }
                // A contract of the counterparty the row already names.
                let counterparty = chart
                    .get(&code)
                    .and_then(|a| a.subconto_index("counterparty"))
                    .and_then(|p| row[format!("{prefix}{}", p + 1)].as_str())
                    // saturate(input): a value from a test fixture being loaded (written by its
                    // author): a value that is not an id names no card, and the case that reads it
                    // fails on it
                    .and_then(|s| Id::parse(s).ok());
                let id = match (kind, counterparty) {
                    ("contract", Some(cp)) => self.contract_of(org, crate::typed::Ref::new(cp)),
                    _ => self.generic_subconto(org, kind, currency),
                };
                row[&key] = json!(id);
            }
        }
    }

    /// A test contract of the organization with a counterparty (created once): the contract
    /// [`TestApp::save_doc`] puts into a manual entry that names only the counterparty.
    pub fn contract_of(
        &mut self,
        org: Id,
        counterparty: crate::typed::Ref<crate::kinds::Counterparty>,
    ) -> Id {
        let key = (org, "contract", counterparty.to_string());
        if let Some(id) = self.register_subconto.get(&key) {
            return *id;
        }
        let id = self.contract(org, counterparty, "OTHER");
        self.register_subconto.insert(key, id);
        id
    }

    /// A test catalog item of `kind` for an organization (created once).
    fn generic_subconto(&mut self, org: Id, kind: &'static str, currency: &str) -> Id {
        if let Some(id) = self
            .register_subconto
            .get(&(org, kind, currency.to_string()))
        {
            return *id;
        }
        let currency_id = (!currency.is_empty())
            .then(|| self.read(|c| c.catalog_by_code("currency", currency)))
            .flatten()
            .map(|i| i.id);
        let id = match kind {
            "counterparty" => self.counterparty("ТОВ «Тестовий контрагент»"),
            "contract" => {
                let cp = self.generic_subconto(org, "counterparty", "");
                self.contract(org, crate::typed::Ref::new(cp), "OTHER")
            }
            "cash_desk" => self.catalog(
                "cash_desk",
                "Тестова каса",
                json!({"org": org, "currency": currency_id}),
            ),
            "bank_account" => {
                let n = self.next_seq();
                self.catalog(
                    "bank_account",
                    "Тестовий рахунок",
                    json!({"org": org, "iban": test_iban(n), "kind": "CURRENT", "currency": currency_id}),
                )
            }
            "warehouse" => {
                self.catalog("warehouse", "Тестовий склад", json!({"kind": "WHOLESALE"}))
            }
            // An accountable person whose employment the test does not track (no hire date, so no
            // payroll is expected for them).
            "employee" => self.employee(org, "Тестова підзвітна особа", json!({})),
            _ => self.catalog("item", "Тестовий товар", json!({"kind": "GOODS"})),
        };
        self.register_subconto
            .insert((org, kind, currency.to_string()), id);
        id
    }

    /// GL entries of a document.
    pub fn entries(&self, doc: Id) -> Vec<StoredGlEntry> {
        self.read(|ctx| ctx.recorder_entries(&doc))
    }

    /// `(dr, cr, amount)` of a document's entries, in line order.
    pub fn entry_triples(&self, doc: Id) -> Vec<(String, String, Amount)> {
        self.entries(doc)
            .into_iter()
            .map(|e| (e.entry.dr.into(), e.entry.cr.into(), e.entry.amount))
            .collect()
    }

    /// Net balance (debit − credit) of an account subtree at the end of a date.
    pub fn net(&self, org: Id, account: &str, on: &str) -> Amount {
        let d = date(on);
        self.read(|ctx| {
            ctx.account_net(
                &org,
                &AccountQuery::new(account),
                MomentBound::end_of_day(d),
            )
        })
    }

    /// Runs a report through RPC.
    #[track_caller]
    pub fn report(&mut self, code: &str, params: Value) -> ReportResult {
        let v = self.ok("report.run", json!({"code": code, "params": params}));
        serde_json::from_value(v).expect("report result")
    }

    /// Trial balance of an organization for a period.
    pub fn trial_balance(&mut self, org: Id, from: &str, to: &str) -> ReportResult {
        self.report("trial_balance", json!({"org": org, "from": from, "to": to}))
    }

    pub fn set_rate(&mut self, currency: &str, on: &str, rate: &str) {
        let r: Rate = rate.parse().expect("rate");
        self.ok(
            "rates.set",
            json!({"currency": currency, "date": on, "rate": r}),
        );
    }

    pub fn set_policy(&mut self, org: Id, valid_from: &str, policy: &AccountingPolicy) {
        self.ok(
            "policy.set",
            json!({"org": org, "validFrom": valid_from, "policy": policy}),
        );
    }

    pub fn set_lock(&mut self, org: Id, on: Option<&str>) {
        self.ok("period.lock.set", json!({"org": org, "date": on}));
    }

    /// Loads a stored document.
    pub fn doc(&self, id: Id) -> Document {
        self.read(|ctx| ctx.document(&id))
    }
}

type PostFn = dyn Fn(&PostingCtx<'_>, &Document) -> Result<MovementSet> + Send + Sync;
type ValidateFn = dyn Fn(&dyn PostingReads, &Document) -> Result<()> + Send + Sync;
type RecalcFn = dyn Fn(&dyn crate::InteractiveReads, &mut Document) -> Result<()> + Send + Sync;

/// A document type built from closures — handy for test-only document types.
///
/// ```
/// use engine::testing::{FnDocument, TestApp};
/// use engine::{DocumentTypeMeta, FieldMeta, GlEntry, MovementSet, Fields};
/// let mut t = TestApp::builder()
///     .configure(|m| {
///         m.document(FnDocument::new(
///             DocumentTypeMeta::new("test_doc", "Тест", "Тести", "test")
///                 .field(FieldMeta::amount("amount", "Сума").required()),
///             |_ctx, doc| {
///                 let mut set = MovementSet::new();
///                 set.entry(GlEntry::new("92", "631", doc.header.get_amount("amount")?));
///                 Ok(set)
///             },
///         ));
///     })
///     .build();
/// let org = t.org("ТОВ");
/// let id = t.post_doc("test_doc", org, "2026-03-01", serde_json::json!({"amount": "10"}), serde_json::json!({}));
/// assert_eq!(t.entry_triples(id).len(), 1);
/// ```
pub struct FnDocument {
    meta: DocumentTypeMeta,
    post: Box<PostFn>,
    validate: Option<Box<ValidateFn>>,
    recalc: Option<Box<RecalcFn>>,
    /// Judged by the rules of the books; a stub skips them only in the tests (`test-stubs`).
    checked: bool,
}

impl FnDocument {
    pub fn new(
        meta: DocumentTypeMeta,
        post: impl Fn(&PostingCtx<'_>, &Document) -> Result<MovementSet> + Send + Sync + 'static,
    ) -> Self {
        FnDocument {
            meta,
            post: Box::new(post),
            validate: None,
            recalc: None,
            checked: false,
        }
    }

    /// The rules of the books check this stub like a real document (by default a stub that
    /// imitates another module's document by its entries alone is skipped).
    pub fn checked(mut self) -> Self {
        self.checked = true;
        self
    }

    pub fn with_validate(
        mut self,
        f: impl Fn(&dyn PostingReads, &Document) -> Result<()> + Send + Sync + 'static,
    ) -> Self {
        self.validate = Some(Box::new(f));
        self
    }

    pub fn with_recalc(
        mut self,
        f: impl Fn(&dyn crate::InteractiveReads, &mut Document) -> Result<()> + Send + Sync + 'static,
    ) -> Self {
        self.recalc = Some(Box::new(f));
        self
    }
}

impl DocumentType for FnDocument {
    fn meta(&self) -> DocumentTypeMeta {
        self.meta.clone()
    }

    fn skips_invariants(&self) -> bool {
        !self.checked
    }

    /// The closure of [`FnDocument::with_recalc`].
    fn fill(&self, r: &dyn crate::InteractiveReads, doc: &mut Document) -> Result<()> {
        match &self.recalc {
            Some(f) => f(r, doc),
            None => Ok(()),
        }
    }

    /// Runs the closure of [`FnDocument::with_validate`] at [`Phase::Commit`]; there are no
    /// warnings and nothing to withdraw. The closure reads as a posting does, so it serves as the
    /// check of the save (`check_books`).
    fn check_books(
        &self,
        r: &dyn PostingReads,
        doc: &Document,
        phase: Phase,
        _out: &mut DocChecks,
    ) -> Result<()> {
        match phase {
            Phase::Commit => {}
            Phase::Edit | Phase::Withdraw => return Ok(()),
        }
        match &self.validate {
            Some(f) => f(r, doc),
            None => Ok(()),
        }
    }

    fn post(&self, ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
        (self.post)(ctx, doc)
    }
}

/// The register a test account's analytics are kept in (see `TestApp::register_of`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RegisterSide {
    Customer,
    Supplier,
    /// The subconto kind of the holder (`cash_desk` / `bank_account`).
    Money(&'static str),
    Stock,
    /// 372 per employee (`accountable`).
    Accountable,
}

impl RegisterSide {
    /// The register side of `code` whose subconto a test fills; there is no money side without the
    /// holder catalogs (an engine-only application).
    fn of_account(accounts: &crate::register_side::RegisterAccounts, code: &str) -> Option<Self> {
        let side = Self::of(accounts.mirror(code)?)?;
        match side {
            RegisterSide::Money(_) if !accounts.keeps_money_holders() => None,
            other => Some(other),
        }
    }

    fn of(m: crate::register_side::MirrorSide) -> Option<Self> {
        Some(match m.register() {
            "settlements" if m.when("side") == Some("CUSTOMER") => RegisterSide::Customer,
            "settlements" => RegisterSide::Supplier,
            "cash" if m.when("kind") == Some("CASH") => RegisterSide::Money("cash_desk"),
            "cash" => RegisterSide::Money("bank_account"),
            "stock" => RegisterSide::Stock,
            "accountable" => RegisterSide::Accountable,
            _ => return None,
        })
    }
}

/// A test РНОКПП with a valid check digit (kernel::requisites), unique per `n`: `39` and the number
/// in 7 digits.
fn test_rnokpp(n: u64) -> String {
    let first = format!("39{:07}", n % 10_000_000);
    let d: Vec<i64> = first.bytes().map(|b| i64::from(b - b'0')).collect();
    let first9: [i64; 9] = [d[0], d[1], d[2], d[3], d[4], d[5], d[6], d[7], d[8]];
    format!("{first}{}", kernel::requisites::rnokpp_check_digit(&first9))
}

/// A fictional Ukrainian IBAN with a valid check sum (bank code 300001, account `n`).
fn test_iban(n: u64) -> String {
    let bban = format!("300001{:019}", 2_600_800_000_000_000_000u64 + n);
    // «UA00» moved to the end, letters as numbers (U = 30, A = 10), mod 97 digit by digit
    let digits = format!("{bban}301000");
    let rem = digits
        .bytes()
        .fold(0u64, |r, b| (r * 10 + u64::from(b - b'0')) % 97);
    format!("UA{:02}{bban}", 98 - rem)
}

/// For tests that drive a full application without [`TestApp`]. Fills the blank register subconto
/// of manual operation rows, as [`TestApp::save_doc`] does, with test catalog items of the
/// organization, found by name or created once: counterparty and contract (a contract of the
/// counterparty that the row names), cash desk or bank account, item and warehouse of a stock
/// debit.
pub fn fill_manual_rows(app: &App, conn: &mut Connection, org: Id, rows: &mut [Value]) {
    for row in rows.iter_mut() {
        fill_manual_row(app, conn, org, row);
    }
}

/// The analytics that the law requires for an account without a register, which a test fills with a
/// test item (`engine.entry_required_subconto`): a counterparty on 36 / 37 / 63 / 68, an employee
/// on 66 / 372. Stock accounts are excluded, because their side is a register side.
fn required_test_kinds(chart: &crate::accounts::Chart, code: &str) -> Vec<&'static str> {
    if crate::accounting::stock::register::is_stock_account(chart, code) {
        return Vec::new();
    }
    crate::accounting::invariants::required_kinds(chart, code)
        .into_iter()
        .filter(|k| matches!(*k, "counterparty" | "employee"))
        .collect()
}

fn fill_manual_row(app: &App, conn: &mut Connection, org: Id, row: &mut Value) {
    let accounts =
        crate::register_side::RegisterAccounts::of_chart(&ReadCtx::new(app, conn)).expect("chart");
    for (side, prefix) in [("dr", "drSub"), ("cr", "crSub")] {
        // saturate: a fixture row without this side is blank
        let code = row[side].as_str().unwrap_or_default().to_string();
        let Some(acc) = accounts.chart.get(&code).cloned() else {
            continue;
        };
        let register = RegisterSide::of_account(&accounts, &code);
        let mut kinds: Vec<&str> = match register {
            Some(RegisterSide::Customer | RegisterSide::Supplier) => {
                vec!["counterparty", "contract"]
            }
            Some(RegisterSide::Money(kind)) => {
                if kind == "cash_desk" {
                    vec!["cash_desk"]
                } else {
                    vec!["bank_account"]
                }
            }
            Some(RegisterSide::Stock) if side == "dr" => vec!["item", "warehouse"],
            Some(RegisterSide::Accountable) => vec!["employee"],
            _ => Vec::new(),
        };
        if register.is_none() {
            kinds.extend(required_test_kinds(&accounts.chart, &code));
        }
        let currency = acc.currency.then_some("USD");
        for kind in kinds {
            let Some(pos) = acc.subconto_index(kind) else {
                continue;
            };
            let key = format!("{prefix}{}", pos + 1);
            if row[&key].as_str().is_some_and(|s| !s.is_empty()) {
                continue;
            }
            let counterparty = acc
                .subconto_index("counterparty")
                .and_then(|p| row[format!("{prefix}{}", p + 1)].as_str())
                .map(str::to_string);
            let id = test_item(app, conn, org, kind, currency, counterparty.as_deref());
            row[&key] = json!(id);
        }
    }
}

/// A test catalog item of `kind` (found by name or created).
fn test_item(
    app: &App,
    conn: &mut Connection,
    org: Id,
    kind: &str,
    currency: Option<&str>,
    counterparty: Option<&str>,
) -> String {
    let (ty, scoped) = match kind {
        "contract" | "cash_desk" | "bank_account" | "employee" => (kind, true),
        other => (other, false),
    };
    let cp = match (kind, counterparty) {
        ("contract", Some(cp)) => cp.to_string(),
        ("contract", None) => test_item(app, conn, org, "counterparty", None, None),
        _ => String::new(),
    };
    let name = match kind {
        "counterparty" => "ТОВ «Тестовий контрагент»".to_string(),
        "contract" => format!("Тестовий договір {cp}"),
        // saturate: a holder of the fixture without a currency is in hryvnias
        "cash_desk" => format!("Тестова каса {}", currency.unwrap_or("UAH")),
        // saturate: a holder of the fixture without a currency is in hryvnias
        "bank_account" => format!("Тестовий рахунок {}", currency.unwrap_or("UAH")),
        "warehouse" => "Тестовий склад".to_string(),
        "employee" => "Тестова підзвітна особа".to_string(),
        _ => "Тестовий товар".to_string(),
    };
    let found = ReadCtx::new(app, conn)
        .catalog_items(ty, scoped.then_some(&org))
        .expect("catalog items")
        .into_iter()
        .find(|i| i.name == name);
    if let Some(item) = found {
        return item.id.to_string();
    }
    let currency_id = currency.and_then(|c| {
        ReadCtx::new(app, conn)
            .catalog_by_code("currency", c)
            // saturate: a fixture value that cannot be read counts as none
            .ok()
            .flatten()
            .map(|i| i.id)
    });
    let n = ReadCtx::new(app, conn)
        .catalog_items(ty, None)
        // saturate: a fixture without the list has none
        .map_or(0, |v| v.len() as u64);
    let data = match kind {
        "counterparty" => json!({"kind": "LEGAL"}),
        "contract" => json!({"org": org, "counterparty": cp, "kind": "OTHER"}),
        "cash_desk" => json!({"org": org, "currency": currency_id}),
        "bank_account" => {
            json!({"org": org, "iban": test_iban(900 + n), "kind": "CURRENT", "currency": currency_id})
        }
        "warehouse" => json!({"kind": "WHOLESALE"}),
        // No hire date, so no payroll is expected for them.
        "employee" => json!({"org": org, "rnokpp": test_rnokpp(800 + n)}),
        _ => json!({"kind": "GOODS"}),
    };
    let (v, _) = app
        .call(
            conn,
            "catalog.save",
            json!({"type": ty, "item": {"name": name, "data": data}}),
        )
        .unwrap_or_else(|e| panic!("catalog.save {ty}: {e}"));
    v["id"].as_str().expect("id").to_string()
}

/// For tests that drive a full application without [`TestApp`]: moves the «Залишки по рахунках»
/// rows on money accounts (debit of 30x / 31x in hryvnia) and on settlement accounts (361/362/681,
/// 631/632/371) to the «Грошові кошти» and «Розрахунки з контрагентами» tabs with the test holders
/// and contracts of [`fill_manual_rows`], so that the registers that manual operations update start
/// from the same balances as the ledger.
pub fn opening_register_tabs(app: &App, conn: &mut Connection, org: Id, tables: &mut Value) {
    let accounts =
        crate::register_side::RegisterAccounts::of_chart(&ReadCtx::new(app, conn)).expect("chart");
    let chart = accounts.chart.clone();
    // saturate: a fixture without the table has no rows
    let rows = tables["accounts"].as_array().cloned().unwrap_or_default();
    let (mut keep, mut cash, mut settlements) = (Vec::new(), Vec::new(), Vec::new());
    let amount = |v: &Value| {
        v.as_str()
            .map(str::to_string)
            .or_else(|| v.as_f64().map(|f| f.to_string()))
            // saturate: a fixture amount that does not parse is zero
            .and_then(|s| s.trim().parse::<Amount>().ok())
            // saturate: a fixture amount that does not parse is zero
            .unwrap_or(Amount::ZERO)
    };
    for row in rows {
        // saturate: a fixture row without an account is blank
        let code = row["account"].as_str().unwrap_or_default().to_string();
        let (dr, cr) = (amount(&row["dr"]), amount(&row["cr"]));
        let side = RegisterSide::of_account(&accounts, &code);
        let customer = side == Some(RegisterSide::Customer);
        if customer || side == Some(RegisterSide::Supplier) {
            let cp = match row["sub1"].as_str() {
                Some(s) if !s.is_empty() => s.to_string(),
                _ => test_item(app, conn, org, "counterparty", None, None),
            };
            let contract = match row["sub2"].as_str() {
                Some(s) if !s.is_empty() => s.to_string(),
                _ => test_item(app, conn, org, "contract", None, Some(&cp)),
            };
            let net = if customer { dr - cr } else { cr - dr };
            settlements.push(json!({"counterparty": cp, "contract": contract,
                "side": if customer { "CUSTOMER" } else { "SUPPLIER" }, "amount": net, "account": code}));
            continue;
        }
        let money = chart.get(&code).is_some_and(|a| !a.currency) && cr.is_zero();
        if money && side == Some(RegisterSide::Money("cash_desk")) {
            let h = test_item(app, conn, org, "cash_desk", None, None);
            cash.push(json!({"kind": "CASH", "cashDesk": h, "amount": dr, "account": code}));
        } else if money && side == Some(RegisterSide::Money("bank_account")) {
            let h = test_item(app, conn, org, "bank_account", None, None);
            cash.push(json!({"kind": "BANK", "bankAccount": h, "amount": dr, "account": code}));
        } else if side == Some(RegisterSide::Stock) && cr.is_zero() {
            // A sum-only stock balance: one unit of a test item at a test warehouse (the opening of
            // a stock account names the item, the warehouse and the quantity).
            let acc = chart.get(&code).expect("mirrored account");
            let mut row = row;
            for kind in ["item", "warehouse"] {
                let key = format!("sub{}", acc.subconto_index(kind).expect("stock kind") + 1);
                if !row[&key].as_str().is_some_and(|s| !s.is_empty()) {
                    row[&key] = json!(test_item(app, conn, org, kind, None, None));
                }
            }
            if row["qty"].is_null() {
                row["qty"] = json!("1");
            }
            keep.push(row);
        } else if side == Some(RegisterSide::Accountable)
            && !row["sub1"].as_str().is_some_and(|s| !s.is_empty())
        {
            let mut row = row;
            row["sub1"] = json!(test_item(app, conn, org, "employee", None, None));
            keep.push(row);
        } else {
            // The analytics that the law requires (`engine.entry_required_subconto`): a test
            // counterparty / employee in a blank position.
            let mut row = row;
            if side.is_none()
                && let Some(acc) = chart.get(&code).cloned()
            {
                for kind in required_test_kinds(&chart, &code) {
                    let key = format!(
                        "sub{}",
                        acc.subconto_index(kind).expect("required kind") + 1
                    );
                    if !row[&key].as_str().is_some_and(|s| !s.is_empty()) {
                        row[&key] = json!(test_item(app, conn, org, kind, None, None));
                    }
                }
            }
            keep.push(row);
        }
    }
    tables["accounts"] = json!(keep);
    tables["cash"] = json!(cash);
    tables["settlements"] = json!(settlements);
}

/// The message of the rules that [`TestAppBuilder::probe_rules`] registers: the error of a type
/// rule in the scan of save errors (all field errors together, code 1001).
pub const PROBE_RULE: &str = "Правило типу для перевірки: помилки полів разом";

/// The field the rules of [`TestAppBuilder::probe_rules`] name: `probeRule` of a document, `data.probeRule`
/// of a card.
pub const PROBE_RULE_FIELD: &str = "probeRule";

/// Registers on `app` a recalculation rule for every document (run after the type's own `fill`,
/// [`crate::document::RecalcPhase::After`]) that rejects a document whose comment is
/// [`PROBE_RULE`], and a rule for each card of `catalog_types` (`AppBuilder::catalog_validate`)
/// that rejects a card named [`PROBE_RULE`]. This is the type rule error that the scan of save
/// errors expects, for every registered type, along with the generic errors of the same save.
fn add_probe_rules(app: &mut AppBuilder, catalog_types: &[String]) {
    app.slot_mut::<crate::document::RecalcRules>()
        .0
        .push(Arc::new(|_, doc, phase| {
            if phase == crate::document::RecalcPhase::After && doc.comment == PROBE_RULE {
                return Err(Error::field(PROBE_RULE_FIELD, PROBE_RULE));
            }
            Ok(())
        }));
    for code in catalog_types {
        app.catalog_validate(code, |_, item| {
            if item.name == PROBE_RULE {
                return Err(Error::field(format!("data.{PROBE_RULE_FIELD}"), PROBE_RULE));
            }
            Ok(())
        });
    }
}
