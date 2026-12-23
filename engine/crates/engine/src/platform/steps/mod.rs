//! The machinery of long writes: a [`Job`] runs as steps, each in its own transaction.
//!
//! **The start** is the call of the job's method ([`StartOf`]), one short transaction. It validates
//! the input, checks the area (a running task over one of its months rejects the start with its own
//! text), reads the plan and writes the task row to `sys_core_jobs` (state `RUNNING`, the cursor of
//! the first step, the total, the area, who started it, the revision of the build and the release).
//! Its response is the ticket of the task (`{"$job": {...}}`, [`pending`]).
//!
//! **A step** is the core method `job.step {id}` ([`usecases`]), called as the user who started the
//! task. It goes through the whole path of a call: the transaction, the journal (every step is its
//! own operation with the task id in its params, so the task is one group there), the change feed
//! and the seal. Before the work of the step it checks again: the build (a task of an older build
//! is cancelled, because its input and cursor belong to another program), the user's right
//! (`ACCESS` of the method: a revoked role stops the task) and the conditions of the step
//! ([`Job::precheck`]: a back-dated document or a reopened month stops the task with the reason).
//! The cursor, the progress and the state are written **in the transaction of the step**, so after
//! a restart the task continues from the last step it committed. What a stopped task did stays:
//! every step leaves the database correct.
//!
//! **The area** ([`Scope`]) is reserved while the task runs: nobody but the task itself may close
//! or reopen its months or change the lock date of its organization; such a call is rejected with
//! the text of the task ([`guard_month`], [`guard_lock_date`]). The reservation ends with the
//! state: a stopped, cancelled or finished task holds nothing.
//!
//! **Who drives the steps.** In [`crate::App::call_as`] (the tests, the accounting scenarios, the
//! console) the engine itself runs the steps one after another on the same connection, each in its
//! own transaction, and the response is the result. On the server ([`crate::App::call_as_later`]
//! leaves the ticket) they run as a task of its queue (`server::jobs`, priority `UserOperation`),
//! one step per slice, so the database writer is free between steps and the other users of the
//! database can work.

pub mod computation;
pub mod usecases;

use std::cell::{Cell, RefCell};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use kernel::{Id, Period};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use serde_json::{Value, json};

use crate::app::App;
use crate::ctx::{Actor, Change, ReadCtx, WriteCtx};
use crate::error::{Error, Result};
use crate::platform::api::interactive::InteractiveReads;
use crate::platform::storage::tables::JobState;
use crate::platform::write_guard::platform_write;
use crate::usecase::{Access, Budget, Hold, InputCtx, Job, Next, Scope, StopReason, Validate};

pub use usecases::StartOf;

/// The step size of an application's tasks ([`crate::app::CoreBuilder::step_units`]).
#[cfg(any(test, feature = "test-stubs"))]
#[derive(Debug, Default)]
struct StepUnits(Option<u64>);

#[cfg(any(test, feature = "test-stubs"))]
impl crate::app::CoreBuilder<'_> {
    /// Makes every step of every task take `units` units of work whatever the time
    /// ([`Budget::fixed`]), so the steps, and what each of them writes, are the same on every run
    /// and machine. The tests need this (the SQL work of a seeding against its budget, a database
    /// seeded by steps against one seeded at once). Without it a step paces itself by the measured
    /// hold of the steps before it ([`Budget::paced`]). For tests only: it exists in the tests of
    /// this crate and with the feature `test-stubs`, which only `[dev-dependencies]` turn on
    /// (`cargo xtask check-deps`), so a production build has no fixed step.
    pub fn step_units(&mut self, units: u64) -> &mut Self {
        self.app().slot_mut::<StepUnits>().0 = Some(units);
        self
    }
}

#[cfg(any(test, feature = "test-stubs"))]
impl App {
    /// The fixed size of a task step ([`crate::app::CoreBuilder::step_units`]), or `None` if the
    /// steps are paced.
    pub fn step_units(&self) -> Option<u64> {
        self.slot::<StepUnits>().and_then(|s| s.0)
    }
}

/// The budget of the next step of task `id` of class `hold`: paced by the measured steps before it
/// ([`Budget::paced`]), or of a fixed size in a test application built with
/// [`crate::app::CoreBuilder::step_units`].
fn step_budget(app: &App, id: &Id, hold: Hold) -> Budget {
    #[cfg(any(test, feature = "test-stubs"))]
    if let Some(units) = app.step_units() {
        return Budget::fixed(hold, units);
    }
    #[cfg(not(any(test, feature = "test-stubs")))]
    let _ = app;
    Budget::paced(hold, pace::allowance(id), holds::slower())
}

/// The key under which the response of a method holds the ticket of a started task.
const PENDING: &str = "$job";

/// If the response is a ticket, the id of the task that the started call left for its caller to
/// drive ([`App::call_as`] runs it to the end; the server puts it on its queue).
pub fn pending(answer: &Value) -> Option<Id> {
    answer
        .get(PENDING)
        .and_then(|j| j.get("id"))
        .and_then(Value::as_str)
        // saturate: an answer that is not a ticket of a task has no task
        .and_then(|s| s.parse().ok())
}

/// A task as `sys_core_jobs` stores it.
#[derive(Debug, Clone)]
pub struct Row {
    pub id: Id,
    pub method: String,
    pub input: Value,
    /// Where the next step begins; for a finished task, its result.
    pub cursor: Value,
    pub done: u64,
    pub total: Option<u64>,
    pub state: JobState,
    pub reason: Option<String>,
    pub scope: Scope,
    pub started_by: Id,
    pub build_id: String,
    pub release: String,
    pub created_at: String,
    pub updated_at: String,
}

const COLUMNS: &str = "id, method, input, cursor, done, total, state, reason, scope, started_by, build_id, release, created_at, updated_at";

fn row_of(r: &rusqlite::Row<'_>) -> rusqlite::Result<RawRow> {
    Ok(RawRow {
        id: r.get(0)?,
        method: r.get(1)?,
        input: r.get(2)?,
        cursor: r.get(3)?,
        done: r.get(4)?,
        total: r.get(5)?,
        state: r.get(6)?,
        reason: r.get(7)?,
        scope: r.get(8)?,
        started_by: r.get(9)?,
        build_id: r.get(10)?,
        release: r.get(11)?,
        created_at: r.get(12)?,
        updated_at: r.get(13)?,
    })
}

struct RawRow {
    id: String,
    method: String,
    input: String,
    cursor: Option<String>,
    done: i64,
    total: Option<i64>,
    state: String,
    reason: Option<String>,
    scope: String,
    started_by: String,
    build_id: String,
    release: String,
    created_at: String,
    updated_at: String,
}

impl RawRow {
    fn parse(self) -> Result<Row> {
        let bad =
            |what: &str| Error::internal(format!("задача {}: некоректне поле {what}", self.id));
        Ok(Row {
            id: self.id.parse().map_err(|_| bad("id"))?,
            method: self.method.clone(),
            input: serde_json::from_str(&self.input).map_err(|_| bad("input"))?,
            cursor: match &self.cursor {
                Some(c) => serde_json::from_str(c).map_err(|_| bad("cursor"))?,
                None => Value::Null,
            },
            done: u64::try_from(self.done).map_err(|_| bad("done"))?,
            total: self
                .total
                .map(u64::try_from)
                .transpose()
                .map_err(|_| bad("total"))?,
            state: JobState::parse(&self.state).ok_or_else(|| bad("state"))?,
            reason: self.reason.clone(),
            scope: serde_json::from_str(&self.scope).map_err(|_| bad("scope"))?,
            started_by: self.started_by.parse().map_err(|_| bad("started_by"))?,
            build_id: self.build_id.clone(),
            release: self.release.clone(),
            created_at: self.created_at.clone(),
            updated_at: self.updated_at.clone(),
        })
    }
}

/// The task `id`, if the database has it.
pub fn load(conn: &Connection, id: &Id) -> Result<Option<Row>> {
    let raw = conn
        .prepare_cached(&format!(
            "SELECT {COLUMNS} FROM sys_core_jobs WHERE id = ?1"
        ))?
        .query_row([id.to_string()], row_of)
        .optional()?;
    raw.map(RawRow::parse).transpose()
}

