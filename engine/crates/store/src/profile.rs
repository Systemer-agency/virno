//! The connection profile: the only place that changes the state of an SQLite connection (pragmas,
//! SQL functions, the authorizer, hooks). The program's connections are opened only here ([`open`],
//! [`open_in_memory`]; lint `db-opens`), and nothing else sets a pragma, registers a function or a
//! collation, or installs a hook (lint `connection-state`).
//!
//! * **`recursive_triggers=ON`** on every connection. Without it the deletion made by an
//!   `INSERT OR REPLACE` fires no `BEFORE DELETE` trigger, and a «рядок не видаляють» guard is
//!   bypassed. With it a `REPLACE` over a guarded row is rejected, while `ON CONFLICT DO NOTHING`,
//!   `INSERT OR IGNORE` and an upsert `DO UPDATE` work as before. No trigger of a database has a
//!   behaviour, so nothing recurses.
//! * **`journal_size_limit`** ([`JOURNAL_SIZE_LIMIT`]): a checkpoint truncates the WAL file to it,
//!   so a month closing does not leave gigabytes of WAL on the disk of a small machine.
//! * **The program's SQL functions** ([`ScalarFn`]: the engine provides the list) are registered
//!   once, when the connection is prepared, never by a query that needs them (a registration resets
//!   the connection's cache of prepared statements).
//! * **The identity of a connection** (`oblik_connection()`, [`connection_id`]): a number no other
//!   connection of the process has, the key of the per-connection caches (the uncommitted chart of
//!   accounts).
//! * **No commit within a call** ([`forbid_commits`]): while a call or a dry run holds the guard,
//!   the commit hook turns a commit of the connection into a rollback. Otherwise, after SQLite has
//!   rolled a transaction back by itself (`SQLITE_FULL`, an I/O error), the next statements of the
//!   call would run in autocommit, each as its own commit. This is not a guarantee for the data but
//!   a protection against a lost transaction.
//! * **Statement progress watchers** ([`watch_progress`]): every connection the profile prepares
//!   has one SQLite progress handler, installed here together with the identity; it calls the
//!   watchers registered for the connection, on the thread of the statement. The engine's trial
//!   executor watches whether a writer is waiting for the database and then stops its run
//!   (`engine::platform::trial`); the CPU measure of the tests counts the work. A connection has
//!   only one such handler: a second one installed elsewhere would silently replace it.
//! * **Read-only mode** ([`set_query_only`], [`lift_query_only`], [`is_query_only`]): the pragma
//!   `query_only` of a reader and of the engine's read-only windows (`posting::ReadOnlyWindow`
//!   inside a `ReadOnlyPhase`: the windows of one phase share one switch, because every switch
//!   drops the prepared statements of the connection). The windows live in the engine because
//!   ending one is a write of the platform: its authorizer lets only the platform lift the mode.

use std::cell::RefCell;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use rusqlite::config::DbConfig;
use rusqlite::functions::{Context, FunctionFlags};
use rusqlite::types::Value;
use rusqlite::{Connection, OpenFlags};

use crate::{BUSY_TIMEOUT, MMAP_SIZE, OpenOptions, Result, STATEMENT_CACHE, Synchronous};

/// What a connection is for, and so how it is set up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Profile {
    /// The writer of a database: WAL, `synchronous` from the options, the memory map,
    /// `journal_size_limit`, `recursive_triggers`.
    Writer(OpenOptions),
    /// A reader of a database: like the writer, plus `query_only=ON` for its whole life.
    Reader(OpenOptions),
    /// The source of a copy (`VACUUM INTO`, the backup API), opened read-only.
    Copy,
    /// A look into a database file without changing it, outside the database pool (what the
    /// database is, its sessions, its content marker, its key of re-closing): opened read-only,
    /// waiting at most this long for a busy file.
    Inspect(std::time::Duration),
    /// A server's catalog of databases: WAL, `synchronous` from the options, `recursive_triggers`.
    Catalog(OpenOptions),
    /// Building a demo image (`server::demo_image`): the writer with `synchronous=OFF`, since the
    /// file is thrown away if the build fails.
    DemoBuild,
}

