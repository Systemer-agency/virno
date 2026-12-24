//! The change feed of a database: the table `sys_core_change_feed` in the core's base schema, one
//! row per committed change. It replaces the WebSocket `notify.changed`: a client polls
//! `changes.since {cursor}` ([`since`]) and gets the changes that any server process committed
//! after its cursor.
//!
//! * **Who writes.** The dispatcher, in a call's transaction, right before the commit: one row for
//!   every [`Change`] of the call with its author (`App::call_as`). Nothing is written for a
//!   `dryRun`, a failed call (its transaction, rows included, is rolled back), a read call or an
//!   `x-effect: NONE` call (`payroll.preview`, `*_fill`: nothing is saved), a call that changed no
//!   row, or the methods of the demo data module ([`App::is_seeding_method`]), because a seeded
//!   database must be identical every time (the snapshot of the demo databases). The server records
//!   its own changes to a database with [`App::record_changes`] (`"*"` after a reset) and
//!   [`App::record_base_replaced`] (a restored or imported file: a new generation and `"*"`).
//! * **Order.** `seq` is assigned under the database write lock (`BEGIN IMMEDIATE`), so `seq` order
//!   is commit order: a reader that has seen `seq` N will never see a smaller one appear later, and
//!   a cursor never skips a change.
//! * **Purge** ([`purge`]): rows older than [`KEEP_HOURS`] and rows beyond the last [`KEEP_ROWS`]
//!   are removed as a prefix of the feed, once per [`PURGE_EVERY`] changes of this database (in the
//!   write transaction of the call that wrote the last of them). The highest purged `seq` is kept
//!   in `sys_core_base_meta` ([`PURGED`]): a cursor below it has missed changes, and
//!   `changes.since` returns `reset: true`.

use rusqlite::{Connection, OptionalExtension};
use serde::Serialize;

use crate::app::App;
use crate::ctx::{Actor, Change, ChangeAuthor};
use crate::error::{Error, Result};
use crate::platform::write_guard::platform_write;

/// The rows older than this many hours are purged.
pub const KEEP_HOURS: i64 = 24;

/// At most this many last rows are kept.
pub const KEEP_ROWS: i64 = 10_000;

/// The purge runs once per this many changes: in the call that writes a `seq` divisible by it. The
/// feed itself is the counter, so the work of a call depends only on its database: neither on the
/// other databases of the process nor on its restart.
pub const PURGE_EVERY: i64 = 100;

/// `changes.since` answers `reset: true` instead of more changes than this.
pub const MAX_CHANGES: usize = 500;

/// The `sys_core_base_meta` key that holds the highest purged `seq` (absent if nothing has been
/// purged).
pub const PURGED: &str = "change_feed_purged";

fn stamp(t: chrono::DateTime<chrono::Utc>) -> String {
    crate::Stamp::at(t).to_string()
}

/// Writes a row for every change in the transaction of `conn`, with the change's author (`by`) or,
/// if it has none, `author`. Purges the feed once every [`PURGE_EVERY`] changes.
pub(crate) fn record(conn: &Connection, changes: &[Change], author: &ChangeAuthor) -> Result<()> {
    if changes.is_empty() {
        return Ok(());
    }
    let at = stamp(crate::Stamp::now().moment());
    let due = platform_write(|| -> Result<bool> {
        let mut due = false;
        // Prepared and dropped inside the flag: the platform never caches a write (write_guard).
        let mut stmt = conn.prepare(
            "INSERT INTO sys_core_change_feed(at, entity, entity_id, action, user_id, user_name, session_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7) RETURNING seq",
        )?;
        for c in changes {
            // saturate: a change without its own author is attributed to the operation's author
            let by = c.by.as_ref().unwrap_or(author);
            let seq: i64 = stmt.query_row(
                rusqlite::params![
                    at,
                    c.entity,
                    c.id,
                    c.action,
                    by.user_id.to_string(),
                    by.name,
                    by.session_id,
                ],
                |r| r.get(0),
            )?;
            due |= seq % PURGE_EVERY == 0;
        }
        Ok(due)
    })?;
    if due {
        purge(conn, crate::Stamp::now().moment())?;
    }
    Ok(())
}