/// The method whose work a call of `method` with `params` does: for `job.step {id}` the method of
/// the task (from its row), otherwise `method` itself. The dispatcher judges the call by it where
/// the method of the task matters: seeding the demo data writes nothing to the change feed
/// (`App::is_seeding_method`), and neither do its steps.
pub fn acting_method(conn: &Connection, method: &str, params: &Value) -> Result<String> {
    if method != usecases::STEP {
        return Ok(method.to_string());
    }
    let id = params
        .get("id")
        .and_then(Value::as_str)
        // saturate(input): the params of this call: without the id of a task the call is of the
        // method itself; `job.step` checks its params (1001)
        .and_then(|s| Id::parse(s).ok());
    let task = match id {
        Some(id) => conn
            .prepare_cached("SELECT method FROM sys_core_jobs WHERE id = ?1")?
            .query_row([id.to_string()], |r| r.get::<_, String>(0))
            .optional()?,
        None => None,
    };
    Ok(task.unwrap_or_else(|| method.to_string()))
}

/// The tasks in state `state`, the oldest first.
pub fn with_state(conn: &Connection, state: JobState) -> Result<Vec<Row>> {
    let mut stmt = conn.prepare_cached(&format!(
        "SELECT {COLUMNS} FROM sys_core_jobs WHERE state = ?1 ORDER BY created_at, id"
    ))?;
    let raws = stmt
        .query_map([state.code()], row_of)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    raws.into_iter().map(RawRow::parse).collect()
}

/// The last `limit` tasks of the database, newest first: those started by `by`, or everybody's
/// (`None`).
pub fn latest(conn: &Connection, limit: u32, by: Option<&Id>) -> Result<Vec<Row>> {
    let mut stmt = conn.prepare_cached(&format!(
        "SELECT {COLUMNS} FROM sys_core_jobs WHERE ?2 IS NULL OR started_by = ?2 \
         ORDER BY created_at DESC, id DESC LIMIT ?1"
    ))?;
    let raws = stmt
        .query_map(params![limit, by.map(Id::to_string)], row_of)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    raws.into_iter().map(RawRow::parse).collect()
}

/// Whether the caller with `access` sees and cancels the tasks of others: that takes the right to
/// administer this database (`special:admin_bases`; the system and `*` have it). Everybody else
/// sees and cancels only the tasks they started: the result of a task (the checks of a year, the
/// errors of a repost) is not shown to anyone without the right to its method. An agent acts as its
/// user with that user's access.
pub fn administers_tasks(access: &crate::platform::access::AccessView) -> bool {
    access.can(crate::platform::access::Perm::special(
        &crate::platform::access::ADMIN_BASES,
    ))
}

/// The ids of the unfinished tasks of a database (on opening the database, a hint in the server's
/// catalog is reconciled with them).
pub fn running_ids(conn: &Connection) -> Result<Vec<Id>> {
    Ok(with_state(conn, JobState::Running)?
        .into_iter()
        .map(|r| r.id)
        .collect())
}

fn now() -> String {
    crate::Stamp::now().to_string()
}

fn insert(conn: &Connection, row: &Row) -> Result<()> {
    let scope = serde_json::to_string(&row.scope)?;
    platform_write(|| {
        conn.execute(
            &format!(
                "INSERT INTO sys_core_jobs({COLUMNS}) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)"
            ),
            params![
                row.id.to_string(),
                row.method,
                row.input.to_string(),
                row.cursor.to_string(),
                // saturate: a count of steps never reaches i64::MAX
                i64::try_from(row.done).unwrap_or(i64::MAX),
                // saturate: a count of steps never reaches i64::MAX
                row.total.map(|t| i64::try_from(t).unwrap_or(i64::MAX)),
                row.state.code(),
                row.reason,
                scope,
                row.started_by.to_string(),
                row.build_id,
                row.release,
                row.created_at,
                row.updated_at,
            ],
        )
    })?;
    Ok(())
}

/// Writes the state of task `id` after a step, in the transaction of the step.
fn advance(
    conn: &Connection,
    id: &Id,
    cursor: &Value,
    done: u64,
    state: JobState,
    reason: Option<&str>,
) -> Result<()> {
    platform_write(|| {
        conn.execute(
            "UPDATE sys_core_jobs SET cursor = ?2, done = ?3, state = ?4, reason = ?5, updated_at = ?6 WHERE id = ?1",
            params![
                id.to_string(),
                cursor.to_string(),
                // saturate: a count of steps never reaches i64::MAX
                i64::try_from(done).unwrap_or(i64::MAX),
                state.code(),
                reason,
                now(),
            ],
        )
    })?;
    Ok(())
}

/// The end of task `id` without a step: `state` with `reason`, the cursor as it was.
fn end(conn: &Connection, id: &Id, state: JobState, reason: &str) -> Result<()> {
    pace::ended(id);
    platform_write(|| {
        conn.execute(
            "UPDATE sys_core_jobs SET state = ?2, reason = ?3, updated_at = ?4 WHERE id = ?1",
            params![id.to_string(), state.code(), reason, now()],
        )
    })?;
    Ok(())
}

/// Why a task of another build is cancelled.
pub const UPDATED: &str =
    "Скасовано: програму оновлено, поки задача виконувалась. Запустіть її ще раз";

thread_local! {
    /// The task whose step runs on this thread: its own area is not refused to it.
    static CURRENT: Cell<Option<Id>> = const { Cell::new(None) };
    /// The widest class of the methods the step running on this thread called
    /// ([`note_nested`]).
    static WIDEST: Cell<Option<Hold>> = const { Cell::new(None) };
    /// Whether the step running on this thread ran a part of a demo template ([`note_part`]). It is
    /// kept apart from [`WIDEST`] because a part is the step's own work, and a month closed inside
    /// the step is not.
    static PARTS: Cell<bool> = const { Cell::new(false) };
    /// The call running on this thread posted a document of a heavy type ([`note_heavy`]),
    /// outside a step of a task.
    static HEAVY_CALL: Cell<bool> = const { Cell::new(false) };
    /// The dearest unit of work of the step running on this thread ([`note_unit`]).
    static DEAREST: RefCell<Option<Unit>> = const { RefCell::new(None) };
    /// The steps driven on this thread ([`drive_step`]: the whole call of `job.step`) and the
    /// work of a task inside them ([`Job::step`]), for [`in_step_overhead`].
    static DRIVEN: Cell<u32> = const { Cell::new(0) };
    static WORKING: Cell<u32> = const { Cell::new(0) };
}

/// Whether this thread is running the overhead of a task step: inside a step it drives
/// ([`drive_step`]) but outside the work of the task ([`Job::step`]), that is the read and the
/// checks of the task, its row, the journal and the seal of the step, and the commit. The overhead
/// grows with the number of steps and the work does not, so a measure of the SQL of a long write
/// tells them apart (`golden_tests::cpu_norm`, the budget of the demo seeding and that of its
/// steps). A task started inside the work of another (the year closed by the demo seeding) counts
/// entirely as work.
pub fn in_step_overhead() -> bool {
    DRIVEN.with(Cell::get) > 0 && WORKING.with(Cell::get) == 0
}

/// Counts a span of [`in_step_overhead`] on this thread while it lives.
struct Within(&'static std::thread::LocalKey<Cell<u32>>);

impl Within {
    fn enter(key: &'static std::thread::LocalKey<Cell<u32>>) -> Within {
        key.with(|c| c.set(c.get() + 1));
        Within(key)
    }
}

impl Drop for Within {
    fn drop(&mut self) {
        self.0.with(|c| c.set(c.get().saturating_sub(1)));
    }
}

/// A unit of work of a step that no cursor splits (a document of a repost, a part of a demo data
/// template) and how long it took. The warning for a step over its budget ([`holds`]) names it, so
/// an overrun points to a known document or part instead of passing silently.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unit {
    /// What the unit is, in Ukrainian («Нарахування зарплати від 2026-01-31 (…)»). It contains data
    /// of the database, so it goes only to the server log.
    pub label: String,
    /// The label of the demo template part that the unit is («Виплата зарплати»). It comes from the
    /// program, not the database, so `/health` may name it. `None` for a unit of database data (a
    /// document of a repost), which `/health` names only by its class and time.
    pub part: Option<&'static str>,
    pub took: Duration,
}