/// The limit of the WAL file that a checkpoint leaves (`PRAGMA journal_size_limit`), in bytes.
pub const JOURNAL_SIZE_LIMIT: i64 = 64 << 20;

/// An SQL function of the program, deterministic and UTF-8: the profile registers it on every
/// connection it prepares ([`install_functions`]).
#[derive(Clone, Copy)]
pub struct ScalarFn {
    /// Its name in SQL.
    pub name: &'static str,
    /// The number of its arguments.
    pub args: i32,
    /// The function.
    pub f: fn(&Context<'_>) -> rusqlite::Result<Value>,
}

impl std::fmt::Debug for ScalarFn {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}/{}", self.name, self.args)
    }
}

/// Opens (creating if needed, but [`Profile::Copy`] and [`Profile::Inspect`]) the database
/// file `path` as `profile`.
pub fn open(path: impl AsRef<Path>, profile: Profile) -> Result<Connection> {
    let flags = match profile {
        Profile::Copy | Profile::Inspect(_) => {
            OpenFlags::SQLITE_OPEN_READ_ONLY
                | OpenFlags::SQLITE_OPEN_URI
                | OpenFlags::SQLITE_OPEN_NO_MUTEX
        }
        Profile::Writer(_) | Profile::Reader(_) | Profile::Catalog(_) | Profile::DemoBuild => {
            OpenFlags::default()
        }
    };
    let mut conn = Connection::open_with_flags(path, flags)?;
    configure(&conn, profile, true)?;
    finish(&mut conn)?;
    Ok(conn)
}

/// Opens a private database in memory as the writer (tests, previews).
pub fn open_in_memory() -> Result<Connection> {
    let mut conn = Connection::open_in_memory()?;
    configure(&conn, Profile::Writer(OpenOptions::default()), false)?;
    finish(&mut conn)?;
    Ok(conn)
}

/// A scratch in-memory database without a profile: the schema generator runs the DDL of the
/// declarations there and reads back the text SQLite keeps ([`crate::schema`]). It is not a
/// database of the program: no functions, no authorizer, no identity.
pub fn scratch() -> rusqlite::Result<Connection> {
    Connection::open_in_memory()
}

/// Applies the pragmas and settings of `profile`; `file` marks a database file (WAL, the memory
/// map).
fn configure(conn: &Connection, profile: Profile, file: bool) -> Result<()> {
    // first: switching a new file to WAL takes its lock, and two connections that create one file
    // at the same time (two processes opening a new server catalog) must wait for it instead of
    // failing immediately with SQLITE_BUSY
    conn.busy_timeout(match profile {
        Profile::Inspect(wait) => wait,
        Profile::Writer(_)
        | Profile::Reader(_)
        | Profile::Copy
        | Profile::Catalog(_)
        | Profile::DemoBuild => BUSY_TIMEOUT,
    })?;
    let read_only = matches!(profile, Profile::Copy | Profile::Inspect(_));
    if file && !read_only {
        // journal_mode returns a row, so it is queried rather than executed
        let _mode: String = conn.query_row("PRAGMA journal_mode=WAL", [], |r| r.get(0))?;
        let synchronous = match profile {
            Profile::Writer(o) | Profile::Reader(o) | Profile::Catalog(o) => o.synchronous.pragma(),
            Profile::DemoBuild => "PRAGMA synchronous=OFF;",
            Profile::Copy | Profile::Inspect(_) => "",
        };
        conn.execute_batch(synchronous)?;
        let _limit: i64 = conn.query_row(
            &format!("PRAGMA journal_size_limit={JOURNAL_SIZE_LIMIT}"),
            [],
            |r| r.get(0),
        )?;
    }
    if file {
        // Read the pages of the file through a memory map instead of one `read` call each; the
        // connections of a database share the map.
        let _size: i64 =
            conn.query_row(&format!("PRAGMA mmap_size={MMAP_SIZE}"), [], |r| r.get(0))?;
    }
    conn.execute_batch("PRAGMA foreign_keys=ON; PRAGMA recursive_triggers=ON;")?;
    // The reads of the engine are `prepare_cached`: posting one document runs some hundred distinct
    // statements, the default of 16 would evict them all.
    conn.set_prepared_statement_cache_capacity(STATEMENT_CACHE);
    // The query planner stability guarantee: a plan never depends on the values bound to the
    // parameters.
    conn.set_db_config(DbConfig::SQLITE_DBCONFIG_ENABLE_QPSG, true)?;
    if matches!(profile, Profile::Reader(_)) {
        conn.execute_batch(QUERY_ONLY_ON)?;
    }
    Ok(())
}

