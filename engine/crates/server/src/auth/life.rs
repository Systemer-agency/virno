//! The life of tokens in this process: the memory of the tokens found live a moment ago
//! ([`LiveTokens`]) and the only writer of the sessions of a database ([`TokenLifeTx`]).
//!
//! * **What may end a token** is reported by the writer that writes it
//!   (`engine::platform::token_life::note`): sessions here, users and agent tokens in
//!   `engine::platform::users`, roles in `engine::platform::access::store` ([`TOKEN_LIFE`]). There
//!   is no trigger: the behaviour of a write is the code of its writer.
//! * **After the commit.** A scope that encloses the transaction watches each write: every
//!   connection lease of the pool (`crate::pool::BasePool`, [`LiveTokens::watching`]: the only
//!   boundary) or the transaction of [`LiveTokens::write`]. The memory is cleared when that scope
//!   ends, after the commit, so a check that read the row before the commit cannot leave the token
//!   remembered after it. On a database the server serves, a write outside any scope is rejected
//!   (`engine::platform::token_life::require_scope`).
//! * **A check racing a write.** A check takes a [`LiveTicket`] before its first read, and what it
//!   found is kept only if the memory has not been cleared since ([`LiveTokens::note`]). So once a
//!   write that ended a token has committed and its scope has ended, no check that began before is
//!   remembered, and every check that begins after reads the committed row.
//! * Another process on the same data directory does not clear this memory: a token it ended counts
//!   as live here for at most `LIVE_FOR`, and every call still checks its session in its database.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use engine::Error;
use engine::kernel::Id;
use engine::platform::token_life;
use engine::storage::{Table, tables};
use rusqlite::{Connection, OptionalExtension, params};

use super::{Base, Caller, LiveVerdict, SessionInfo};

/// The database tables where a write may end a token, each with the columns that can ([`Ends`]) and
/// its only writer, which reports it (`engine::platform::token_life::note`): an ended session, a
/// revoked agent token, a user disabled, deleted or given another password, changed roles. The
/// other columns are written on every use (`last_seen_at`, `last_used_at`, `last_login_at`) or hold
/// values that end nothing; a new row of a user, a session or an agent token ends nothing either. A
/// test checks every table of the users, sessions, tokens and roles of a database, and every column
/// of these, against this list, finds their SQL writes only in their writers, and ends a token
/// through every writer
/// (`without_session::every_way_a_token_dies_clears_the_memory_of_the_live_ones`).
pub const TOKEN_LIFE: &[TokenLife] = &[
    TokenLife {
        table: tables::USERS,
        ends: Ends::Of(&["kind", "password_hash", "password_change", "disabled"]),
        writer: "engine/src/platform/users.rs",
    },
    TokenLife {
        table: tables::AUTH_SESSIONS,
        ends: Ends::Of(&["token_hash", "user_id", "ended_at"]),
        writer: "server/src/auth/life.rs",
    },
    TokenLife {
        table: tables::AGENT_TOKENS,
        ends: Ends::Of(&["user_id", "secret_hash", "access", "revoked_at"]),
        writer: "engine/src/platform/users.rs",
    },
    TokenLife {
        table: tables::ACCESS_ROLES,
        ends: Ends::Any,
        writer: "engine/src/platform/access/store.rs",
    },
    TokenLife {
        table: tables::ACCESS_USER_ROLES,
        ends: Ends::Any,
        writer: "engine/src/platform/access/store.rs",
    },
    TokenLife {
        table: tables::ACCESS_ROLE_GRANTS,
        ends: Ends::Any,
        writer: "engine/src/platform/access/store.rs",
    },
    TokenLife {
        table: tables::ACCESS_ROLE_INCLUDES,
        ends: Ends::Any,
        writer: "engine/src/platform/access/store.rs",
    },
];

/// One table of [`TOKEN_LIFE`].
#[derive(Debug, Clone, Copy)]
pub struct TokenLife {
    pub table: Table,
    /// The columns whose write may end a token.
    pub ends: Ends,
    /// The source file of its single writer, relative to `engine/crates/`.
    pub writer: &'static str,
}

/// The columns of a table of [`TOKEN_LIFE`] whose write may end a token.
#[derive(Debug, Clone, Copy)]
pub enum Ends {
    /// Any write to the table (a role, its grants, the roles of a user).
    Any,
    /// A write to these columns, or the deletion of a row.
    Of(&'static [&'static str]),
}