/// Notes that a unit of work of the step running on this thread took `took`. It is kept if it is
/// the dearest of the step so far (only then is the label built). `part` is the label of the demo
/// template part the unit is ([`Unit::part`]). Outside a step it does nothing.
pub(crate) fn note_unit(
    took: Duration,
    part: Option<&'static str>,
    label: impl FnOnce() -> String,
) {
    if CURRENT.with(Cell::get).is_none() {
        return;
    }
    DEAREST.with(|d| {
        let mut d = d.borrow_mut();
        if d.as_ref().is_none_or(|u| took > u.took) {
            *d = Some(Unit {
                label: label(),
                part,
                took,
            });
        }
    });
}

/// Notes that code called a method of class `hold`. Inside a task step, the step may then hold the
/// writer as long as its widest call may (a step of the demo data that closes a month through
/// `closing.month.close` has the class of a month of the closing). This is a mechanism, not a
/// declaration: a module cannot name a long class (`engine-seal`: `long_hold_in_module`), it can
/// only call a core method that has one.
pub(crate) fn note_nested(hold: Hold) {
    if CURRENT.with(Cell::get).is_some() {
        // saturate: the first method of a long class the step called
        WIDEST.with(|w| w.set(Some(w.get().map_or(hold, |h| h.wider(hold)))));
    }
}

/// Notes that a write on this thread posted (reposted, unposted) a document of a type that its
/// metadata declares heavy ([`crate::meta::DocumentTypeMeta::heavy_posting`], PERF-REPOST). The
/// call is then judged by [`Hold::Heavy`]: the server widens the class of the method with
/// [`take_call_hold`] before it checks `writeHoldMs`. Inside a task step, the step is widened as by
/// a nested method ([`note_nested`]; a repost step already has that budget).
pub(crate) fn note_heavy() {
    if CURRENT.with(Cell::get).is_some() {
        note_nested(Hold::Heavy);
    } else {
        HEAVY_CALL.with(|h| h.set(true));
    }
}

/// Takes and clears the class that a call on this thread was widened to since the last take
/// ([`note_heavy`]): `Some(Hold::Heavy)` after a posting of a heavy document type, otherwise
/// `None`. The dispatcher takes it before a call (what an earlier one left) and after it.
pub fn take_call_hold() -> Option<Hold> {
    HEAVY_CALL.with(|h| h.replace(false)).then_some(Hold::Heavy)
}

/// Notes that the step running on this thread ran a part of a demo template
/// (`crate::platform::demo::Demo::run_part`). No cursor splits such a part, and it may hold the
/// writer up to `LONG_DEMO_PART`, so the engine widens the step of a method that runs the parts
/// ([`crate::app::App::runs_demo_parts`]) to it, as [`note_nested`] widens a step that closes a
/// month. The jobs of the demo data declare [`Hold::Step`], because a module cannot name a long
/// class (`engine-seal`: `long_hold_in_module`). Outside a step it does nothing.
pub(crate) fn note_part() {
    if CURRENT.with(Cell::get).is_some() {
        PARTS.with(|p| p.set(true));
    }
}

/// While the guard lives, the writes of this thread belong to the step of task `id`.
struct InStep {
    before: Option<Id>,
    /// The widest class of the outer step (a task driven from the step of another), merged back.
    widest: Option<Hold>,
    /// Whether the outer step ran a part of a demo template, merged back.
    parts: bool,
    /// The dearest unit of the outer step, merged back.
    dearest: Option<Unit>,
}

impl InStep {
    fn enter(id: Id) -> InStep {
        InStep {
            before: CURRENT.with(|c| c.replace(Some(id))),
            widest: WIDEST.with(|w| w.replace(None)),
            parts: PARTS.with(|p| p.replace(false)),
            dearest: DEAREST.with(|d| d.borrow_mut().take()),
        }
    }

    /// The dearest unit of work of the step so far ([`note_unit`]).
    fn dearest(&self) -> Option<Unit> {
        DEAREST.with(|d| d.borrow().clone())
    }

    /// The classes the step held the writer by ([`Classes`]): of a step of `declared` of a method
    /// that runs the parts of the demo templates or not (`runs_parts`).
    fn classes(&self, declared: Hold, runs_parts: bool) -> Classes {
        let own = if runs_parts && PARTS.with(Cell::get) {
            declared.wider(Hold::Long(crate::usecase::LongHold::DEMO_PART))
        } else {
            declared
        };
        Classes {
            own,
            // saturate: no method of a long class was called, so the class is that of the step's
            // work
            held: WIDEST.with(Cell::get).map_or(own, |w| own.wider(w)),
        }
    }
}

impl Drop for InStep {
    fn drop(&mut self) {
        CURRENT.with(|c| c.set(self.before));
        // The outermost step ended: nothing of it stays on the thread.
        if self.before.is_none() {
            WIDEST.with(|w| w.set(None));
            PARTS.with(|p| p.set(false));
            DEAREST.with(|d| d.borrow_mut().take());
            return;
        }
        let parts = self.parts;
        PARTS.with(|p| p.set(p.get() || parts));
        let inner = WIDEST.with(Cell::get);
        let merged = match (self.widest, inner) {
            (Some(a), Some(b)) => Some(a.wider(b)),
            (a, b) => a.or(b),
        };
        WIDEST.with(|w| w.set(merged));
        let outer = self.dearest.take();
        DEAREST.with(|d| {
            let mut d = d.borrow_mut();
            let inner = d.take();
            *d = match (outer, inner) {
                (Some(a), Some(b)) => Some(if b.took > a.took { b } else { a }),
                (a, b) => a.or(b),
            };
        });
    }
}

/// The classes a step held the writer by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Classes {
    /// The class for the step's work: the declared class of the job, widened to `LONG_DEMO_PART`
    /// when the step ran a part of a demo template ([`note_part`]). The pace of the steps learns
    /// from a step of this class.
    own: Hold,
    /// The whole hold: [`Classes::own`], or wider if the step called a method of a long class
    /// ([`note_nested`]: a month closed inside a step of the demo data), whose time says nothing
    /// about the cost of the step's own units.
    held: Hold,
}

/// The text of a running task for a refusal and the screen: «іде «Закриття року 2025», 6 з 12;
/// почав Іван Петренко 16.12.2026 10:15».
pub fn running_text(ctx: &ReadCtx<'_>, row: &Row) -> Result<String> {
    let title = ctx
        .app()
        .job_runner(&row.method)
        .map_or_else(|| row.method.clone(), |r| r.title(&row.input));
    let who = ctx.user_name(Some(&row.started_by))?;
    let at = moment_label(&row.created_at);
    let progress = match row.total {
        Some(t) => format!("{} з {t}", row.done),
        None => format!("виконано кроків: {}", row.done),
    };
    Ok(format!("іде «{title}», {progress}; почав {who} {at}"))
}

/// «16.12.2026 10:15» of a stored moment (UTC), in the local time of the server.
fn moment_label(stamp: &str) -> String {
    chrono::DateTime::parse_from_rfc3339(stamp).map_or_else(
        |_| stamp.to_string(),
        |t| {
            t.with_timezone(&chrono::Local)
                .format("%d.%m.%Y %H:%M")
                .to_string()
        },
    )
}

/// «Березень 2026» of a month.
fn month_title(period: Period) -> String {
    let label = period.label_ua();
    let mut chars = label.chars();
    chars
        .next()
        .map_or_else(String::new, |c| c.to_uppercase().chain(chars).collect())
}

/// The running tasks whose area `holds` accepts, except the task whose step runs on this thread.
fn others_holding(ctx: &ReadCtx<'_>, holds: impl Fn(&Scope) -> bool) -> Result<Option<Row>> {
    let own = CURRENT.with(Cell::get);
    let revision = ctx.app().revision();
    Ok(with_state(ctx.conn(), JobState::Running)?
        .into_iter()
        // A task of another build is cancelled by its next step or by the next start, so meanwhile
        // it reserves nothing.
        .find(|r| Some(r.id) != own && r.build_id == revision && holds(&r.scope)))
}