/// What every connection gets after its pragmas: the statement profile, the identity and the commit
/// guard.
fn finish(conn: &mut Connection) -> Result<()> {
    crate::perf::install(conn)?;
    install_identity(conn)?;
    set_progress_interval(conn, PROGRESS_OPS)?;
    Ok(())
}

impl Synchronous {
    /// The pragma of the level.
    pub(crate) fn pragma(self) -> &'static str {
        match self {
            Synchronous::Normal => "PRAGMA synchronous=NORMAL;",
            Synchronous::Full => "PRAGMA synchronous=FULL;",
        }
    }
}

/// The counter of connection identities in the process ([`connection_id`]).
static NEXT_CONNECTION: AtomicU64 = AtomicU64::new(1);

thread_local! {
    /// The identities of the connections whose commits are currently forbidden on this thread
    /// ([`forbid_commits`]): the commit hook runs on the thread of the statement that commits.
    static NO_COMMIT: RefCell<Vec<u64>> = const { RefCell::new(Vec::new()) };
    /// The statement progress watchers of the connections on this thread ([`watch_progress`]): the
    /// progress handler runs on the thread of the statement.
    static WATCHERS: RefCell<Vec<Watcher>> = const { RefCell::new(Vec::new()) };
}

/// The number of SQLite VM instructions between two calls of a connection's progress handler
/// ([`watch_progress`]), unless [`set_progress_interval`] set another: ≈ 0,1 ms in a debug build on
/// x86 (a run of 1,9 million instructions takes ≈ 0,25 s). A call with no watcher only looks into
/// an empty list.
pub const PROGRESS_OPS: u32 = 1_000;

/// A watcher of the statement progress of one connection ([`watch_progress`]).
struct Watcher {
    /// The identity of the connection ([`connection_id`]).
    conn: u64,
    /// The token of the guard that removes the watcher.
    token: u64,
    /// It is called after at least this many VM instructions.
    every: u64,
    /// The instructions since its last call.
    ops: u64,
    f: Box<dyn FnMut() -> bool>,
}

/// The counter of watcher tokens ([`ProgressWatch`]).
static NEXT_WATCHER: AtomicU64 = AtomicU64::new(1);

/// A call of the progress handler of connection `id` after `interval` instructions: every watcher
/// of the connection whose count is reached is called; if any of them returns `true`, the statement
/// is interrupted (`SQLITE_INTERRUPT`). While a watcher runs a statement of another connection on
/// the thread (the reference units of the CPU measure), the watchers of that connection do not
/// tick.
fn progress_tick(id: u64, interval: u64) -> bool {
    WATCHERS.with(|w| {
        let Ok(mut watchers) = w.try_borrow_mut() else {
            return false;
        };
        let mut stop = false;
        for w in watchers.iter_mut().filter(|w| w.conn == id) {
            w.ops += interval;
            if w.ops >= w.every {
                w.ops = 0;
                stop |= (w.f)();
            }
        }
        stop
    })
}

