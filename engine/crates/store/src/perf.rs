//! Built-in timing spans and an SQL profile, for finding where the time of a call goes when `perf`
//! is not available.
//!
//! Off by default: [`enabled`] is one relaxed atomic load, a [`Span`] of a disabled profile holds
//! nothing and does nothing when dropped, and no SQLite callback is installed. The environment
//! variable `OBLIK_PERF=1` (read once per process) or [`set_enabled`] (from a harness) switches it
//! on. When on:
//!
//! * [`span`] / [`span_with`] measure the wall time of a scope. Spans nest per thread; each span
//!   name gets its count, inclusive time, self time (minus the child spans) and the time of the SQL
//!   statements run directly inside it (not inside a child span).
//! * [`install`] (called by [`crate::open_with`] and [`crate::open_in_memory`]) registers a
//!   `sqlite3_trace_v2` callback on the connection. Every statement run is timed from its first
//!   step to its reset, with its VM steps, full-scan steps, whether it was freshly prepared
//!   (`SQLITE_STMTSTATUS_RUN` was zero when it started), whether SQLite prepared a cached statement
//!   again before the run (`SQLITE_STMTSTATUS_REPREPARE` grew since its last run: an expired
//!   statement, a plan that depended on the bound values) and the rows it returned, aggregated by
//!   SQL text.
//! * [`sample`] keeps the individual durations of a span name with a label (the per-document series
//!   of the demo harness).
//!
//! [`take`] returns and clears what all threads have gathered; [`Report::render`] prints it.
//!
//! There is one profile per process: every connection it is installed on, on every thread, adds to
//! it. The tests of a binary run side by side in one process, so a bound in a test counts the work
//! of its own calls on its own connection separately from it ([`count_on`]).
//! `OBLIK_PERF_SQL_BY_SPAN=<prefix>` counts the statements separately by the nearest enclosing span
//! whose name starts with the prefix ([`by_span`]).

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU8, Ordering};
use std::time::{Duration, Instant};

use rusqlite::trace::{TraceEvent, TraceEventCodes};
use rusqlite::{Connection, StatementStatus};

/// 0 — not read yet, 1 — off, 2 — on.
static STATE: AtomicU8 = AtomicU8::new(0);

/// Whether the profile is on (`OBLIK_PERF=1`, or [`set_enabled`]).
#[inline]
pub fn enabled() -> bool {
    match STATE.load(Ordering::Relaxed) {
        2 => true,
        1 => false,
        _ => init(),
    }
}

#[cold]
fn init() -> bool {
    let on = std::env::var("OBLIK_PERF").is_ok_and(|v| !v.is_empty() && v != "0");
    let state = if on { 2 } else { 1 };
    // A concurrent `set_enabled` (or `init`) wins: its state is the one kept.
    let state = STATE
        .compare_exchange(0, state, Ordering::Relaxed, Ordering::Relaxed)
        .map_or_else(|current| current, |_| state);
    state == 2
}

/// Switches the profile on or off for the process. Connections opened while it was off have no
/// SQL callback: open them after switching it on, or call [`install`].
pub fn set_enabled(on: bool) {
    STATE.store(if on { 2 } else { 1 }, Ordering::Relaxed);
}

/// The statistics of one span name.
#[derive(Debug, Clone, Default)]
pub struct SpanStat {
    pub name: String,
    pub count: u64,
    /// Inclusive wall time.
    pub total: Duration,
    /// The inclusive time minus the time of the child spans.
    pub own: Duration,
    /// The time of the SQL statements run directly inside the span (part of `own`).
    pub sql: Duration,
    /// The statements run directly inside the span.
    pub statements: u64,
}

/// The statistics of one SQL text.
#[derive(Debug, Clone, Default)]
pub struct SqlStat {
    pub sql: String,
    pub runs: u64,
    /// Runs of a freshly prepared statement (its first run): a statement not taken from the cache.
    pub fresh: u64,
    /// Runs before which SQLite prepared the statement again: the cache kept its text, but its plan
    /// had expired (a `PRAGMA` that changes a flag, a change of the schema) or depended on the
    /// bound values.
    pub prepared_again: u64,
    pub time: Duration,
    pub vm_steps: u64,
    pub fullscan_steps: u64,
    /// Rows the statement returned (`SQLITE_TRACE_ROW`): with the runs and the VM steps a
    /// measure of the work that does not depend on the load of the machine.
    pub rows: u64,
}