/// At most this many tokens are remembered live (only live sessions get there: an invalid token
/// never does).
const LIVE_MAX: usize = 4096;

/// The key of the live-token memory, in its own module so that nothing else can build one. It is
/// made only from a [`Base`], which only the token grammar yields (`super::bearer`), and the rest
/// of the token. A token of database A with database B written in front is a different key, so what
/// was found about A's token never spares the check before the queue of B.
mod key {
    use super::Base;

    #[derive(Debug, Clone, PartialEq, Eq, Hash)]
    #[repr(transparent)]
    pub(in crate::auth) struct LiveKey(String);

    impl LiveKey {
        /// SHA-256 of `<base> \0 <the rest of the token>`: no database id contains `\0`.
        pub(in crate::auth) fn new(base: Base<'_>, rest: &str) -> LiveKey {
            LiveKey(crate::auth::sha256_hex(&format!(
                "{}\0{rest}",
                base.as_str()
            )))
        }
    }
}

pub(super) use key::LiveKey;

/// One token of the memory: when it was found live and its verdict.
#[derive(Debug, Clone, Copy)]
struct Live {
    at: Instant,
    verdict: LiveVerdict,
}

impl Live {
    /// Whether the entry still counts: younger than `live` and, for a delegated token, its term not
    /// yet over at `now` (seconds of the Unix epoch), that is, `min(live, the rest of the term)`.
    fn fresh(&self, live: Duration, now: u64) -> bool {
        self.at.elapsed() < live && self.verdict.expires.is_none_or(|e| now < e)
    }
}

/// The tokens this process found live a moment ago, by [`LiveKey`], and the number of times the
/// memory was cleared (the epoch of [`LiveTicket`]). It does not check calls: every call still
/// checks its session in its database, and only the check before the queue of a message is skipped.
/// It is a handle: its clones share one memory (a write through the queue of a database clears it
/// too).
#[derive(Debug, Clone, Default)]
pub struct LiveTokens(Arc<Mutex<Memory>>);

#[derive(Debug, Default)]
struct Memory {
    epoch: u64,
    live: HashMap<LiveKey, Live>,
    /// The offset of the session clock from real time, in seconds (a test of the idle limit moves
    /// it instead of waiting: [`LiveTokens::set_clock_offset`]).
    #[cfg(feature = "test-clock")]
    clock_offset: i64,
}

/// The memory epoch in which a token check began, taken before its first read
/// ([`LiveTokens::ticket`]): what the check found is remembered only in the same epoch. Only this
/// module creates it, so nothing is remembered live without a check that took one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LiveTicket(Option<u64>);

impl LiveTokens {
    /// The session clock, which gives session times (`created_at`, `last_seen_at`, `ended_at`) and
    /// how long a session has been idle. It is the machine clock, shifted by the offset of a test
    /// with the `test-clock` feature ([`Self::set_clock_offset`]), so a test of the idle limit
    /// judges the rule, not how long its calls took on a loaded machine. There is one per pool: the
    /// checks (`super::AuthService`) and the session writer read the same clock.
    pub(crate) fn clock(&self) -> chrono::DateTime<chrono::Utc> {
        #[cfg(feature = "test-clock")]
        {
            let offset = self.lock().clock_offset;
            crate::clock::now() + chrono::TimeDelta::seconds(offset)
        }
        #[cfg(not(feature = "test-clock"))]
        {
            crate::clock::now()
        }
    }

    /// Offsets the session clock by `seconds` from real time (feature `test-clock`).
    #[cfg(feature = "test-clock")]
    pub fn set_clock_offset(&self, seconds: i64) {
        self.lock().clock_offset = seconds;
    }

    /// The current time by the session clock, formatted as the server writes it into the database.
    pub(crate) fn now(&self) -> String {
        super::stamp(self.clock())
    }

    fn lock(&self) -> MutexGuard<'_, Memory> {
        self.0.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// A ticket for a check that is about to read its session on `conn`. Inside an open transaction
    /// the read may see a snapshot older than the ticket, so such a check is not remembered.
    pub(super) fn ticket(&self, conn: &Connection) -> LiveTicket {
        if !conn.is_autocommit() {
            return LiveTicket(None);
        }
        LiveTicket(Some(self.lock().epoch))
    }