/// Installs the progress handler of a connection the profile prepared ([`watch_progress`]) with
/// `ops` instructions between its calls: [`PROGRESS_OPS`] at preparation, finer for the CPU measure
/// of the tests (its unit of work). Does nothing for a connection the profile did not prepare.
pub fn set_progress_interval(conn: &mut Connection, ops: u32) -> rusqlite::Result<()> {
    let Some(id) = connection_id(conn) else {
        return Ok(());
    };
    let interval = u64::from(ops.max(1));
    conn.progress_handler(
        i32::try_from(ops.max(1)).unwrap_or(i32::MAX),
        Some(move || progress_tick(id, interval)),
    )
}

/// Calls `f` on the thread of a statement of `conn` after at least every `every` SQLite VM
/// instructions (see the module doc), until the guard is dropped. If `f` returns `true`, the
/// running statement is interrupted (`SQLITE_INTERRUPT`: an interrupted write rolls the whole
/// transaction back). `f` must not register or drop a watcher. Does nothing for a connection the
/// profile did not prepare (the guard is empty).
pub fn watch_progress(
    conn: &Connection,
    every: u64,
    f: impl FnMut() -> bool + 'static,
) -> ProgressWatch {
    let Some(id) = connection_id(conn) else {
        return ProgressWatch(None);
    };
    let token = NEXT_WATCHER.fetch_add(1, Ordering::Relaxed);
    WATCHERS.with(|w| {
        w.borrow_mut().push(Watcher {
            conn: id,
            token,
            every: every.max(1),
            ops: 0,
            f: Box::new(f),
        });
    });
    ProgressWatch(Some(token))
}

/// The guard of [`watch_progress`]: the watcher is called until it is dropped.
#[derive(Debug)]
#[must_use = "the watcher is called only while the guard lives"]
pub struct ProgressWatch(Option<u64>);

impl Drop for ProgressWatch {
    fn drop(&mut self) {
        if let Some(token) = self.0 {
            WATCHERS.with(|w| w.borrow_mut().retain(|w| w.token != token));
        }
    }
}

fn commits_forbidden(id: u64) -> bool {
    NO_COMMIT.with(|n| n.borrow().contains(&id))
}

/// The identity of the connection (`oblik_connection()`) and the commit hook of
/// [`forbid_commits`].
fn install_identity(conn: &mut Connection) -> rusqlite::Result<()> {
    let id = NEXT_CONNECTION.fetch_add(1, Ordering::Relaxed);
    conn.create_scalar_function(
        "oblik_connection",
        0,
        FunctionFlags::SQLITE_UTF8,
        move |_| Ok(i64::try_from(id).unwrap_or(i64::MAX)),
    )?;
    // `true` turns the commit into a rollback: a commit while the guard is alive would write into
    // the database what the call or its dry run must not keep
    conn.commit_hook(Some(move || commits_forbidden(id)))?;
    Ok(())
}

/// The identity of the connection: a number no other connection of the process has; `None` if the
/// profile did not prepare the connection.
pub fn connection_id(conn: &Connection) -> Option<u64> {
    conn.prepare_cached("SELECT oblik_connection()")
        .ok()?
        .query_row([], |r| r.get::<_, i64>(0))
        .ok()
        .and_then(|id| u64::try_from(id).ok())
}

/// Forbids commits on `conn` while the guard is alive (a call, a dry run, a savepoint): a commit is
/// turned into a rollback and its statement fails. Does nothing for a connection the profile did
/// not prepare.
pub fn forbid_commits(conn: &Connection) -> NoCommit {
    let id = connection_id(conn);
    if let Some(id) = id {
        NO_COMMIT.with(|n| n.borrow_mut().push(id));
    }
    NoCommit(id)
}

/// The guard of [`forbid_commits`].
#[derive(Debug)]
#[must_use = "commits are forbidden only while the guard lives"]
pub struct NoCommit(Option<u64>);