/// An individual duration kept by [`sample`].
#[derive(Debug, Clone)]
pub struct Sample {
    pub name: &'static str,
    /// The full span name (`"rpc doc.save"`).
    pub span: String,
    pub label: String,
    /// The number of spans open around it on its thread (0 if it is the outermost).
    pub depth: usize,
    pub time: Duration,
    /// SQL VM steps run inside the sampled scope (a measure of work that does not depend on the
    /// load of the machine).
    pub vm_steps: u64,
}

/// What [`take`] returns.
#[derive(Debug, Clone, Default)]
pub struct Report {
    pub spans: Vec<SpanStat>,
    pub sql: Vec<SqlStat>,
    pub samples: Vec<Sample>,
}

#[derive(Default)]
struct Global {
    spans: HashMap<String, SpanStat>,
    sql: HashMap<String, SqlStat>,
    samples: Vec<Sample>,
}

static GLOBAL: Mutex<Option<Global>> = Mutex::new(None);

fn with_global<R>(f: impl FnOnce(&mut Global) -> R) -> R {
    let mut g = GLOBAL.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Global::default))
}

struct Frame {
    name: String,
    depth: usize,
    start: Instant,
    children: Duration,
    sql: Duration,
    statements: u64,
    /// VM steps of the statements finished inside the frame and its children.
    vm_steps: u64,
}

#[derive(Default)]
struct Thread {
    stack: Vec<Frame>,
    /// Statements running on this thread: pointer → (start, VM steps and full-scan steps at the
    /// start, rows returned so far).
    running: HashMap<usize, (Instant, i32, i32, u64)>,
    /// The statements seen on this thread: pointer → `SQLITE_STMTSTATUS_REPREPARE` at the start
    /// of their last run (SQLite keeps the text, and so the pointer, of a statement it prepares
    /// again).
    prepared: HashMap<usize, i32>,
}

thread_local! {
    static THREAD: RefCell<Thread> = RefCell::new(Thread::default());
}