    /// Remembers that the check of `ticket` found the token of `key` live with `verdict`, unless
    /// the memory was cleared since the check began (a write that may have ended it committed
    /// meanwhile).
    pub(super) fn note(
        &self,
        ticket: LiveTicket,
        key: LiveKey,
        verdict: LiveVerdict,
        live: Duration,
    ) {
        let mut m = self.lock();
        if ticket.0 != Some(m.epoch) {
            return;
        }
        if m.live.len() >= LIVE_MAX {
            m.live.retain(|_, l| l.fresh(live, channel::unix_now()));
            if m.live.len() >= LIVE_MAX {
                m.live.clear();
            }
        }
        m.live.insert(
            key,
            Live {
                at: Instant::now(),
                verdict,
            },
        );
    }

    /// What was found for the token of `key` less than `live` ago, if nothing may have ended it
    /// since.
    pub(super) fn verdict(&self, key: &LiveKey, live: Duration) -> Option<LiveVerdict> {
        self.lock()
            .live
            .get(key)
            .filter(|l| l.fresh(live, channel::unix_now()))
            .map(|l| l.verdict)
    }

    /// Forgets the token of `key` as live: it gave no live session.
    pub(super) fn forget(&self, key: &LiveKey) {
        self.lock().live.remove(key);
    }

    /// Clears the memory because a write that may have ended a token has committed (or a database
    /// file was rewritten): no token counts as live until a call with it checks its session again,
    /// and no check that began earlier is remembered.
    pub fn changed(&self) {
        let mut m = self.lock();
        m.epoch = m.epoch.wrapping_add(1);
        m.live.clear();
    }

    /// Runs `f`, a connection lease of a database (all its transactions begin and end inside it),
    /// and then clears the memory if a write in it may have ended a token
    /// (`engine::platform::token_life`).
    pub fn watching<T>(&self, f: impl FnOnce() -> T) -> T {
        self.scope(f)
    }

    /// Runs `f` in a scope of `token_life::watch` and then clears the memory if a write in it may
    /// have ended a token. A panic through the scope clears it too: a write of the lease may have
    /// committed before the panic, and what the scope saw is lost in the unwinding.
    fn scope<R>(&self, f: impl FnOnce() -> R) -> R {
        let unwinding = ClearOnUnwind(self);
        let (value, ended) = token_life::watch(f);
        std::mem::forget(unwinding);
        if ended.0 {
            self.changed();
        }
        value
    }

    /// Runs `body` with the session writer on `conn` in one transaction (a savepoint inside an open
    /// one), and then clears the memory if a write in it may have ended a token: the sessions it
    /// ended itself or the engine writes it made (a password, a user disabled). Inside an open
    /// transaction the commit comes later, so an enclosing scope must learn of the write: a
    /// connection lease or another [`LiveTokens::write`]. Without one the write is rejected,
    /// because its commit would leave a dead token remembered live. Returns the sessions it ended
    /// too.
    pub fn write<T>(
        &self,
        conn: &mut Connection,
        body: impl FnOnce(&mut TokenLifeTx<'_>) -> Result<T, Error>,
    ) -> Result<(T, Vec<EndedSession>), Error> {
        if !conn.is_autocommit() && !token_life::watched() {
            return Err(Error::internal(
                "запис сеансів усередині транзакції, за кінцем якої ніхто не стежить: пам'ять живих токенів не дізналася б про нього",
            ));
        }
        let at = self.now();
        self.scope(|| {
            store::with_immediate(conn, |conn| {
                let mut tx = TokenLifeTx {
                    conn,
                    ended: Vec::new(),
                    at,
                };
                let value = body(&mut tx)?;
                Ok::<_, Error>((value, tx.ended))
            })
        })
    }
}

/// Clears the memory when a scope of [`LiveTokens`] unwinds by a panic (forgotten when it ends).
struct ClearOnUnwind<'a>(&'a LiveTokens);

impl Drop for ClearOnUnwind<'_> {
    fn drop(&mut self) {
        self.0.changed();
    }
}

/// A session [`TokenLifeTx`] ended: what the process remembers of it after the commit.
#[derive(Debug, Clone)]
pub struct EndedSession {
    pub(super) hash: String,
    pub(super) reason: String,
    pub(super) by: Option<String>,
}