/// Purges the feed as of `now` ([`KEEP_HOURS`], [`KEEP_ROWS`]); returns the number of rows deleted.
pub fn purge(conn: &Connection, now: chrono::DateTime<chrono::Utc>) -> Result<usize> {
    purge_with(
        conn,
        &stamp(now - chrono::Duration::hours(KEEP_HOURS)),
        KEEP_ROWS,
    )
}

/// Deletes the feed prefix up to the newest row that is older than `cutoff` (an ISO-8601 UTC
/// timestamp, like `at`) or beyond the last `keep` rows, whichever reaches further, and records the
/// highest deleted `seq` ([`PURGED`]). It deletes a prefix rather than every old row, so a clock
/// that went back between two processes leaves no gap a cursor could fall into.
pub fn purge_with(conn: &Connection, cutoff: &str, keep: i64) -> Result<usize> {
    let by_age: Option<i64> = conn
        .prepare_cached("SELECT MAX(seq) FROM sys_core_change_feed WHERE at < ?1")?
        .query_row([cutoff], |r| r.get(0))?;
    let by_count: Option<i64> = conn
        .prepare_cached("SELECT MAX(seq) - ?1 FROM sys_core_change_feed")?
        .query_row([keep], |r| r.get(0))?;
    // saturate: with no changes kept, the purge bound is 0
    let through = by_age.into_iter().chain(by_count).max().unwrap_or(0);
    if through <= 0 {
        return Ok(0);
    }
    let deleted = platform_write(|| -> rusqlite::Result<usize> {
        conn.execute(
            "DELETE FROM sys_core_change_feed WHERE seq <= ?1",
            [through],
        )
    })?;
    if deleted > 0 {
        crate::platform::base_meta::put(conn, PURGED, &through.to_string())?;
    }
    Ok(deleted)
}

/// The `sys_core_base_meta` key that counts the committed calls that changed database rows without
/// naming a change (absent if none). The feed has no rows for them, so the database artifact marks
/// (`platform::artifacts::FeedMarks`) count them here: a write moves the mark no matter what it
/// declared.
pub const UNDECLARED: &str = "change_feed_undeclared";

/// Counts a kept call that changed rows without naming a change ([`UNDECLARED`]), in its
/// transaction.
pub(crate) fn record_undeclared(conn: &Connection) -> Result<()> {
    crate::platform::base_meta::count_up(conn, UNDECLARED)
}

/// How many kept calls changed rows without naming a change ([`UNDECLARED`]).
pub fn undeclared(conn: &Connection) -> Result<i64> {
    meta_count(conn, UNDECLARED)
}

/// The highest purged `seq` (0 if nothing has been purged).
pub fn purged(conn: &Connection) -> Result<i64> {
    meta_count(conn, PURGED)
}

/// The number stored under `key` in `sys_core_base_meta`: 0 if absent (nothing counted yet). A
/// non-numeric value means a damaged database and is an error, not a restart of the count: an
/// artifact mark that moved back would return a cached response from an older state of the
/// database.
fn meta_count(conn: &Connection, key: &str) -> Result<i64> {
    let v: Option<String> = conn
        .prepare_cached("SELECT value FROM sys_core_base_meta WHERE key = ?1")?
        .query_row([key], |r| r.get(0))
        .optional()?;
    match v {
        None => Ok(0),
        Some(v) => v
            .trim()
            .parse()
            .map_err(|_| Error::internal(format!("«{key}» у sys_core_base_meta не є числом: {v}"))),
    }
}

/// The cursor of the newest change: the highest `seq` written, whether still stored or purged; 0
/// for a database without changes.
pub fn head(conn: &Connection) -> Result<i64> {
    let last: Option<i64> = conn
        .prepare_cached("SELECT MAX(seq) FROM sys_core_change_feed")?
        .query_row([], |r| r.get(0))?;
    // saturate: an empty feed has the cursor 0 (or that of the purge)
    Ok(last.unwrap_or(0).max(purged(conn)?))
}

// One feed change as `changes.since` returns it: `entity` is `Change.entity` (`*` means the whole
// database), and `by` is absent for a row without an author (the author type is `FeedAuthor`).
// These types have no doc comments on purpose: doc comments would go into `rpc.discover`, which is
// at its size budget.
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FeedChange {
    #[serde(skip)]
    pub seq: i64,
    pub entity: String,
    pub id: String,
    pub action: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub by: Option<FeedAuthor>,
}