/// The closing or the reopening of month `period` of `org` (`what` — «закрити», «відкрити»):
/// refused while another task, even one of the same user, reserves it (module docs).
pub fn guard_month(ctx: &ReadCtx<'_>, org: &Id, period: Period, what: &str) -> Result<()> {
    match others_holding(ctx, |s| s.holds(org, period))? {
        None => Ok(()),
        Some(row) => Err(Error::business(format!(
            "{} зараз не можна {what}: {}. Дочекайтеся завершення задачі або скасуйте її",
            month_title(period),
            running_text(ctx, &row)?
        ))),
    }
}

/// A change of the lock date of `org` that locks or unlocks the months `from` through `through`
/// (both included; `None` — no bound): refused while another task, even one of the same user,
/// reserves one of them.
pub fn guard_lock_date(
    ctx: &ReadCtx<'_>,
    org: &Id,
    from: Option<Period>,
    through: Option<Period>,
) -> Result<()> {
    match others_holding(ctx, |s| s.holds_between(org, from, through))? {
        None => Ok(()),
        Some(row) => Err(Error::business(format!(
            "Дату заборони змін зараз не можна змінити: {}. Дочекайтеся завершення задачі або скасуйте її",
            running_text(ctx, &row)?
        ))),
    }
}

/// How long writes held the writer (`HoldWithinBudget`): the writes noted, that is the task steps
/// (here) and the calls (the server's request log, `writeHoldMs` against
/// [`crate::usecase::Command::HOLD`]), and those over the budget of their class on this machine
/// ([`holds::slower`]). In production an over-budget write is a warning in the log and is added to
/// this count (`/health`); the tests read the count and fail on any.
pub mod holds {
    use std::sync::{Mutex, OnceLock};

    use super::{AtomicU64, Duration, Hold, Ordering, Unit};

    static NOTED: AtomicU64 = AtomicU64::new(0);
    static OVER: AtomicU64 = AtomicU64::new(0);
    static LONGEST_MS: AtomicU64 = AtomicU64::new(0);

    /// How many times slower this machine is than the x86 of the budgets: `OBLIK_HOLD_SLOWER` (2.2
    /// for the Raspberry Pi of the stand), or 1 without it.
    pub fn slower() -> f64 {
        static SLOWER: OnceLock<f64> = OnceLock::new();
        *SLOWER.get_or_init(|| {
            std::env::var("OBLIK_HOLD_SLOWER")
                // saturate: no variable or not a number ≥ 1: the machine of the budgets (x86)
                .ok()
                // saturate: a value that is not a number counts as no variable
                .and_then(|v| v.trim().parse::<f64>().ok())
                .filter(|v| v.is_finite() && *v >= 1.0)
                // saturate: the machine of the budgets (x86)
                .unwrap_or(1.0)
        })
    }

    /// A write of `method` of class `hold` held the writer `took`: whether it was over the budget
    /// (then a warning).
    pub fn note(method: &str, hold: Hold, took: Duration) -> bool {
        note_step(method, hold, took, None)
    }

    /// The last write over the budget of its class (`/health`): its method and class, how long it
    /// took and, for a step, its dearest unit of work.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct Over {
        pub method: String,
        pub hold: &'static str,
        pub took_ms: u64,
        pub budget_ms: u64,
        pub unit: Option<Unit>,
    }

    static LAST_OVER: Mutex<Option<Over>> = Mutex::new(None);

    fn ms(d: Duration) -> u64 {
        // saturate: a hold never reaches u64::MAX ms
        u64::try_from(d.as_millis()).unwrap_or(u64::MAX)
    }

    /// [`note`] for a task step, with its dearest unit of work ([`super::note_unit`]). If the step
    /// is over budget, the warning names the unit (the document of a repost, the part of the demo
    /// data that held the writer), and so does [`last_over`].
    pub fn note_step(method: &str, hold: Hold, took: Duration, unit: Option<&Unit>) -> bool {
        NOTED.fetch_add(1, Ordering::Relaxed);
        LONGEST_MS.fetch_max(ms(took), Ordering::Relaxed);
        let over = over_budget(method, hold, took, slower(), unit);
        let held_over = over.is_some();
        if let Some(record) = over {
            OVER.fetch_add(1, Ordering::Relaxed);
            tracing::warn!(
                method,
                hold = record.hold,
                took_ms = record.took_ms,
                budget_ms = record.budget_ms,
                unit = unit.map(|u| u.label.as_str()),
                unit_ms = unit.map(|u| ms(u.took)),
                "запис тримав записувача бази довше за бюджет свого класу"
            );
            *LAST_OVER
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(record);
        }
        held_over
    }

    /// The record of a hold `took` of `method` of class `hold` on a machine `slower` times slower
    /// than x86, when it is over the budget of the class.
    pub(super) fn over_budget(
        method: &str,
        hold: Hold,
        took: Duration,
        slower: f64,
        unit: Option<&Unit>,
    ) -> Option<Over> {
        let budget = hold.budget_on(slower);
        (took > budget).then(|| Over {
            method: method.to_string(),
            hold: hold.code(),
            took_ms: ms(took),
            budget_ms: ms(budget),
            unit: unit.cloned(),
        })
    }

    /// The last write over the budget of its class since the start ([`note_step`]).
    pub fn last_over() -> Option<Over> {
        LAST_OVER
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    /// The writes noted, those over the budget and the longest hold in ms, since the start.
    pub fn counts() -> (u64, u64, u64) {
        (
            NOTED.load(Ordering::Relaxed),
            OVER.load(Ordering::Relaxed),
            LONGEST_MS.load(Ordering::Relaxed),
        )
    }
}