/// The only writer of the sessions of a database (`sys_core_auth_sessions`), inside the transaction
/// of [`LiveTokens::write`]: every session it ends reports that a token may have ended
/// (`engine::platform::token_life::note`). Engine writes on [`TokenLifeTx::conn`] report it
/// themselves.
pub struct TokenLifeTx<'c> {
    conn: &'c mut Connection,
    ended: Vec<EndedSession>,
    /// The time of the transaction by the session clock ([`LiveTokens::clock`]): the `created_at`
    /// and `ended_at` it writes.
    at: String,
}

impl TokenLifeTx<'_> {
    /// The connection of the transaction, for the other writes that go with the sessions (the
    /// journal, the feed, the engine).
    pub fn conn(&mut self) -> &mut Connection {
        self.conn
    }

    /// Creates a session for `user` in `base` and returns `(token, session)`.
    pub fn open(
        &mut self,
        base: &str,
        user: &engine::users::User,
        caller: &Caller,
    ) -> Result<(String, SessionInfo), Error> {
        let secret = super::random_secret()?;
        let token = format!("{base}.{secret}");
        let hash = super::sha256_hex(&secret);
        let id = uuid::Uuid::now_v7().to_string();
        let at = self.at.clone();
        self.conn.execute(
            "INSERT INTO sys_core_auth_sessions(id, token_hash, user_id, created_at, last_seen_at, peer, agent)
             VALUES (?1, ?2, ?3, ?4, ?4, ?5, ?6)",
            params![id, hash, user.id, at, caller.peer, caller.agent],
        )?;
        let info = SessionInfo {
            id,
            base: base.to_string(),
            token_hash: hash,
            user_id: user.id,
            user_name: user.name.clone(),
            has_password: user.has_password,
            since: at.clone(),
            last_seen_at: at,
            peer: caller.peer.clone(),
            agent: caller.agent.clone(),
            grant: None,
            delegation: None,
        };
        Ok((token, info))
    }

    /// Puts a session row back into a rebuilt database (reset, restore) so that its owner stays
    /// logged in. A copy taken while the session was open (or after it ended) has the row, which is
    /// reopened; a database without it gets it.
    pub fn reinsert(&mut self, s: &SessionInfo) -> Result<(), Error> {
        self.conn.execute(
            "INSERT INTO sys_core_auth_sessions(id, token_hash, user_id, created_at, last_seen_at, peer, agent)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(id) DO UPDATE SET ended_at = NULL, end_reason = NULL, ended_by = NULL,
                 last_seen_at = excluded.last_seen_at",
            params![s.id, s.token_hash, s.user_id, s.since, s.last_seen_at, s.peer, s.agent],
        )?;
        Ok(())
    }

    /// Ends session `s` with `reason` (`LOGOUT`, `ENDED_BY`, `USER_DISABLED`, `PASSWORD_CHANGED`,
    /// `IDLE`, `BASE_*`; `by` is who ended it): updates the row and removes its presence, so what
    /// it had open is no longer shown as open to others. The reason is remembered after the commit.
    pub fn end(&mut self, s: &SessionInfo, reason: &str, by: Option<&Id>) -> Result<(), Error> {
        token_life::note(self.conn)?;
        self.conn.execute(
            "UPDATE sys_core_auth_sessions SET ended_at = ?2, end_reason = ?3, ended_by = ?4
             WHERE id = ?1 AND ended_at IS NULL",
            params![s.id, self.at, reason, by],
        )?;
        engine::platform::presence::remove_session(self.conn, &s.id)?;
        let by = match by {
            Some(id) => self
                .conn
                .query_row("SELECT name FROM pri_core_users WHERE id = ?1", [id], |r| {
                    r.get(0)
                })
                .optional()?,
            None => None,
        };
        self.ended.push(EndedSession {
            hash: s.token_hash.clone(),
            reason: reason.to_string(),
            by,
        });
        Ok(())
    }

    /// Ends session `s` for idleness, but only if its `last_seen_at` is still the value that was
    /// read: a process that renewed it meanwhile (on another connection) keeps the session alive.
    /// Returns `false` if it was renewed and nothing ended.
    pub fn end_idle(&mut self, s: &SessionInfo) -> Result<bool, Error> {
        token_life::note(self.conn)?;
        let n = self.conn.execute(
            "UPDATE sys_core_auth_sessions SET ended_at = ?2, end_reason = 'IDLE', ended_by = NULL
             WHERE id = ?1 AND ended_at IS NULL AND last_seen_at = ?3",
            params![s.id, self.at, s.last_seen_at],
        )?;
        if n == 0 {
            return Ok(false);
        }
        engine::platform::presence::remove_session(self.conn, &s.id)?;
        self.ended.push(EndedSession {
            hash: s.token_hash.clone(),
            reason: "IDLE".into(),
            by: None,
        });
        Ok(true)
    }

    /// Ends session `id`, whose end a check has already decided and remembered
    /// (`super::AuthService::ending`), and removes its presence. For idleness (`seen` is the
    /// `last_seen_at` that was read), it ends the session only if nobody has renewed it meanwhile.
    pub fn end_row(&mut self, id: &str, reason: &str, seen: Option<&str>) -> Result<(), Error> {
        token_life::note(self.conn)?;
        let n = match seen {
            Some(seen) => self.conn.execute(
                "UPDATE sys_core_auth_sessions SET ended_at = ?2, end_reason = ?3, ended_by = NULL
                 WHERE id = ?1 AND ended_at IS NULL AND last_seen_at = ?4",
                params![id, self.at, reason, seen],
            )?,
            None => self.conn.execute(
                "UPDATE sys_core_auth_sessions SET ended_at = ?2, end_reason = ?3, ended_by = NULL
                 WHERE id = ?1 AND ended_at IS NULL",
                params![id, self.at, reason],
            )?,
        };
        if n > 0 {
            engine::platform::presence::remove_session(self.conn, id)?;
        }
        Ok(())
    }

    /// Ends every open session of the database with `reason` (a database restored from a copy, a
    /// copy adopted). The caller removes their presence
    /// (`engine::platform::presence::remove_ended`) once it has reopened the sessions that stay. A
    /// database older than logins has none. Returns how many ended.
    pub fn end_all(&mut self, reason: &str) -> Result<usize, Error> {
        if !store::table_exists(self.conn, tables::AUTH_SESSIONS)? {
            return Ok(0);
        }
        token_life::note(self.conn)?;
        Ok(self.conn.execute(
            "UPDATE sys_core_auth_sessions SET ended_at = strftime('%Y-%m-%dT%H:%M:%fZ','now'),
                    end_reason = ?1 WHERE ended_at IS NULL",
            [reason],
        )?)
    }

    /// Removes at most `limit` sessions that ended before `before` (an RFC 3339 time): the
    /// retention of sessions (run from the queue of service tasks). An ended session gives no live
    /// token, so nothing is noted. Returns how many were removed.
    pub fn prune_ended(&mut self, before: &str, limit: i64) -> Result<usize, Error> {
        Ok(self.conn.execute(
            "DELETE FROM sys_core_auth_sessions WHERE rowid IN (
                 SELECT rowid FROM sys_core_auth_sessions
                 WHERE ended_at IS NOT NULL AND ended_at < ?1 LIMIT ?2)",
            params![before, limit],
        )?)
    }
}