/// A timing scope; see [`span`].
#[must_use = "a span measures the scope it is kept in"]
pub struct Span {
    active: bool,
    sample: Option<(&'static str, String)>,
}

/// A span named `name`. The name is static, so that a span of a disabled profile costs nothing.
#[inline]
pub fn span(name: &'static str) -> Span {
    if !enabled() {
        return Span {
            active: false,
            sample: None,
        };
    }
    push(name.to_string())
}

/// A span named `name` and `detail` (`"rpc doc.save"`); the name is built only when the profile
/// is on.
#[inline]
pub fn span_with(name: &'static str, detail: &str) -> Span {
    if !enabled() {
        return Span {
            active: false,
            sample: None,
        };
    }
    push(format!("{name} {detail}"))
}

/// Like [`span_with`], and the individual duration is kept with the label `label()` (built only
/// when the profile is on).
#[inline]
pub fn sample(name: &'static str, detail: &str, label: impl FnOnce() -> String) -> Span {
    if !enabled() {
        return Span {
            active: false,
            sample: None,
        };
    }
    let mut s = push(format!("{name} {detail}"));
    s.sample = Some((name, label()));
    s
}

fn push(name: String) -> Span {
    THREAD.with(|t| {
        let mut t = t.borrow_mut();
        let depth = t.stack.len();
        t.stack.push(Frame {
            name,
            depth,
            start: Instant::now(),
            children: Duration::ZERO,
            sql: Duration::ZERO,
            statements: 0,
            vm_steps: 0,
        })
    });
    Span {
        active: true,
        sample: None,
    }
}

impl Span {
    /// Runs `f` inside the span.
    #[inline]
    pub fn run<R>(self, f: impl FnOnce() -> R) -> R {
        let r = f();
        drop(self);
        r
    }
}

impl Drop for Span {
    fn drop(&mut self) {
        if !self.active {
            return;
        }
        let Some(frame) = THREAD.with(|t| {
            let mut t = t.borrow_mut();
            let frame = t.stack.pop()?;
            let total = frame.start.elapsed();
            if let Some(parent) = t.stack.last_mut() {
                parent.children += total;
                parent.vm_steps += frame.vm_steps;
            }
            Some((frame, total))
        }) else {
            return;
        };
        let (frame, total) = frame;
        let sample = self.sample.take();
        with_global(|g| {
            let s = g.spans.entry(frame.name.clone()).or_default();
            s.count += 1;
            s.total += total;
            s.own += total.saturating_sub(frame.children);
            s.sql += frame.sql;
            s.statements += frame.statements;
            if let Some((name, label)) = sample {
                g.samples.push(Sample {
                    name,
                    span: frame.name.clone(),
                    label,
                    depth: frame.depth,
                    time: total,
                    vm_steps: frame.vm_steps,
                });
            }
        });
    }
}

/// Registers the SQL profile on `conn` when the profile is on (a no-op otherwise).
pub fn install(conn: &mut Connection) -> rusqlite::Result<()> {
    if !enabled() {
        return Ok(());
    }
    conn.trace_v2(
        TraceEventCodes::SQLITE_TRACE_STMT
            | TraceEventCodes::SQLITE_TRACE_PROFILE
            | TraceEventCodes::SQLITE_TRACE_ROW,
        Some(on_trace),
    )
}

fn on_trace(event: TraceEvent<'_>) {
    match event {
        TraceEvent::Stmt(stmt, text) => {
            // Also called at the start of every trigger subprogram ("-- trigger").
            if text.starts_with("--") {
                return;
            }
            let key = stmt_key(&stmt);
            let steps = stmt.get_status(StatementStatus::VmStep);
            let scans = stmt.get_status(StatementStatus::FullscanStep);
            let fresh = stmt.get_status(StatementStatus::Run) == 0;
            let reprepared = stmt.get_status(StatementStatus::RePrepare);
            let again = THREAD.with(|t| {
                let mut t = t.borrow_mut();
                t.running
                    .entry(key)
                    .or_insert((Instant::now(), steps, scans, 0));
                // A statement first seen after its first run (the profile was switched on later) is
                // counted from its next run.
                let before = match (fresh, t.prepared.insert(key, reprepared)) {
                    (true, _) => 0,
                    (false, Some(n)) => n,
                    (false, None) => reprepared,
                };
                reprepared > before
            });
            if fresh || again {
                let text = sql_key(&stmt.sql());
                with_global(|g| {
                    let s = g.sql.entry(text).or_default();
                    s.fresh += u64::from(fresh);
                    s.prepared_again += u64::from(again);
                });
            }
        }
        TraceEvent::Profile(stmt, _) => {
            let key = stmt_key(&stmt);
            let Some((start, steps0, scans0, rows)) =
                THREAD.with(|t| t.borrow_mut().running.remove(&key))
            else {
                return;
            };
            let took = start.elapsed();
            // A statement's counters only grow while it runs; a reset statement (a negative
            // difference) is profiled as zero steps: this is a diagnostic, not a number of the
            // books.
            let steps = u64::try_from(stmt.get_status(StatementStatus::VmStep) - steps0)
                .unwrap_or_default();
            let scans = u64::try_from(stmt.get_status(StatementStatus::FullscanStep) - scans0)
                .unwrap_or_default();
            THREAD.with(|t| {
                if let Some(frame) = t.borrow_mut().stack.last_mut() {
                    frame.sql += took;
                    frame.statements += 1;
                    frame.vm_steps += steps;
                }
            });
            let text = sql_key(&stmt.sql());
            with_global(|g| {
                let s = g.sql.entry(text).or_default();
                s.runs += 1;
                s.time += took;
                s.vm_steps += steps;
                s.fullscan_steps += scans;
                s.rows += rows;
            });
        }
        // A row counts to its running statement (a statement first seen after its first run is
        // counted from its next run).
        TraceEvent::Row(stmt) => {
            let key = stmt_key(&stmt);
            THREAD.with(|t| {
                if let Some(running) = t.borrow_mut().running.get_mut(&key) {
                    running.3 += 1;
                }
            });
        }
        // The closing of a connection is not profiled; `TraceEvent` is `#[non_exhaustive]`, so a
        // new event of rusqlite needs the arm `_` as well.
        TraceEvent::Close(_) => {}
        _ => {}
    }
}

/// The SQL work counted on one connection ([`count_on`]): a measure that depends neither on the
/// load of the machine nor on what other connections of the process run meanwhile.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Counted {
    /// Statements run to their end (a trigger subprogram is a part of its statement).
    pub statements: u64,
    /// Rows the statements returned.
    pub rows: u64,
    /// VM steps of SQLite of the statements.
    pub vm_steps: u64,
}