/// A job with its types erased: what the core's methods of the tasks call.
pub trait Runner: Send + Sync {
    /// The method of the job.
    fn name(&self) -> &'static str;
    /// The access of the method, checked again before every step.
    fn access(&self) -> Access;
    /// The hold class of a step.
    fn hold(&self) -> Hold;
    /// The title of a task with `input` («Закриття року 2025»).
    fn title(&self, input: &Value) -> String;
    /// The start (module docs): the row of the task, not yet written.
    fn start(&self, input: Value, ctx: &mut WriteCtx<'_>) -> Result<Row>;
    /// One step of `row`: its precheck, its work.
    fn step(&self, row: &Row, ctx: &mut WriteCtx<'_>) -> Result<Stepped>;
    /// The full answer of a finished task from its kept receipt ([`Job::respond`]).
    fn respond(&self, receipt: &Value, ctx: &ReadCtx<'_>) -> Result<Value>;
    /// Whether the job is a computation ([`crate::usecase::Computation`], [`computation`]): its
    /// steps are trials that rank as computations and keep only the cursor, with no journal
    /// operation and no reserved area.
    fn computes(&self) -> bool {
        false
    }
}

/// What a step of a task came to.
#[derive(Debug, Clone, PartialEq)]
pub enum Stepped {
    /// The next cursor, with the title of the step for the journal.
    More {
        cursor: Value,
        title: Option<String>,
        /// The work done ([`Job::progress`]); `None` counts one more step.
        done: Option<u64>,
    },
    /// The result of the whole task.
    Done {
        result: Value,
        title: Option<String>,
    },
    /// A condition of the step no longer holds; the value is the reason.
    Stop(String),
}

/// The [`Runner`] of a [`Job`].
pub(crate) struct RunnerOf<J: Job>(pub(crate) Arc<J>);

impl<J: Job> RunnerOf<J> {
    fn input(&self, app: &App, raw: &Value) -> Result<J::Input> {
        J::Input::validate(raw.clone(), &InputCtx::new(app, J::LABELS))
    }
}

/// The title of a task from the template of its method (`TITLE`, «Закриття року[ {year}]»): the
/// optional parts in brackets with their params, as `describe::title` reads them.
fn title_of(template: Option<&str>, description: &str, input: &Value) -> String {
    match template {
        Some(t) => crate::usecase::describe::title(t, input, &|_| None),
        None => description.to_string(),
    }
}

impl<J: Job> Runner for RunnerOf<J> {
    fn name(&self) -> &'static str {
        J::NAME
    }

    fn access(&self) -> Access {
        J::ACCESS
    }

    fn hold(&self) -> Hold {
        J::STEP_HOLD
    }

    fn title(&self, input: &Value) -> String {
        title_of(J::TITLE, J::DESCRIPTION, input)
    }

    fn start(&self, raw: Value, ctx: &mut WriteCtx<'_>) -> Result<Row> {
        let app = ctx.app();
        let input = self.input(app, &raw)?;
        let scope = self.0.scope(&input);
        cancel_outdated(ctx)?;
        if let Some(row) = others_holding(&ctx.read(), |s| s.overlaps(&scope))? {
            return Err(Error::business(format!(
                "Зараз не можна почати «{}»: {}. Дочекайтеся завершення задачі або скасуйте її",
                self.title(&raw),
                running_text(&ctx.read(), &row)?
            )));
        }
        let plan = self.0.plan(&input, &ctx.read())?;
        let at = now();
        Ok(Row {
            id: Id::new(),
            method: J::NAME.to_string(),
            input: raw,
            cursor: serde_json::to_value(&plan.start)?,
            done: 0,
            total: Some(plan.total),
            state: JobState::Running,
            reason: None,
            scope,
            started_by: ctx.actor().user_id,
            build_id: app.revision().to_string(),
            release: App::release().to_string(),
            created_at: at.clone(),
            updated_at: at,
        })
    }

    fn step(&self, row: &Row, ctx: &mut WriteCtx<'_>) -> Result<Stepped> {
        let input = self.input(ctx.app(), &row.input)?;
        let at: J::Cursor = serde_json::from_value(row.cursor.clone())?;
        if let Err(StopReason(why)) = self.0.precheck(&input, &at, &ctx.read())? {
            return Ok(Stepped::Stop(why));
        }
        let title = self.0.step_title(&input, &at);
        let budget = step_budget(ctx.app(), &row.id, J::STEP_HOLD);
        let next = {
            let _work = Within::enter(&WORKING);
            self.0.step(&input, at, ctx, &budget)?
        };
        Ok(match next {
            Next::More(c) => Stepped::More {
                done: self.0.progress(&c),
                cursor: serde_json::to_value(c)?,
                title,
            },
            Next::Done(o) => Stepped::Done {
                result: serde_json::to_value(o)?,
                title,
            },
        })
    }

    fn respond(&self, receipt: &Value, ctx: &ReadCtx<'_>) -> Result<Value> {
        let done: J::Output = serde_json::from_value(receipt.clone())?;
        self.0.respond(&done, ctx)
    }
}

/// The running tasks of another build are cancelled ([`UPDATED`]).
fn cancel_outdated(ctx: &WriteCtx<'_>) -> Result<()> {
    let revision = ctx.app().revision();
    for row in with_state(ctx.conn(), JobState::Running)? {
        if row.build_id != revision {
            end(ctx.conn(), &row.id, JobState::Cancelled, UPDATED)?;
        }
    }
    Ok(())
}

/// What `job.get`, `job.list` and a step give of a task.
#[derive(Debug, Clone, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct JobView {
    pub id: Id,
    pub method: String,
    /// «Закриття року 2025».
    pub title: String,
    /// The state of the task: a named list of `components.schemas` (`JobState`).
    pub state: JobState,
    pub state_label: String,
    pub done: u64,
    pub total: Option<u64>,
    /// Why the task stopped or was cancelled.
    pub reason: Option<String>,
    /// The text of a running task («іде «Закриття року 2025», 6 з 12; почав …»).
    pub progress: Option<String>,
    pub started_by: Id,
    pub created_at: String,
    pub updated_at: String,
    /// The result of a finished task (the response of its method, built by [`Job::respond`] from
    /// its receipt), given only to a caller with the right to that method. An administrator of the
    /// database sees the tasks of others ([`administers_tasks`]) but not what their methods return:
    /// the checks of a year and the errors of a repost are data of the books.
    #[schemars(with = "Option<serde_json::Value>")]
    pub result: Option<Value>,
}

impl JobView {
    pub fn of(ctx: &ReadCtx<'_>, row: &Row) -> Result<JobView> {
        let app = ctx.app();
        let runner = app.job_runner(&row.method);
        let title = runner.map_or_else(|| row.method.clone(), |r| r.title(&row.input));
        let may_call = |r: &dyn Runner| {
            crate::platform::api::access::check::check_static(
                app,
                ctx.access(),
                r.name(),
                &r.access(),
                &row.input,
                &ctx.actor().user_id,
            )
            .is_ok()
        };
        let result = match (row.state == JobState::Done, runner) {
            (true, Some(r)) if may_call(r) => Some(r.respond(&row.cursor, ctx)?),
            // A method the program no longer has: a caller who sees everything gets its receipt as
            // stored.
            (true, None) if ctx.access().is_all() => Some(row.cursor.clone()),
            _ => None,
        };
        Ok(JobView {
            id: row.id,
            method: row.method.clone(),
            title,
            state: row.state,
            state_label: row.state.label().to_string(),
            done: row.done,
            total: row.total,
            reason: row.reason.clone(),
            progress: (row.state == JobState::Running)
                .then(|| running_text(ctx, row))
                .transpose()?,
            started_by: row.started_by,
            created_at: row.created_at.clone(),
            updated_at: row.updated_at.clone(),
            result,
        })
    }
}

impl ReadCtx<'_> {
    /// Whose tasks the caller sees: `None` means everybody's ([`administers_tasks`]), otherwise
    /// only those the caller started.
    fn tasks_of(&self) -> Option<Id> {
        (!administers_tasks(self.access())).then(|| self.actor().user_id)
    }

    /// Task `id` as the screens show it ([`JobView`]), or `None` if the database has no such task
    /// or the caller does not see it ([`administers_tasks`]: a task of another user is not found).
    /// A bounded read: one row by its key and the name of the user who started it.
    pub fn job_view(&self, id: &Id) -> Result<Option<JobView>> {
        // Records what class of data this read depends on, for the verdict, just as a read through
        // the posting context does (the engine or a module calls the method directly;
        // `platform::verdict::capture::of_method`).
        let _read = crate::platform::verdict::capture::method(self.capture_key(), "job_view");
        let whose = self.tasks_of();
        load(self.conn(), id)?
            .filter(|row| whose.is_none_or(|me| row.started_by == me))
            .map(|row| JobView::of(self, &row))
            .transpose()
    }

    /// The running tasks the caller sees ([`administers_tasks`]; oldest first, at most one per
    /// area) and the last `latest` others (newest first). A bounded read: by the index of the state
    /// and of the moment.
    pub fn job_views(&self, latest: u32) -> Result<Vec<JobView>> {
        // Records what class of data this read depends on, for the verdict, just as a read through
        // the posting context does (the engine or a module calls the method directly;
        // `platform::verdict::capture::of_method`).
        let _read = crate::platform::verdict::capture::method(self.capture_key(), "job_views");
        let whose = self.tasks_of();
        let mut rows: Vec<Row> = with_state(self.conn(), JobState::Running)?
            .into_iter()
            .filter(|row| whose.is_none_or(|me| row.started_by == me))
            .collect();
        for r in crate::platform::steps::latest(self.conn(), latest, whose.as_ref())? {
            if !rows.iter().any(|x| x.id == r.id) {
                rows.push(r);
            }
        }
        rows.iter().map(|r| JobView::of(self, r)).collect()
    }
}

/// The response of a task method: the task as it is now ([`ReadCtx::job_view`]).
pub(crate) fn view_answer(ctx: &dyn InteractiveReads, id: &Id) -> Result<Value> {
    let view = ctx.job_view(id)?.ok_or_else(|| not_found(id))?;
    Ok(serde_json::to_value(view)?)
}

pub(crate) fn not_found(id: &Id) -> Error {
    Error::not_found("job", id, format!("Задачу {id} не знайдено"))
}