/// Writes `last_seen_at` of a checked session (`super::SessionWrite::Seen`), a service write «if
/// free». The column is written on every use and ends no token.
pub fn write_seen(conn: &Connection, info: &SessionInfo) -> Result<(), Error> {
    conn.execute(
        "UPDATE sys_core_auth_sessions SET last_seen_at = ?2 WHERE id = ?1",
        params![info.id, info.last_seen_at],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The memory of the live tokens keeps a delegated token no longer than its term
    /// (`min(LIVE_FOR, the rest of the term)`).
    #[test]
    fn a_delegated_token_is_remembered_no_longer_than_its_term() {
        let live = Live {
            at: Instant::now(),
            verdict: LiveVerdict {
                agent: Some(engine::users::TokenAccess::Read),
                expires: Some(1_000),
            },
        };
        assert!(live.fresh(Duration::from_secs(5), 999));
        assert!(!live.fresh(Duration::from_secs(5), 1_000));
        assert!(!live.fresh(Duration::ZERO, 999));
        let person = Live {
            at: Instant::now(),
            verdict: LiveVerdict {
                agent: None,
                expires: None,
            },
        };
        assert!(person.fresh(Duration::from_secs(5), u64::MAX));
    }

    /// Retention removes only sessions that ended before the cutoff, at most `limit` of them, and
    /// reports nothing to the memory: an ended session gives no live token.
    #[test]
    fn the_retention_removes_old_ended_sessions_only() {
        let app = crate::build_app_of(&crate::Edition::BARE, None).expect("app");
        let mut conn = app.open_in_memory().expect("base");
        let (v, _) = app
            .call(
                &mut conn,
                "user.create",
                serde_json::json!({"name": "Анна Коваль", "password": "пароль-анни"}),
            )
            .expect("user");
        let user = v["id"].as_str().expect("id").to_string();
        for (id, ended) in [
            ("open", None),
            ("old-1", Some("2026-01-01T00:00:00.000Z")),
            ("old-2", Some("2026-01-02T00:00:00.000Z")),
            ("old-3", Some("2026-01-03T00:00:00.000Z")),
            ("recent", Some("2026-12-01T00:00:00.000Z")),
        ] {
            conn.execute(
                "INSERT INTO sys_core_auth_sessions(id, token_hash, user_id, created_at, last_seen_at, ended_at)
                 VALUES (?1, ?1, ?2, '2026-01-01T00:00:00.000Z', '2026-01-01T00:00:00.000Z', ?3)",
                params![id, user, ended],
            )
            .unwrap();
        }
        let memory = LiveTokens::default();
        let ticket = memory.ticket(&conn);
        let ((n, _), ended) = token_life::watch(|| {
            memory
                .write(&mut conn, |tx| {
                    tx.prune_ended("2026-06-01T00:00:00.000Z", 2)
                })
                .unwrap()
        });
        assert_eq!(n, 2, "at most the limit");
        assert_eq!(ended, token_life::Ended(false), "nothing noted");
        assert_eq!(ticket, memory.ticket(&conn), "the memory not cleared");
        let (n, _) = memory
            .write(&mut conn, |tx| {
                tx.prune_ended("2026-06-01T00:00:00.000Z", 100)
            })
            .unwrap();
        assert_eq!(n, 1);
        let mut st = conn
            .prepare("SELECT id FROM sys_core_auth_sessions ORDER BY id")
            .unwrap();
        let left: Vec<String> = st
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(left, ["open", "recent"]);
    }

    /// A check is remembered only in the epoch it began in. If a write that ended a token commits
    /// between the read of a check and its note, nothing is remembered; a check that read inside an
    /// open transaction (a snapshot older than its ticket) is never remembered.
    #[test]
    fn a_check_that_began_before_a_change_is_not_remembered() {
        let conn = Connection::open_in_memory().unwrap();
        let memory = LiveTokens::default();
        let key = || LiveKey::new(Base("b"), "rest");
        let person = LiveVerdict {
            agent: None,
            expires: None,
        };
        let live = Duration::from_secs(5);
        let before = memory.ticket(&conn);
        memory.changed();
        memory.note(before, key(), person, live);
        assert_eq!(
            memory.verdict(&key(), live),
            None,
            "began before the change"
        );
        let after = memory.ticket(&conn);
        memory.note(after, key(), person, live);
        assert_eq!(memory.verdict(&key(), live), Some(person));
        memory.changed();
        assert_eq!(memory.verdict(&key(), live), None, "the change clears it");
        conn.execute_batch("BEGIN").unwrap();
        let inside = memory.ticket(&conn);
        memory.note(inside, key(), person, live);
        assert_eq!(
            memory.verdict(&key(), live),
            None,
            "read inside a transaction"
        );
    }

    /// A panic through a lease clears the memory: a write of the lease that may have ended a token
    /// can have committed before the panic, and the unwinding scope never reports it.
    #[test]
    fn a_panic_through_a_lease_clears_the_memory() {
        let conn = Connection::open_in_memory().unwrap();
        let memory = LiveTokens::default();
        let key = || LiveKey::new(Base("b"), "rest");
        let person = LiveVerdict {
            agent: None,
            expires: None,
        };
        let live = Duration::from_secs(5);
        memory.note(memory.ticket(&conn), key(), person, live);
        assert_eq!(memory.verdict(&key(), live), Some(person));
        let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            memory.watching(|| {
                token_life::note(&conn).unwrap();
                panic!("a panic after the commit of a revocation");
            })
        }));
        assert!(caught.is_err());
        assert!(!token_life::watched(), "the scope closed with the panic");
        assert_eq!(
            memory.verdict(&key(), live),
            None,
            "remembered after the panic"
        );
    }
}