#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FeedAuthor {
    pub user_id: String,
    pub name: String,
    pub session_id: Option<String>,
}

/// The changes after `cursor`.
#[derive(Debug, Clone, PartialEq)]
pub enum Since {
    /// The changes after the cursor, oldest first, and the new cursor.
    Changes {
        changes: Vec<FeedChange>,
        cursor: i64,
    },
    /// The feed cannot resume from this cursor: it predates the last purge, is ahead of the feed (a
    /// different database), or is more than `limit` changes behind. The client starts over from
    /// `cursor`.
    Reset { cursor: i64 },
}

/// The changes after `cursor`, at most `limit` of them (more is [`Since::Reset`]).
pub fn since(conn: &Connection, cursor: i64, limit: usize) -> Result<Since> {
    let head = head(conn)?;
    if cursor > head || cursor < purged(conn)? {
        return Ok(Since::Reset { cursor: head });
    }
    let mut stmt = conn.prepare_cached(
        "SELECT seq, entity, entity_id, action, user_id, user_name, session_id
         FROM sys_core_change_feed WHERE seq > ?1 ORDER BY seq LIMIT ?2",
    )?;
    // One more than `limit` tells that the client is too far behind.
    let fetch = i64::try_from(limit)
        // saturate: a limit above i64 is refused just below (ok_or_else)
        .ok()
        .and_then(|n| n.checked_add(1))
        .ok_or_else(|| Error::internal(format!("Ліміт стрічки змін {limit} поза межами")))?;
    let rows = stmt.query_map(rusqlite::params![cursor, fetch], |r| {
        let user_id: Option<String> = r.get(4)?;
        let name: Option<String> = r.get(5)?;
        let session_id: Option<String> = r.get(6)?;
        Ok(FeedChange {
            seq: r.get(0)?,
            entity: r.get(1)?,
            id: r.get(2)?,
            action: r.get(3)?,
            by: user_id.map(|user_id| FeedAuthor {
                user_id,
                // saturate: an author without a name shows it empty
                name: name.unwrap_or_default(),
                session_id,
            }),
        })
    })?;
    let changes = rows.collect::<rusqlite::Result<Vec<_>>>()?;
    if changes.len() > limit {
        return Ok(Since::Reset { cursor: head });
    }
    // saturate: without changes the cursor stays
    let cursor = changes.last().map_or(cursor, |c| c.seq);
    Ok(Since::Changes { changes, cursor })
}

impl App {
    /// Whether a call of `method` seeds demo data, that is, whether it is a method of the module
    /// that declares the seeder (the `DemoMethods` extension point: `demo.seed`, `demo.extend`).
    /// Such a call writes nothing to the feed (see the module docs).
    pub fn is_seeding_method(&self, method: &str) -> bool {
        let Some((seed, _)) = self.demo_methods() else {
            return false;
        };
        match (self.rpc_method(seed), self.rpc_method(method)) {
            (Some(s), Some(m)) => s.ext().module == m.ext().module,
            _ => false,
        }
    }

    /// Records database changes that the server made outside the dispatcher (`"*"` after
    /// `infobase.reset`, the end of a session …) on behalf of `actor`: in the transaction of `conn`
    /// if one is open, otherwise in a new one under the write lock.
    pub fn record_changes(
        &self,
        conn: &mut Connection,
        actor: &Actor,
        changes: &[Change],
    ) -> Result<()> {
        crate::platform::acting::refuse_in_module_code("App::record_changes")?;
        let author = ChangeAuthor::from(actor);
        store::with_immediate(conn, |conn| record(conn, changes, &author))
    }

    /// Call after the database file has been replaced (restored from a copy or imported). In one
    /// transaction, gives the database a new generation
    /// ([`crate::platform::base_meta::renew_generation`], so every client polling the feed starts
    /// over) and records `"*"` with `action` (`restored`, `imported`). Returns the new generation.
    pub fn record_base_replaced(
        &self,
        conn: &mut Connection,
        actor: &Actor,
        action: &str,
    ) -> Result<String> {
        crate::platform::acting::refuse_in_module_code("App::record_base_replaced")?;
        let author = ChangeAuthor::from(actor);
        store::with_immediate(conn, |conn| {
            let generation = crate::platform::base_meta::renew_generation(conn)?;
            record(conn, &[Change::new("*", "", action)], &author)?;
            Ok(generation)
        })
    }
}