/// Runs one step of task `id`, as the dispatcher runs `job.step` (module docs). A task that is not
/// running is left unchanged.
pub(crate) fn step(ctx: &mut WriteCtx<'_>, id: &Id) -> Result<()> {
    let Some(row) = load(ctx.conn(), id).map(|r| r.filter(|row| sees(ctx, row)))? else {
        return Err(not_found(id));
    };
    of_another(
        ctx,
        &row,
        "job.step",
        "виконувати крок задачі, яку почав інший користувач",
    )?;
    if row.state != JobState::Running {
        return Ok(());
    }
    if row.started_by != ctx.actor().user_id && !ctx.actor().is_system() {
        return Err(Error::business(format!(
            "Крок задачі «{}» виконується від імені того, хто її почав",
            row.method
        )));
    }
    let app = ctx.app();
    if row.build_id != app.revision() {
        end(ctx.conn(), id, JobState::Cancelled, UPDATED)?;
        return Ok(());
    }
    let Some(runner) = app.job_runner(&row.method) else {
        end(
            ctx.conn(),
            id,
            JobState::Cancelled,
            &format!("Скасовано: методу «{}» у програмі більше немає", row.method),
        )?;
        return Ok(());
    };
    // Check the user's right again before the step: a role may have been revoked meanwhile.
    let me = ctx.actor().user_id;
    if let Err(e) = crate::platform::api::access::check::check_static(
        app,
        ctx.access(),
        runner.name(),
        &runner.access(),
        &row.input,
        &me,
    ) {
        let why = format!(
            "Зупинено: немає права виконувати «{}» ({e})",
            runner.title(&row.input)
        );
        end(ctx.conn(), id, JobState::Stopped, &why)?;
        return Ok(());
    }
    if runner.computes() {
        return step_computation(ctx, runner, &row);
    }
    // The step is journaled as the user's action under the method of the task (`params.job`). A
    // step called from code ([`run_nested`]: `demo.seed` fills its year by `demo.extend`) is part
    // of the caller's operation, which keeps its method and title.
    let own_op = !crate::platform::api::call::in_code_call();
    if own_op {
        ctx.set_op_as(runner.name(), &row.input, id)?;
    }
    let in_step = InStep::enter(*id);
    let stepped = ctx.try_savepoint(|c| runner.step(&row, c))?;
    let classes = in_step.classes(runner.hold(), app.runs_demo_parts(runner.name()));
    let unit = in_step.dearest();
    drop(in_step);
    let number = row.done + 1;
    // saturate: a task without a total counts its steps only
    let of = row.total.map(|t| format!(" з {t}")).unwrap_or_default();
    let default_title = || format!("{}: крок {number}{of}", runner.title(&row.input));
    match stepped {
        Ok(Stepped::More {
            cursor,
            title,
            done,
        }) => {
            if own_op {
                ctx.set_op_title(title.unwrap_or_else(default_title));
            }
            // saturate: a job without its own progress counts its steps
            let done = done.unwrap_or(number);
            pace::took(
                id,
                runner.name(),
                runner.hold(),
                classes,
                done.saturating_sub(row.done).max(1),
                unit,
                false,
            );
            advance(ctx.conn(), id, &cursor, done, JobState::Running, None)?;
        }
        Ok(Stepped::Done { result, title }) => {
            if own_op {
                ctx.set_op_title(title.unwrap_or_else(default_title));
            }
            // saturate: a job without its own total ends at the number of its steps
            let done = row.total.unwrap_or(number);
            pace::took(
                id,
                runner.name(),
                runner.hold(),
                classes,
                done.saturating_sub(row.done).max(1),
                unit,
                true,
            );
            advance(ctx.conn(), id, &result, done, JobState::Done, None)?;
        }
        Ok(Stepped::Stop(why)) => end(
            ctx.conn(),
            id,
            JobState::Stopped,
            &format!("Зупинено: {why}"),
        )?,
        // A lock that was not free is not the end of the task: the same step is tried again.
        Err(e @ Error::Busy { .. }) => return Err(e),
        Err(e) => end(ctx.conn(), id, JobState::Stopped, &format!("Зупинено: {e}"))?,
    }
    Ok(())
}

/// Runs a part of a computation ([`computation`]) as the step of its task: the part on the trial
/// executor, then its cursor or result. These are rows of the queue and do not count as a change of
/// the database ([`crate::platform::ctx::uncounted`]: no journal operation, no feed). There is no
/// savepoint around the part: it runs in a probe, and a part that gave way rolled the whole
/// transaction back (1009 `GAVE_WAY`, a busy database for the driver, which tries the same part
/// again later). Neither the pace nor the budget of a write measures it, because it holds the
/// writer only while nobody of a higher rank is waiting.
fn step_computation(ctx: &mut WriteCtx<'_>, runner: &dyn Runner, row: &Row) -> Result<()> {
    let conn = ctx.conn();
    match runner.step(row, ctx) {
        Ok(Stepped::More { cursor, done, .. }) => {
            // saturate: a computation without its own progress counts its parts
            let done = done.unwrap_or(row.done + 1);
            crate::platform::ctx::uncounted(conn, || {
                advance(conn, &row.id, &cursor, done, JobState::Running, None)
            })
        }
        Ok(Stepped::Done { result, .. }) => {
            // saturate: a computation without its own total ends at the number of its parts
            let done = row.total.unwrap_or(row.done + 1);
            crate::platform::ctx::uncounted(conn, || {
                advance(conn, &row.id, &result, done, JobState::Done, None)
            })
        }
        Ok(Stepped::Stop(why)) => crate::platform::ctx::uncounted(conn, || {
            end(
                conn,
                &row.id,
                JobState::Stopped,
                &format!("Зупинено: {why}"),
            )
        }),
        // Gave way, or a lock that was not free: the same part is tried again.
        Err(e @ Error::Busy { .. }) => Err(e),
        // The transaction is lost (the disk filled up during a part): nothing more is written in
        // it, the error is the response, and the task stays where its last kept part left it.
        Err(e) if e.is_fatal() => Err(e),
        Err(e) => crate::platform::ctx::uncounted(conn, || {
            end(conn, &row.id, JobState::Stopped, &format!("Зупинено: {e}"))
        }),
    }
}

/// The start of a job by the call of its method: the row written, the ticket answered.
pub(crate) fn start(runner: &dyn Runner, raw: Value, ctx: &mut WriteCtx<'_>) -> Result<Value> {
    if runner.computes() {
        // The start of a computation is not a change of the database: its task row is the state of
        // the queue (no journal operation, no feed).
        let conn = ctx.conn();
        let row = runner.start(raw, ctx)?;
        crate::platform::ctx::uncounted(conn, || insert(conn, &row))?;
        return Ok(json!({PENDING: {"id": row.id, "method": row.method, "total": row.total}}));
    }
    let row = runner.start(raw, ctx)?;
    insert(ctx.conn(), &row)?;
    // The operation of the start names its task, as its steps do, so the journal shows one task
    // (`params.job`); a start called from code is part of its caller's operation.
    if !crate::platform::api::call::in_code_call() {
        ctx.set_op_as(runner.name(), &row.input, &row.id)?;
    }
    Ok(json!({PENDING: {"id": row.id, "method": row.method, "total": row.total}}))
}

/// Whether the caller of a write sees task `row`: the user who started it, or a database
/// administrator ([`administers_tasks`]). For anybody else a task of another user does not exist:
/// `job.step` and `job.cancel` answer «не знайдено», as `job.get` does ([`ReadCtx::job_view`]), and
/// do not reject in a way that reveals that the task and its method exist.
fn sees(ctx: &WriteCtx<'_>, row: &Row) -> bool {
    row.started_by == ctx.actor().user_id || administers_tasks(ctx.access())
}

/// Cancelling or stepping a task that another user started is administration of the database, with
/// effect `ADMIN`, above the method's own (`DATA`, `LEDGER`): an agent acts as its user, but an
/// agent token, even `WRITE`, may cancel or step only the tasks its user started
/// ([`crate::platform::api::access::authorize_act`]).
fn of_another(ctx: &WriteCtx<'_>, row: &Row, method: &str, act: &str) -> Result<()> {
    if row.started_by == ctx.actor().user_id {
        return Ok(());
    }
    crate::platform::api::access::authorize_act(
        ctx.actor(),
        method,
        act,
        crate::usecase::Effect::Admin,
    )
}