#[derive(Default)]
struct Counting {
    /// Statements running on the connection: pointer → VM steps at their start.
    running: HashMap<usize, i32>,
    counted: Counted,
    /// The texts of the counted statements in the order they ended ([`count_texts_on`]).
    texts: Option<Vec<String>>,
}

/// The SQL work on `conn` from now until [`Counter::finish`] (a separate trace on the connection,
/// in place of the process profile).
#[must_use = "the work is counted until `finish`"]
pub struct Counter(std::sync::Arc<Mutex<Counting>>);

/// Counts the SQL work of `conn` alone, separately from the process profile: other connections and
/// threads running meanwhile, and a profile that another test switches on or off, do not affect it.
/// [`Counter::finish`] returns the count and installs the process profile again.
pub fn count_on(conn: &mut Connection) -> rusqlite::Result<Counter> {
    counter(conn, Counting::default())
}

/// [`count_on`] that also keeps the text of every counted statement
/// ([`Counter::finish_with_texts`]): a test of the count names the statements that made the
/// difference.
pub fn count_texts_on(conn: &mut Connection) -> rusqlite::Result<Counter> {
    counter(
        conn,
        Counting {
            texts: Some(Vec::new()),
            ..Counting::default()
        },
    )
}

fn counter(conn: &mut Connection, counting: Counting) -> rusqlite::Result<Counter> {
    let state = std::sync::Arc::new(Mutex::new(counting));
    let counting = std::sync::Arc::clone(&state);
    conn.trace_v2(
        TraceEventCodes::SQLITE_TRACE_STMT
            | TraceEventCodes::SQLITE_TRACE_PROFILE
            | TraceEventCodes::SQLITE_TRACE_ROW,
        Some(move |event: TraceEvent<'_>| {
            let mut c = counting.lock().unwrap_or_else(|e| e.into_inner());
            match event {
                // Also called at the start of every trigger subprogram ("-- trigger").
                TraceEvent::Stmt(stmt, text) if !text.starts_with("--") => {
                    let steps = stmt.get_status(StatementStatus::VmStep);
                    c.running.entry(stmt_key(&stmt)).or_insert(steps);
                }
                TraceEvent::Profile(stmt, _) => {
                    if let Some(steps0) = c.running.remove(&stmt_key(&stmt)) {
                        // A reset statement (a negative difference) did no steps.
                        let steps =
                            u64::try_from(stmt.get_status(StatementStatus::VmStep) - steps0)
                                .unwrap_or_default();
                        c.counted.statements += 1;
                        if let Some(texts) = &mut c.texts {
                            texts.push(stmt.sql().to_string());
                        }
                        c.counted.vm_steps += steps;
                    }
                }
                TraceEvent::Row(stmt) => {
                    if c.running.contains_key(&stmt_key(&stmt)) {
                        c.counted.rows += 1;
                    }
                }
                // The start of a trigger subprogram is a part of its statement, the closing of a
                // connection is not counted; `TraceEvent` is `#[non_exhaustive]`.
                TraceEvent::Stmt(..) | TraceEvent::Close(_) => {}
                _ => {}
            }
        }),
    )?;
    Ok(Counter(state))
}

impl Counter {
    /// The work counted on `conn` (the connection of [`count_on`]); the trace of the count is
    /// taken off and the profile of the process installed again if it is on.
    pub fn finish(self, conn: &mut Connection) -> rusqlite::Result<Counted> {
        Ok(self.finish_with_texts(conn)?.0)
    }