impl NoCommit {
    /// Whether the guard holds a connection (the profile prepared it).
    pub fn is_armed(&self) -> bool {
        self.0.is_some()
    }
}

impl Drop for NoCommit {
    fn drop(&mut self) {
        if let Some(id) = self.0 {
            NO_COMMIT.with(|n| {
                let mut n = n.borrow_mut();
                if let Some(at) = n.iter().rposition(|x| *x == id) {
                    n.remove(at);
                }
            });
        }
    }
}

/// Registers the program's SQL functions on a connection, once, when it is prepared (the engine
/// provides the list: `ukey`, `usearch`, `uwords`, `ulower`).
pub fn install_functions(conn: &Connection, functions: &[ScalarFn]) -> rusqlite::Result<()> {
    for f in functions {
        let call = f.f;
        conn.create_scalar_function(
            f.name,
            f.args,
            FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
            call,
        )?;
    }
    Ok(())
}

/// Installs the program's authorizer (the guard of the engine's tables) on a connection.
pub fn install_authorizer<F>(conn: &mut Connection, authorizer: F) -> rusqlite::Result<()>
where
    F: for<'r> FnMut(rusqlite::hooks::AuthContext<'r>) -> rusqlite::hooks::Authorization
        + Send
        + 'static,
{
    conn.authorizer(Some(authorizer))
}

/// Lifts the read-only mode of a connection (`query_only=OFF`) at the end of an engine read-only
/// window (`posting::ReadOnlyWindow`, `ReadOnlyPhase`). The engine's authorizer allows it only
/// inside the write scope of the platform: a module that called it would be rejected, just as it
/// would be for lifting the pragma itself.
pub fn lift_query_only(conn: &Connection) -> Result<()> {
    conn.execute_batch("PRAGMA query_only=OFF")?;
    Ok(())
}

/// Sets how long the connection waits for a busy file before `SQLITE_BUSY` (a checkpoint that must
/// wait for the readers sets a longer wait and then restores the usual one).
pub fn set_busy_timeout(conn: &Connection, wait: std::time::Duration) -> Result<()> {
    conn.busy_timeout(wait)?;
    Ok(())
}

/// Runs `f` with the triggers of the connection off and restores them afterwards, regardless of
/// what `f` returns (`SQLITE_DBCONFIG_ENABLE_TRIGGER`). This way the rows that triggers have
/// already written are applied again without being written twice (the trial writes carried between
/// the parts of a computation, `engine::platform::carry`).
pub fn without_triggers<R>(conn: &Connection, f: impl FnOnce() -> R) -> Result<R> {
    let was = conn.db_config(DbConfig::SQLITE_DBCONFIG_ENABLE_TRIGGER)?;
    conn.set_db_config(DbConfig::SQLITE_DBCONFIG_ENABLE_TRIGGER, false)?;
    let out = f();
    conn.set_db_config(DbConfig::SQLITE_DBCONFIG_ENABLE_TRIGGER, was)?;
    Ok(out)
}

/// Writes the format epoch of a new database (`PRAGMA user_version`): the migration runner writes
/// it and `crate::check_format` reads it.
pub fn set_user_version(conn: &Connection, version: i64) -> Result<()> {
    conn.execute_batch(&format!("PRAGMA user_version = {version}"))?;
    Ok(())
}

/// Turns the foreign key checks of the connection on or off. Only outside a transaction: inside one
/// the switch is a no-op.
pub fn set_foreign_keys(conn: &Connection, on: bool) -> Result<()> {
    conn.execute_batch(if on {
        "PRAGMA foreign_keys=ON;"
    } else {
        "PRAGMA foreign_keys=OFF;"
    })?;
    Ok(())
}

/// Turns off the waits for the disk (`synchronous=OFF`): for a scratch file that is thrown away
/// on a failure.
pub fn set_synchronous_off(conn: &Connection) -> Result<()> {
    conn.execute_batch("PRAGMA synchronous=OFF;")?;
    Ok(())
}

