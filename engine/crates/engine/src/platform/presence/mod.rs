//! Presence: who has which document or catalog item open, to view or to edit. It is a hint for the
//! others («Також відкрито: Олег Петренко»), never a lock.
//!
//! **Ephemeral state lives in the memory of the process, not in the client's database**: the board
//! of the process ([`PresenceBoard::process`]) keeps a mark per login session of each database,
//! keyed by the generation of the database (`sys_core_base_meta`). A reset or a restored copy is
//! another generation, and the marks of the old one are not seen. Nothing is written to the
//! database: an open tab does not write into it every 10 s, and `presence.set` runs on a read
//! connection. SQLite has one process per database; after a restart of the server the board is
//! empty and fills again with the next heartbeat of every open window, within 10 s.
//!
//! * `presence.set {object?, mode}` ([`PresenceSet`]) sets the mark of the caller's session, or
//!   removes it without `object`. The client sends it when the open object changes, every 10 s
//!   while its window is shown and when its window comes back to the front, and sends
//!   `presence.set {}` when its page goes away; a hidden tab sends no heartbeat (`ChangePoller`). A
//!   mark lives [`TTL_SECS`] after its last update.
//! * `changes.since {watch}` reads it for the objects it watches ([`of_objects`]): the sessions
//!   still open in the database, by the names of their users.
//! * When a session ends, the server removes its mark ([`remove_session`], [`remove_ended`]).

/// The client's heartbeat interval and the lifetime of a row, in seconds ([`HEARTBEAT_SECS`],
/// [`TTL_SECS`]). The literals are written once, for both the constants and the description of
/// `presence.set` (`concat!` takes only literals), so the text the API publishes matches the code.
macro_rules! heartbeat_secs {
    () => {
        10
    };
}
macro_rules! ttl_secs {
    () => {
        30
    };
}

mod set;

pub use set::{PresenceSet, PresenceSetInput};

/// What a window of a session does with the object it has open (`presence.set {mode}`, the session
/// marks).
#[derive(Debug, Clone, Copy, PartialEq, Eq, crate::CodeEnum)]
pub enum PresenceMode {
    /// The object is open to look at.
    #[value(code = "view", label = "Перегляд")]
    View,
    /// The object is open for editing.
    #[value(code = "edit", label = "Редагування")]
    Edit,
}

crate::labelled_codes!(PresenceMode, "PresenceMode");

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, OnceLock};

use chrono::{DateTime, Utc};
use rusqlite::{Connection, OptionalExtension};
use serde::Serialize;

use crate::app::CoreBuilder;
use crate::error::Result;

/// A mark lives this many seconds after its last update: three heartbeats of the client (10 s), so
/// a window that disappears without notice stops being named within half a minute.
pub const TTL_SECS: i64 = ttl_secs!();

/// The client sends its presence this often while its window is shown (it repeats the server's
/// pace: `ChangePoller.presenceInterval` of the Flutter client).
pub const HEARTBEAT_SECS: i64 = heartbeat_secs!();

pub(crate) fn register(app: &mut CoreBuilder<'_>) {
    app.usecase(PresenceSet);
}

/// What one session has open.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Mark {
    object: String,
    mode: String,
    at: DateTime<Utc>,
}

/// Presence for the databases of a process: database generation → session → its mark.
#[derive(Debug, Default)]
pub struct PresenceBoard {
    bases: Mutex<HashMap<String, HashMap<String, Mark>>>,
}