/// Cancels task `id` for `job.cancel`. The user who started it or a database administrator may do
/// it ([`sees`]); for anybody else the task is not found.
pub(crate) fn cancel(ctx: &mut WriteCtx<'_>, id: &Id) -> Result<()> {
    let Some(row) = load(ctx.conn(), id).map(|r| r.filter(|row| sees(ctx, row)))? else {
        return Err(not_found(id));
    };
    of_another(
        ctx,
        &row,
        "job.cancel",
        "скасовувати задачу, яку почав інший користувач",
    )?;
    if row.state == JobState::Running {
        let who = ctx.actor().user_name.clone();
        end(
            ctx.conn(),
            id,
            JobState::Cancelled,
            &format!("Скасовано: {who}. Виконані кроки збережено"),
        )?;
    }
    Ok(())
}

/// The end a task reached after the steps of a caller ([`run_to_end`]), or `None` while it is
/// running.
fn outcome(view: &Value) -> Option<Result<Value>> {
    match view.get("state").and_then(Value::as_str) {
        Some("RUNNING") => None,
        // saturate: a job whose output is empty answers null
        Some("DONE") => Some(Ok(view.get("result").cloned().unwrap_or(Value::Null))),
        _ => Some(Err(Error::business(
            view.get("reason")
                .and_then(Value::as_str)
                // saturate: a stop is always written with its reason; the text is for a row of an older build
                .unwrap_or("Задачу не завершено")
                .to_string(),
        ))),
    }
}

/// Runs the steps of task `id` one after another on `conn` as `actor`, each a call of `job.step` in
/// its own transaction (a savepoint inside an open one). Returns the result of the task, or its
/// stop as an error (1006 with the reason). A step that finds the database busy fails with error
/// 1009: the task stays where it was and continues with the next drive.
pub fn run_to_end(
    app: &App,
    conn: &mut Connection,
    actor: &Actor,
    id: &Id,
) -> Result<(Value, Vec<Change>)> {
    let mut changes = Vec::new();
    loop {
        let (view, mut ch) = drive_step(app, conn, actor, id)?;
        changes.append(&mut ch);
        if let Some(end) = outcome(&view) {
            return Ok((end?, changes));
        }
    }
}

/// [`run_to_end`] through the context of a call (a method of a module calls a job: the steps are
/// savepoints of its transaction).
pub(crate) fn run_nested(ctx: &mut WriteCtx<'_>, id: &Id) -> Result<Value> {
    loop {
        let began = std::time::Instant::now();
        let view = ctx.call_method(usecases::STEP, json!({"id": id}));
        // Inside the caller's transaction: this updates the pace of the task and notes no separate
        // hold.
        pace::observe(id, began.elapsed(), false);
        let view = view?;
        if let Some(end) = outcome(&view) {
            return end;
        }
    }
}

/// Runs one step of task `id` on `conn` as `actor`: `job.step` in its own transaction, returning
/// the task as it is afterwards. The step is **measured whole**: its work, its journal and seal,
/// and the commit. That time is the hold of the step (`/health`, a warning when it is over the
/// budget of its class: [`holds`]) and sets the pace of the next step of the task ([`Budget`]).
/// This is the only way the engine and the server's queue drive a step.
pub fn drive_step(
    app: &App,
    conn: &mut Connection,
    actor: &Actor,
    id: &Id,
) -> Result<(Value, Vec<Change>)> {
    let began = std::time::Instant::now();
    let out = {
        let _step = Within::enter(&DRIVEN);
        app.call_as(conn, actor, usecases::STEP, json!({"id": id}))
    };
    pace::observe(id, began.elapsed(), true);
    out
}

/// The step pace of the tasks this process drives: how many units of work a task step may take,
/// based on the measured whole hold of its last step. It is kept in process memory, so after a
/// restart the first step of a task is measured again.
mod pace {
    use std::collections::HashMap;
    use std::sync::{LazyLock, Mutex, MutexGuard};
    use std::time::Duration;

    use kernel::Id;

    use super::{Classes, Hold, Unit, holds};

    /// What the steps of one task came to.
    struct Pace {
        method: &'static str,
        /// The class of the job's steps ([`crate::usecase::Job::STEP_HOLD`]): its budget sizes the
        /// next step.
        hold: Hold,
        /// The classes the last step held the writer by ([`Classes`]): the class of the step's work
        /// is wider when it ran a part of a demo template ([`super::note_part`]), and the whole
        /// hold is wider still when it called a method of a long class ([`super::note_nested`]).
        classes: Classes,
        /// The units the last step took, not yet measured.
        took: Option<u64>,
        /// The dearest unit of the last step ([`super::note_unit`]): named when it held too long.
        unit: Option<Unit>,
        /// The task ended with the last step: forgotten once it is measured.
        ended: bool,
        /// The units the next step may take.
        allowance: Option<u64>,
    }

    static PACES: LazyLock<Mutex<HashMap<Id, Pace>>> = LazyLock::new(Mutex::default);

    fn paces() -> MutexGuard<'static, HashMap<Id, Pace>> {
        PACES
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// The number of units the next step of task `id` may take, or `None` if nothing has been
    /// measured yet.
    pub(super) fn allowance(id: &Id) -> Option<u64> {
        paces().get(id).and_then(|p| p.allowance)
    }

    /// Records that a step of task `id` (of `method`, whose steps are of class `hold`) held the
    /// writer by `classes` and took `units` of work; `ended` marks the last step.
    pub(super) fn took(
        id: &Id,
        method: &'static str,
        hold: Hold,
        classes: Classes,
        units: u64,
        unit: Option<Unit>,
        ended: bool,
    ) {
        let mut paces = paces();
        let p = paces.entry(*id).or_insert(Pace {
            method,
            hold,
            classes,
            took: None,
            unit: None,
            ended: false,
            allowance: None,
        });
        p.classes = classes;
        p.took = Some(units);
        p.unit = unit;
        p.ended = ended;
    }

    /// Task `id` ended (stopped, cancelled or of another build): it is forgotten immediately, or
    /// after the measurement if its step is still to be measured.
    pub(super) fn ended(id: &Id) {
        let mut paces = paces();
        match paces.get_mut(id) {
            Some(p) if p.took.is_some() => p.ended = true,
            Some(_) => {
                paces.remove(id);
            }
            None => {}
        }
    }

    /// The whole step of task `id` held the writer for `held` (`note`: a separate hold, not inside
    /// a caller's transaction). Records the hold against its class and sets the allowance of the
    /// next step: three quarters of the budget at the measured cost of a unit, and at most twice
    /// the units of this step (a cheap first part of a period does not mean the rest is cheap).
    pub(super) fn observe(id: &Id, held: Duration, note: bool) {
        let mut paces = paces();
        let Some(p) = paces.get_mut(id) else {
            return;
        };
        let Some(units) = p.took.take() else {
            return;
        };
        let unit = p.unit.take();
        if note {
            holds::note_step(p.method, p.classes.held, held, unit.as_ref());
        }
        if p.ended {
            paces.remove(id);
            return;
        }
        // A step that called a method of a wider class (a month closing inside it) says nothing
        // about the cost of the step's units. A step that ran parts of a demo template does: the
        // parts are the step's work, of a wider class only because no cursor splits a part.
        if p.classes.held != p.classes.own {
            return;
        }
        p.allowance = Some(allowance_of(p.hold, units, held));
    }

    /// The units a step of class `hold` may take after one that took `units` in `held`: three
    /// quarters of the budget at the measured cost of a unit, at least one and at most twice
    /// `units`.
    fn allowance_of(hold: Hold, units: u64, held: Duration) -> u64 {
        let target = hold.budget_on(holds::slower()).mul_f64(0.75);
        // saturate: a step never takes u32::MAX units
        let per_unit = held / u32::try_from(units.max(1)).unwrap_or(u32::MAX);
        let fits = if per_unit.is_zero() {
            u64::MAX
        } else {
            // saturate: a unit cheaper than a nanosecond: no bound but that of twice the units
            u64::try_from(target.as_nanos() / per_unit.as_nanos()).unwrap_or(u64::MAX)
        };
        fits.clamp(1, units.saturating_mul(2).max(1))
    }
}