/// Sets the page cache of the connection to `kib` KiB (`PRAGMA cache_size`), so that a long write
/// transaction keeps its changed pages in memory instead of the WAL (the scratch database of
/// `ledgerd demo-image build`).
pub fn set_cache_size(conn: &Connection, kib: u32) -> Result<()> {
    conn.execute_batch(&format!("PRAGMA cache_size=-{kib};"))?;
    Ok(())
}

/// The statement that makes a connection read-only. It is the only text of the switch, so that a
/// test that counts the switches of a call (`engine` `read_only_windows`) can trace it.
pub const QUERY_ONLY_ON: &str = "PRAGMA query_only=ON";

/// Makes the connection read-only (`query_only`): every write statement fails.
pub fn set_query_only(conn: &Connection) -> Result<()> {
    conn.execute_batch(QUERY_ONLY_ON)?;
    Ok(())
}

/// Whether the connection is read-only (`query_only`: a reader, a window «only reading»).
pub fn is_query_only(conn: &Connection) -> Result<bool> {
    let on: i64 = conn.query_row("PRAGMA query_only", [], |r| r.get(0))?;
    Ok(on != 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_replace_of_a_row_a_guard_keeps_is_refused() {
        let conn = open_in_memory().expect("conn");
        conn.execute_batch(
            "CREATE TABLE t (id INTEGER PRIMARY KEY, v TEXT);
             CREATE TRIGGER t__trg_no_delete BEFORE DELETE ON t
             BEGIN SELECT RAISE(ABORT, 'не видаляється'); END;
             INSERT INTO t(id, v) VALUES (1, 'a');",
        )
        .expect("schema");
        let replace = conn.execute("INSERT OR REPLACE INTO t(id, v) VALUES (1, 'b')", []);
        assert!(replace.is_err(), "REPLACE passed the guard: {replace:?}");
        conn.execute(
            "INSERT INTO t(id, v) VALUES (1, 'b') ON CONFLICT DO NOTHING",
            [],
        )
        .expect("do nothing works");
        conn.execute("INSERT OR IGNORE INTO t(id, v) VALUES (1, 'b')", [])
            .expect("or ignore works");
        let v: String = conn
            .query_row("SELECT v FROM t WHERE id = 1", [], |r| r.get(0))
            .expect("row");
        assert_eq!(v, "a");
    }

    #[test]
    fn a_commit_under_the_guard_is_a_rollback() {
        let conn = open_in_memory().expect("conn");
        conn.execute_batch("CREATE TABLE t (n INTEGER)")
            .expect("table");
        {
            let _guard = forbid_commits(&conn);
            // autocommit: every statement is its own commit
            assert!(conn.execute("INSERT INTO t(n) VALUES (1)", []).is_err());
        }
        conn.execute("INSERT INTO t(n) VALUES (2)", [])
            .expect("after the guard");
        let n: i64 = conn
            .query_row("SELECT COUNT(*) FROM t", [], |r| r.get(0))
            .expect("count");
        assert_eq!(n, 1);
    }

    #[test]
    fn every_connection_has_its_own_identity() {
        let a = open_in_memory().expect("a");
        let b = open_in_memory().expect("b");
        let (a, b) = (connection_id(&a), connection_id(&b));
        assert!(a.is_some() && b.is_some() && a != b);
    }

    #[test]
    fn a_window_reads_only_while_it_lives() {
        let conn = open_in_memory().expect("conn");
        conn.execute_batch("CREATE TABLE t (n INTEGER)")
            .expect("table");
        set_query_only(&conn).expect("window");
        assert!(is_query_only(&conn).expect("mode"));
        assert!(conn.execute("INSERT INTO t(n) VALUES (1)", []).is_err());
        lift_query_only(&conn).expect("lift");
        conn.execute("INSERT INTO t(n) VALUES (1)", [])
            .expect("after the window");
    }
}