impl PresenceBoard {
    /// The board of this process.
    pub fn process() -> &'static PresenceBoard {
        static BOARD: OnceLock<PresenceBoard> = OnceLock::new();
        BOARD.get_or_init(PresenceBoard::default)
    }

    fn bases(&self) -> MutexGuard<'_, HashMap<String, HashMap<String, Mark>>> {
        // Whole statements under the lock: a poisoned map is whole.
        self.bases.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Sets the mark of `session` in the database of generation `generation` (`None` removes it),
    /// and drops the marks of all databases that are older than [`TTL_SECS`] at `now`.
    pub fn set(
        &self,
        generation: &str,
        session: &str,
        object: Option<&str>,
        mode: &str,
        now: DateTime<Utc>,
    ) {
        let mut bases = self.bases();
        let cutoff = cutoff(now);
        bases.retain(|_, marks| {
            marks.retain(|_, m| m.at >= cutoff);
            !marks.is_empty()
        });
        match object {
            None => {
                if let Some(marks) = bases.get_mut(generation) {
                    marks.remove(session);
                }
            }
            Some(object) => {
                bases.entry(generation.to_string()).or_default().insert(
                    session.to_string(),
                    Mark {
                        object: object.to_string(),
                        mode: mode.to_string(),
                        at: now,
                    },
                );
            }
        }
    }

    /// The live marks of the database of generation `generation` at `now`, by session.
    fn live(&self, generation: &str, now: DateTime<Utc>) -> Vec<(String, Mark)> {
        let cutoff = cutoff(now);
        let mut out: Vec<(String, Mark)> = self
            .bases()
            .get(generation)
            .map(|marks| {
                marks
                    .iter()
                    .filter(|(_, m)| m.at >= cutoff)
                    .map(|(s, m)| (s.clone(), m.clone()))
                    .collect()
            })
            // saturate: a database that nobody marked has no live marks
            .unwrap_or_default();
        out.sort_by(|a, b| a.0.cmp(&b.0));
        out
    }

    /// Removes the marks of the sessions of `generation` that `keep` rejects.
    fn retain(&self, generation: &str, keep: impl Fn(&str) -> bool) {
        if let Some(marks) = self.bases().get_mut(generation) {
            marks.retain(|s, _| keep(s));
        }
    }

    /// The number of marks on the board (for tests: nothing stays forever).
    pub fn len(&self) -> usize {
        self.bases().values().map(HashMap::len).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

fn cutoff(now: DateTime<Utc>) -> DateTime<Utc> {
    now - chrono::Duration::seconds(TTL_SECS)
}

/// The key of the database of `conn` on the board: its generation. A database without
/// `sys_core_base_meta` (an older version, whose sessions the server ends before it replaces the
/// file) has no marks.
fn generation_of(conn: &Connection) -> Result<Option<String>> {
    if !store::table_exists(conn, crate::platform::storage::tables::BASE_META)? {
        return Ok(None);
    }
    Ok(conn
        .prepare_cached("SELECT value FROM sys_core_base_meta WHERE key = 'generation'")?
        .query_row([], |r| r.get(0))
        .optional()?)
}

/// Records what session `session_id` of the database of `conn` has open as of `now` (`None`:
/// nothing). Reads the database and writes nothing to it.
pub fn set(
    conn: &Connection,
    session_id: &str,
    object: Option<&str>,
    mode: &str,
    now: DateTime<Utc>,
) -> Result<()> {
    if let Some(g) = generation_of(conn)? {
        PresenceBoard::process().set(&g, session_id, object, mode, now);
    }
    Ok(())
}

/// Removes the mark of a session that ended (logout, an ended or expired session, a disabled
/// user).
pub fn remove_session(conn: &Connection, session_id: &str) -> Result<()> {
    if let Some(g) = generation_of(conn)? {
        PresenceBoard::process().retain(&g, |s| s != session_id);
    }
    Ok(())
}

/// Removes the marks of all sessions that are no longer open (`sys_core_auth_sessions.ended_at` is
/// set, or there is no such session), for use after the server ends the sessions of a database all
/// together.
pub fn remove_ended(conn: &Connection) -> Result<()> {
    let Some(g) = generation_of(conn)? else {
        return Ok(());
    };
    let open: std::collections::HashSet<String> = conn
        .prepare_cached("SELECT id FROM sys_core_auth_sessions WHERE ended_at IS NULL")?
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    PresenceBoard::process().retain(&g, |s| open.contains(s));
    Ok(())
}

/// What one live session has open ([`live`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionPresence {
    pub session_id: String,
    pub object: String,
    pub mode: String,
}