impl App {
    /// The long write registered for method `name` ([`crate::app::ModuleBuilder::job`]).
    pub fn job_runner(&self, name: &str) -> Option<&dyn Runner> {
        self.hooks.jobs.get(name).map(|r| r.as_ref())
    }

    /// Whether `name` starts a computation in parts ([`crate::usecase::Computation`]), whose steps
    /// are trials that rank as computations (`rpc::plan`, the server's lease).
    pub fn computes(&self, name: &str) -> bool {
        self.job_runner(name).is_some_and(Runner::computes)
    }
}

/// How long the server's queue waits between the steps of a task when the database is busy.
pub const BUSY_PAUSE: Duration = Duration::from_millis(500);

#[cfg(test)]
mod tests {
    use super::*;

    fn unit(label: &str, ms: u64) -> Unit {
        Unit {
            label: label.into(),
            part: None,
            took: Duration::from_millis(ms),
        }
    }

    /// A step keeps its dearest unit of work; a step of another task inside it (`demo.seed` filling
    /// its year by `demo.extend`) merges its own back into the outer one; outside a step nothing is
    /// kept.
    #[test]
    fn a_step_keeps_its_dearest_unit_and_a_nested_step_merges_into_it() {
        note_unit(Duration::from_secs(9), None, || {
            unit("поза кроком", 0).label
        });
        let outer = InStep::enter(Id::new());
        assert_eq!(outer.dearest(), None, "outside a step nothing is kept");
        note_unit(Duration::from_millis(30), None, || "документ 1".into());
        note_unit(Duration::from_millis(80), None, || "документ 2".into());
        note_unit(Duration::from_millis(50), None, || {
            panic!("not the dearest: no label is made")
        });
        assert_eq!(outer.dearest(), Some(unit("документ 2", 80)));
        {
            let inner = InStep::enter(Id::new());
            assert_eq!(inner.dearest(), None, "a nested step starts its own");
            note_unit(Duration::from_millis(120), Some("Зарплата"), || {
                "частина «Зарплата»".into()
            });
            let part = Unit {
                part: Some("Зарплата"),
                ..unit("частина «Зарплата»", 120)
            };
            assert_eq!(inner.dearest(), Some(part.clone()));
        }
        let part = Unit {
            part: Some("Зарплата"),
            ..unit("частина «Зарплата»", 120)
        };
        assert_eq!(outer.dearest(), Some(part));
        drop(outer);
        assert_eq!(DEAREST.with(|d| d.borrow().clone()), None);
    }

    /// A hold over the budget of its class is a record with the unit that held it; within the
    /// budget — none. A step of the demo data is checked against the budget of a part
    /// (`LONG_DEMO_PART`), not that of a step it shares its parts by.
    #[test]
    fn a_posting_of_a_heavy_type_widens_the_call_to_its_class() {
        // The class: a second on x86, the Pi × 2,2.
        assert_eq!(Hold::Heavy.budget(), Duration::from_secs(1));
        assert_eq!(Hold::Heavy.budget_on(2.2), Duration::from_millis(2_200));
        assert_eq!(Hold::Heavy.code(), "HEAVY");
        assert_eq!(Hold::Click.wider(Hold::Heavy), Hold::Heavy);
        // A call: widened once, then nothing is left for the next one.
        let _ = take_call_hold();
        assert_eq!(take_call_hold(), None);
        note_heavy();
        assert_eq!(take_call_hold(), Some(Hold::Heavy));
        assert_eq!(take_call_hold(), None);
        // A step of a task: the step is widened as by a nested method, the call is not.
        let id = Id::new();
        {
            let step = InStep::enter(id);
            note_heavy();
            assert_eq!(step.classes(Hold::Step, false).held, Hold::Step);
            let click = step.classes(Hold::Click, false);
            assert_eq!((click.own, click.held), (Hold::Click, Hold::Heavy));
        }
        assert_eq!(take_call_hold(), None);
        // Over the budget of a click, within that of a heavy document (the payroll of ≈ 200
        // people).
        let took = Duration::from_millis(430);
        assert!(holds::over_budget("doc.post", Hold::Click, took, 1.0, None).is_some());
        assert!(holds::over_budget("doc.post", Hold::Heavy, took, 1.0, None).is_none());
        assert!(holds::over_budget("doc.post", Hold::Heavy, took * 2, 2.2, None).is_none());
    }

    #[test]
    fn a_hold_over_its_budget_names_the_unit() {
        let doc = unit("«Нарахування зарплати» від 2026-01-31", 1_400);
        let over = holds::over_budget(
            "doc.repost",
            Hold::Step,
            Duration::from_millis(1_500),
            1.0,
            Some(&doc),
        )
        .expect("1,5 с of a step is over its 1 с");
        assert_eq!(over.hold, "STEP");
        assert_eq!((over.took_ms, over.budget_ms), (1_500, 1_000));
        assert_eq!(over.unit, Some(doc.clone()));
        assert!(
            holds::over_budget(
                "doc.repost",
                Hold::Step,
                Duration::from_millis(900),
                1.0,
                None
            )
            .is_none()
        );
        // The Raspberry Pi of the stand: 2,2 times the budget.
        assert!(
            holds::over_budget(
                "doc.repost",
                Hold::Step,
                Duration::from_millis(1_500),
                2.2,
                None
            )
            .is_none()
        );
        let demo = Hold::Long(crate::usecase::LongHold::DEMO_PART);
        assert!(holds::over_budget("demo.seed", demo, Duration::from_secs(5), 1.0, None).is_none());
        let part = unit("частина демо-даних «Виплата зарплати», 2026-03-15", 31_000);
        let over = holds::over_budget("demo.seed", demo, part.took, 1.0, Some(&part))
            .expect("a part over the budget of the class");
        assert_eq!(over.unit.map(|u| u.label), Some(part.label));
    }
    /// A step of a method that runs the parts of the demo templates is widened to `LONG_DEMO_PART`
    /// by the part it ran (its own work, so the pace of its steps learns from it). A month closed
    /// inside it widens only the whole hold (the pace does not learn from that step). A step of
    /// another method that ran a part keeps its declared class. A nested step gives its part back
    /// to the outer one. Outside a step nothing is kept.
    #[test]
    fn a_part_of_the_demo_data_widens_the_own_class_of_a_step_and_its_pace_learns() {
        let step = Hold::Step;
        let part = Hold::Long(crate::usecase::LongHold::DEMO_PART);
        let month = Hold::Long(crate::usecase::LongHold::MONTH_CLOSING);
        note_part();
        let outer = InStep::enter(Id::new());
        assert_eq!(
            outer.classes(step, true),
            Classes {
                own: step,
                held: step
            },
            "a part outside a step is not kept"
        );
        {
            let inner = InStep::enter(Id::new());
            note_part();
            assert_eq!(inner.classes(step, true).own, part);
        }
        let parts = outer.classes(step, true);
        assert_eq!(
            parts,
            Classes {
                own: part,
                held: part
            }
        );
        assert_eq!(
            outer.classes(step, false),
            Classes {
                own: step,
                held: step
            },
            "a method that does not run the parts keeps its class"
        );
        note_nested(month);
        let closed = outer.classes(step, true);
        assert_eq!(
            closed,
            Classes {
                own: part,
                held: month
            }
        );
        drop(outer);
        assert!(!PARTS.with(Cell::get));

        let held = Duration::from_millis(400);
        let paced = |classes: Classes| {
            let id = Id::new();
            pace::took(&id, "demo.seed", step, classes, 8, None, false);
            pace::observe(&id, held, false);
            let next = pace::allowance(&id);
            pace::ended(&id);
            next
        };
        // 8 units in 400 ms: 750 ms of a step's budget fit 15, within the limit of twice the 8
        // units
        assert_eq!(paced(parts), Some(15));
        assert_eq!(
            paced(closed),
            None,
            "a month closed inside says nothing of a part"
        );
    }
}