    /// [`Counter::finish`] and the texts of the statements ([`count_texts_on`]; [`count_on`]
    /// keeps none).
    pub fn finish_with_texts(
        self,
        conn: &mut Connection,
    ) -> rusqlite::Result<(Counted, Vec<String>)> {
        conn.trace_v2(TraceEventCodes::empty(), None::<fn(TraceEvent<'_>)>)?;
        install(conn)?;
        let mut state = self.0.lock().unwrap_or_else(|e| e.into_inner());
        Ok((state.counted, state.texts.take().unwrap_or_default()))
    }
}

/// `OBLIK_PERF_SQL_BY_SPAN=<prefix>` (read once): statements are counted separately by the nearest
/// enclosing span whose name starts with the prefix (with `closing:step`, the SQL of each closing
/// step separately), and their text is prefixed with `[<span>]`.
fn by_span() -> Option<&'static str> {
    static PREFIX: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    PREFIX
        .get_or_init(|| {
            std::env::var("OBLIK_PERF_SQL_BY_SPAN")
                .ok()
                .filter(|p| !p.is_empty())
        })
        .as_deref()
}

/// The key of a statement in the profile: its text, and with [`by_span`] the span it ran in.
fn sql_key(sql: &str) -> String {
    let within = by_span().and_then(|prefix| {
        THREAD.with(|t| {
            t.borrow()
                .stack
                .iter()
                .rev()
                .find(|f| f.name.starts_with(prefix))
                .map(|f| f.name.clone())
        })
    });
    match within {
        Some(span) => format!("[{span}] {}", normalize(sql)),
        None => normalize(sql),
    }
}

fn stmt_key(stmt: &rusqlite::trace::StmtRef<'_>) -> usize {
    // The address of the statement identifies it while it runs, and its text stays the same.
    let text = stmt.sql();
    text.as_ptr().addr()
}

/// The SQL text with its whitespace collapsed.
fn normalize(sql: &str) -> String {
    sql.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Returns and clears what all threads gathered (the spans still open are not included).
pub fn take() -> Report {
    let g = with_global(std::mem::take);
    let mut spans: Vec<SpanStat> = g
        .spans
        .into_iter()
        .map(|(name, mut s)| {
            s.name = name;
            s
        })
        .collect();
    spans.sort_by_key(|s| std::cmp::Reverse(s.own));
    let mut sql: Vec<SqlStat> = g
        .sql
        .into_iter()
        .map(|(text, mut s)| {
            s.sql = text;
            s
        })
        .collect();
    sql.sort_by_key(|s| std::cmp::Reverse(s.time));
    Report {
        spans,
        sql,
        samples: g.samples,
    }
}

/// Milliseconds with one decimal (integer arithmetic: the crate denies float arithmetic).
fn ms(d: Duration) -> String {
    let tenths = d.as_micros() / 100;
    format!("{}.{}", tenths / 10, tenths % 10)
}

impl Report {
    /// A text table: the spans by self time, then the `top` SQL texts by time.
    #[expect(
        clippy::let_underscore_must_use,
        reason = "`writeln!` into a `String` does not fail"
    )]
    pub fn render(&self, top: usize) -> String {
        use std::fmt::Write as _;
        let mut out = String::new();
        let _ = writeln!(
            out,
            "{:>10} {:>10} {:>10} {:>8} {:>9}  span",
            "own ms", "total ms", "sql ms", "count", "stmts"
        );
        for s in &self.spans {
            let _ = writeln!(
                out,
                "{:>10} {:>10} {:>10} {:>8} {:>9}  {}",
                ms(s.own),
                ms(s.total),
                ms(s.sql),
                s.count,
                s.statements,
                s.name
            );
        }
        let total: Duration = self.sql.iter().map(|s| s.time).sum();
        let runs: u64 = self.sql.iter().map(|s| s.runs).sum();
        let fresh: u64 = self.sql.iter().map(|s| s.fresh).sum();
        let again: u64 = self.sql.iter().map(|s| s.prepared_again).sum();
        let rows: u64 = self.sql.iter().map(|s| s.rows).sum();
        let _ = writeln!(
            out,
            "\nSQL: {} ms in {runs} runs ({fresh} freshly prepared, {again} prepared again), {rows} rows, {} texts",
            ms(total),
            self.sql.len()
        );
        let _ = writeln!(
            out,
            "{:>9} {:>8} {:>8} {:>8} {:>12} {:>10} {:>9}  sql",
            "ms", "runs", "fresh", "again", "vm steps", "scan steps", "rows"
        );
        for s in self.sql.iter().take(top) {
            let text: String = s.sql.chars().take(160).collect();
            let _ = writeln!(
                out,
                "{:>9} {:>8} {:>8} {:>8} {:>12} {:>10} {:>9}  {}",
                ms(s.time),
                s.runs,
                s.fresh,
                s.prepared_again,
                s.vm_steps,
                s.fullscan_steps,
                s.rows,
                text
            );
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spans_and_statements_are_measured_when_on() {
        set_enabled(true);
        let _ = take();
        let mut conn = Connection::open_in_memory().unwrap();
        install(&mut conn).unwrap();
        conn.execute_batch("CREATE TABLE t(x)").unwrap();
        {
            let _outer = span("outer");
            let _s = sample("inner", "work", || "label".into());
            conn.execute("INSERT INTO t VALUES (1)", []).unwrap();
            let _: i64 = conn
                .query_row("SELECT count(*) FROM t", [], |r| r.get(0))
                .unwrap();
        }
        let r = take();
        set_enabled(false);
        let inner = r.spans.iter().find(|s| s.name == "inner work").unwrap();
        assert_eq!((inner.count, inner.statements), (1, 2));
        let outer = r.spans.iter().find(|s| s.name == "outer").unwrap();
        assert_eq!(outer.statements, 0);
        assert!(outer.total >= inner.total);
        assert!(
            r.sql
                .iter()
                .any(|s| s.sql == "SELECT count(*) FROM t" && s.runs == 1 && s.rows == 1)
        );
        assert_eq!(r.samples.len(), 1);
        assert!(r.samples[0].vm_steps > 0);
        assert!(r.render(5).contains("inner work"));

        // A cached statement that SQLite prepares again before a run is counted (this connection
        // lacks the planner stability guarantee of `crate::open_in_memory`, so the plan of the
        // range with `ORDER BY … DESC LIMIT` depends on the bound values); in the same test,
        // because the profile is global.
        set_enabled(true);
        conn.execute_batch("CREATE TABLE p(code TEXT, d TEXT, PRIMARY KEY (code, d))")
            .unwrap();
        let sql = "SELECT d FROM p WHERE code = ?1 AND d <= ?2 ORDER BY d DESC LIMIT 1";
        let _ = take();
        for d in ["2026-01-01", "2026-02-01", "2026-03-01"] {
            let mut stmt = conn.prepare_cached(sql).unwrap();
            let _ = stmt.query_row(["x", d], |r| r.get::<_, String>(0));
        }
        let r = take();
        set_enabled(false);
        let s = r.sql.iter().find(|s| s.sql == sql).unwrap();
        assert_eq!((s.runs, s.fresh, s.prepared_again), (3, 1, 2));
        assert!(r.render(5).contains("2 prepared again"));
    }

    /// A connection's count includes only its own statements: another connection running meanwhile
    /// on another thread adds nothing to it.
    #[test]
    fn a_count_has_the_work_of_its_connection_alone() {
        let mut conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("CREATE TABLE t(x); INSERT INTO t VALUES (1), (2), (3);")
            .unwrap();
        let counter = count_on(&mut conn).unwrap();
        let other = std::thread::spawn(|| {
            let mut other = Connection::open_in_memory().unwrap();
            let c = count_on(&mut other).unwrap();
            other
                .execute_batch("CREATE TABLE u(x); INSERT INTO u VALUES (1);")
                .unwrap();
            let n: i64 = other
                .query_row("SELECT count(*) FROM u", [], |r| r.get(0))
                .unwrap();
            (n, c.finish(&mut other).unwrap())
        });
        let rows: Vec<i64> = conn
            .prepare("SELECT x FROM t ORDER BY x")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        let (n, theirs) = other.join().unwrap();
        let ours = counter.finish(&mut conn).unwrap();
        assert_eq!((rows.len(), n), (3, 1));
        assert_eq!((ours.statements, ours.rows), (1, 3), "{ours:?}");
        assert!(ours.vm_steps > 0, "{ours:?}");
        assert_eq!((theirs.statements, theirs.rows), (3, 1), "{theirs:?}");
        // The trace is off after the count.
        conn.query_row("SELECT 1", [], |r| r.get::<_, i64>(0))
            .unwrap();
    }
}