/// What each session of the database of `conn` has open as of `now` (the marks updated within
/// [`TTL_SECS`]), by session: for the server's «Хто працює» (`session.list`, `editing`).
pub fn live(conn: &Connection, now: DateTime<Utc>) -> Result<Vec<SessionPresence>> {
    let Some(g) = generation_of(conn)? else {
        return Ok(Vec::new());
    };
    Ok(PresenceBoard::process()
        .live(&g, now)
        .into_iter()
        .map(|(session_id, m)| SessionPresence {
            session_id,
            object: m.object,
            mode: m.mode,
        })
        .collect())
}

#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PresenceUser {
    pub user_id: String,
    pub name: String,
    pub session_id: String,
    pub mode: String,
}

// The users who have one watched object open: `object` as requested (`document:<id>`,
// `catalog:<id>` or the bare id), `users`: every live session that has it open (empty if nobody),
// by name; `mode`: `view` or `edit`. These types have no doc comments: they go into `rpc.discover`,
// which is at its size budget.
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ObjectPresence {
    pub object: String,
    pub users: Vec<PresenceUser>,
}

/// The presence for every object of `watch`, in its order, as of `now`: the sessions whose mark was
/// updated within [`TTL_SECS`] and that are still open in the database (`ended_at IS NULL`, the
/// user enabled). A watched value matches the `object` of `presence.set` (`document:<id>`) or its
/// id alone.
pub fn of_objects(
    conn: &Connection,
    watch: &[String],
    now: DateTime<Utc>,
) -> Result<Vec<ObjectPresence>> {
    let marks = match generation_of(conn)? {
        Some(g) if !watch.is_empty() => PresenceBoard::process().live(&g, now),
        _ => Vec::new(),
    };
    // The users of the sessions with a mark, read once.
    let mut who: HashMap<String, Option<(String, String)>> = HashMap::new();
    let mut stmt = conn.prepare_cached(
        "SELECT s.user_id, u.name FROM sys_core_auth_sessions s
         JOIN pri_core_users u ON u.id = s.user_id AND u.disabled = 0
         WHERE s.id = ?1 AND s.ended_at IS NULL",
    )?;
    for (session, _) in &marks {
        let person = stmt
            .query_row([session], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?;
        who.insert(session.clone(), person);
    }
    let mut out = Vec::with_capacity(watch.len());
    for object in watch {
        let mut users: Vec<PresenceUser> = marks
            .iter()
            .filter(|(_, m)| {
                m.object == *object || m.object.split_once(':').is_some_and(|(_, id)| id == object)
            })
            .filter_map(|(session, m)| {
                let (user_id, name) = who.get(session)?.clone()?;
                Some(PresenceUser {
                    user_id,
                    name,
                    session_id: session.clone(),
                    mode: m.mode.clone(),
                })
            })
            .collect();
        users.sort_by_cached_key(|u| (crate::catalog::uk_sort_key(&u.name), u.session_id.clone()));
        out.push(ObjectPresence {
            object: object.clone(),
            users,
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// After a restart the board of the new process is empty, and the first heartbeat of a shown
    /// window (every 10 s, `ChangePoller.presenceInterval`) restores its mark, so presence is back
    /// within 10 s; a mark that is not renewed expires after [`TTL_SECS`].
    #[test]
    fn the_presence_comes_back_with_the_first_heartbeat_after_a_restart() {
        let now = Utc::now();
        let before = PresenceBoard::default();
        before.set("g1", "s1", Some("document:x"), "edit", now);
        assert_eq!(before.live("g1", now).len(), 1);
        // The restart: a new process, a new board.
        let after = PresenceBoard::default();
        assert!(after.is_empty(), "nothing is kept past the process");
        let heartbeat = now + chrono::Duration::seconds(10);
        after.set("g1", "s1", Some("document:x"), "edit", heartbeat);
        let live = after.live("g1", heartbeat);
        assert_eq!(live.len(), 1);
        assert_eq!(live[0].1.mode, "edit");
        // Another generation (a reset, a restored copy) does not see it.
        assert!(after.live("g2", heartbeat).is_empty());
        // Not renewed: gone after its 30 s.
        let later = heartbeat + chrono::Duration::seconds(TTL_SECS + 1);
        assert!(after.live("g1", later).is_empty());
    }
}
