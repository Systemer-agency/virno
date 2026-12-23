//! `ServiceWrites` merges each database's service writes in one buffer per database: when a session
//! was last active (`last_seen_at`) and when a stored agent token was used (`last_used_at`).
//! Remembered verdicts (`engine::verdict`) join with their own key.
//!
//! * **Merge key**: one pending write per session and per token. A later value replaces the earlier
//!   one, so nothing is written twice.
//! * **Frequency bounds are kept in memory**: a token used again within
//!   [`engine::users::TOKEN_SEEN_WRITE`] of its last write is not even buffered (otherwise every
//!   call of an agent would attempt a write).
//! * **A write «if free»** ([`ServiceWrites::flush_if_free`]) takes the write connection only when
//!   nobody holds or waits for it.
//! * **Staleness bound**: a buffer skipped [`MAX_SKIPS`] times or older than [`MAX_AGE`] is written
//!   through the database's ordinary queue ([`ServiceWrites::flush_by_lease`]; one short
//!   transaction, class `Hold::Memo`), so service writes still reach the database under a steady
//!   write load. `/health` reports the number of skips.
//!
//! The buffer lives in process memory: a crash loses only the activity of the last few seconds,
//! never database data.

use std::collections::{BTreeMap, HashMap};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use engine::Error;
use rusqlite::Connection;

use crate::pool::BasePool;

/// A buffer skipped this many times is written through the queue.
pub const MAX_SKIPS: u32 = 20;
/// A buffer older than this is written through the queue.
pub const MAX_AGE: Duration = Duration::from_secs(30);

/// One service write.
#[derive(Debug, Clone)]
pub enum ServiceWrite {
    /// `sys_core_auth_sessions.last_seen_at` of a checked session (written by the writer of the
    /// sessions, `crate::auth`).
    SessionSeen(Box<crate::auth::SessionInfo>),
    /// `pri_core_agent_tokens.last_used_at` of a stored agent token.
    AgentTokenUsed { token: String },
    /// A verdict a read remembered (`engine::verdict`): written by the store of the verdicts,
    /// monotone by its stamp.
    Verdict(Box<engine::verdict::Remembered>),
}

/// The key by which writes are merged.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum WriteKey {
    SessionSeen(String),
    AgentTokenUsed(String),
    /// A verdict on a closed month (`closing:<org>:<period>`) or a document (`document:<id>`), or a
    /// remembered read (`read:<org>:<kind>:<slot>`). A later one replaces the earlier.
    Verdict(String),
}

impl ServiceWrite {
    pub fn key(&self) -> WriteKey {
        match self {
            ServiceWrite::SessionSeen(info) => WriteKey::SessionSeen(info.id.clone()),
            ServiceWrite::AgentTokenUsed { token } => WriteKey::AgentTokenUsed(token.clone()),
            ServiceWrite::Verdict(v) => WriteKey::Verdict(match v.as_ref() {
                engine::verdict::Remembered::Closing(c) => {
                    format!("closing:{}:{}", c.org, c.period)
                }
                engine::verdict::Remembered::Document(d) => format!("document:{}", d.doc),
                engine::verdict::Remembered::Read(r) => {
                    format!("read:{}:{}:{}", r.org, r.kind, r.slot)
                }
            }),
        }
    }

    /// How long the same key is not written again after its last write. `None`: every value is
    /// written, because the caller already limits the frequency.
    fn interval(&self) -> Option<Duration> {
        match self {
            // `crate::auth`: `SessionWrite::Seen` comes only when `last_seen_at` is due
            ServiceWrite::SessionSeen(_) => None,
            ServiceWrite::AgentTokenUsed { .. } => Some(engine::users::TOKEN_SEEN_WRITE),
            // The store keeps only a newer stamp.
            ServiceWrite::Verdict(_) => None,
        }
    }

    fn apply(&self, conn: &Connection) -> Result<(), Error> {
        match self {
            ServiceWrite::SessionSeen(info) => crate::auth::life::write_seen(conn, info),
            ServiceWrite::AgentTokenUsed { token } => engine::users::touch_agent_token(conn, token),
            ServiceWrite::Verdict(v) => {
                engine::verdict::flush_remembered(conn, std::slice::from_ref(v.as_ref()))
            }
        }
    }
}

#[derive(Debug)]
struct Buffer {
    writes: BTreeMap<WriteKey, ServiceWrite>,
    skips: u32,
    since: Instant,
}

/// What a flush did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flush {
    /// Nothing was buffered.
    Empty,
    /// The buffer was written, or dropped with a line in the log if the write failed.
    Written,
    /// The write connection was busy: the buffer waits.
    Skipped,
    /// The write connection was busy and the buffer is past its bound: write it through the
    /// queue ([`ServiceWrites::flush_by_lease`]).
    Stale,
}

/// Service write counters for `/health`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServiceWritesHealth {
    /// Writes waiting in the buffers now.
    pub buffered: usize,
    /// Flushes «if free» that found the write connection busy, since the start.
    pub skipped: u64,
    /// Buffers written through the queue past the bound of staleness, since the start.
    pub by_lease: u64,
    /// Writes that have reached the databases since startup.
    pub written: u64,
}

/// The process's service writes, buffered per database.
#[derive(Debug)]
pub struct ServiceWrites {
    bases: Mutex<HashMap<String, Buffer>>,
    /// The staleness bound: the skip count ([`MAX_SKIPS`]) and the age ([`MAX_AGE`]).
    max_skips: u32,
    max_age: Duration,
    /// The last write of each key with a bound of frequency.
    recent: Mutex<HashMap<(String, WriteKey), Instant>>,
    skipped: AtomicU64,
    by_lease: AtomicU64,
    written: AtomicU64,
}

impl Default for ServiceWrites {
    fn default() -> ServiceWrites {
        ServiceWrites::with_bounds(MAX_SKIPS, MAX_AGE)
    }
}

impl ServiceWrites {
    /// Service writes with another bound of staleness (the tests of the starvation).
    pub fn with_bounds(max_skips: u32, max_age: Duration) -> ServiceWrites {
        ServiceWrites {
            bases: Mutex::default(),
            max_skips,
            max_age,
            recent: Mutex::default(),
            skipped: AtomicU64::new(0),
            by_lease: AtomicU64::new(0),
            written: AtomicU64::new(0),
        }
    }

    fn bases(&self) -> std::sync::MutexGuard<'_, HashMap<String, Buffer>> {
        // Whole statements under the lock: a poisoned map is whole.
        self.bases.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Buffers `write` for database `base`, replacing any pending write with the same key. Returns
    /// `false` if its frequency bound left nothing to write.
    pub fn note(&self, base: &str, write: ServiceWrite) -> bool {
        let key = write.key();
        if let Some(every) = write.interval() {
            let mut recent = self.recent.lock().unwrap_or_else(|p| p.into_inner());
            let now = Instant::now();
            let k = (base.to_string(), key.clone());
            if recent
                .get(&k)
                .is_some_and(|at| now.duration_since(*at) < every)
            {
                return false;
            }
            recent.retain(|_, at| now.duration_since(*at) < every);
            recent.insert(k, now);
        }
        let mut bases = self.bases();
        let buffer = bases.entry(base.to_string()).or_insert_with(|| Buffer {
            writes: BTreeMap::new(),
            skips: 0,
            since: Instant::now(),
        });
        buffer.writes.insert(key, write);
        true
    }

    /// Whether database `base` has pending writes.
    pub fn pending(&self, base: &str) -> bool {
        self.bases().get(base).is_some_and(|b| !b.writes.is_empty())
    }

    /// Writes the buffer of `base` if its write connection is free now.
    pub fn flush_if_free(&self, pool: &BasePool, base: &str) -> Flush {
        let Some(taken) = self.take(base) else {
            return Flush::Empty;
        };
        match pool.try_write(base, |conn| apply_all(conn, &taken.writes)) {
            Some(Ok(())) => {
                self.count_written(&taken.writes);
                Flush::Written
            }
            Some(Err(e)) => {
                // A failed write is not tried for ever: the next activity buffers it again.
                tracing::warn!(base, "службові записи не виконано: {e}");
                Flush::Written
            }
            None => {
                self.skipped.fetch_add(1, Ordering::Relaxed);
                let stale = self.put_back(base, taken, true);
                if stale { Flush::Stale } else { Flush::Skipped }
            }
        }
    }

    /// Writes the buffer of `base` through its write connection queue, in one short transaction
    /// (used once the staleness bound is passed). If the database is not open, the buffer is
    /// discarded: the next request opens it and the activity arrives again.
    pub fn flush_by_lease(&self, pool: &BasePool, base: &str) -> Result<Flush, Error> {
        let Some(taken) = self.take(base) else {
            return Ok(Flush::Empty);
        };
        if !pool.is_open(base) {
            return Ok(Flush::Empty);
        }
        let open = || Err(Error::internal(format!("база «{base}» не відкрита")));
        match pool.with_write(base, open, |conn| {
            store::with_immediate(conn, |conn| apply_all(conn, &taken.writes))
        }) {
            Ok(()) => {
                self.by_lease.fetch_add(1, Ordering::Relaxed);
                self.count_written(&taken.writes);
                Ok(Flush::Written)
            }
            Err(e) => {
                self.put_back(base, taken, false);
                Err(e)
            }
        }
    }

    /// Service write counters for `/health`.
    pub fn health(&self) -> ServiceWritesHealth {
        ServiceWritesHealth {
            buffered: self.bases().values().map(|b| b.writes.len()).sum(),
            skipped: self.skipped.load(Ordering::Relaxed),
            by_lease: self.by_lease.load(Ordering::Relaxed),
            written: self.written.load(Ordering::Relaxed),
        }
    }

    /// Discards the buffer of a database whose file is replaced or deleted (restore, reset,
    /// delete).
    pub fn forget(&self, base: &str) {
        self.bases().remove(base);
    }

    /// Removes the whole buffer of `base` and returns it, with its skip count and age.
    fn take(&self, base: &str) -> Option<Taken> {
        let b = self.bases().remove(base)?;
        if b.writes.is_empty() {
            return None;
        }
        Some(Taken {
            writes: b.writes.into_values().collect(),
            skips: b.skips,
            since: b.since,
        })
    }

    /// Puts a taken buffer back. A newer value of a key noted meanwhile wins; the older age and the
    /// skips are kept. Returns `true` if the buffer is now past its staleness bound.
    fn put_back(&self, base: &str, taken: Taken, skipped: bool) -> bool {
        let mut bases = self.bases();
        let b = bases.entry(base.to_string()).or_insert_with(|| Buffer {
            writes: BTreeMap::new(),
            skips: 0,
            since: taken.since,
        });
        b.since = b.since.min(taken.since);
        b.skips = b.skips.max(taken.skips);
        for w in taken.writes {
            b.writes.entry(w.key()).or_insert(w);
        }
        if skipped {
            b.skips = b.skips.saturating_add(1);
        }
        b.skips >= self.max_skips || b.since.elapsed() >= self.max_age
    }

    fn count_written(&self, writes: &[ServiceWrite]) {
        // saturate: a count of writes never passes u64
        let n = u64::try_from(writes.len()).unwrap_or(u64::MAX);
        self.written.fetch_add(n, Ordering::Relaxed);
    }
}

/// A buffer taken out to be written.
#[derive(Debug)]
struct Taken {
    writes: Vec<ServiceWrite>,
    skips: u32,
    since: Instant,
}

fn apply_all(conn: &Connection, writes: &[ServiceWrite]) -> Result<(), Error> {
    for w in writes {
        w.apply(conn)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen(id: &str, at: &str) -> ServiceWrite {
        ServiceWrite::SessionSeen(Box::new(crate::auth::SessionInfo {
            id: id.into(),
            base: "a".into(),
            token_hash: String::new(),
            user_id: engine::kernel::Id::new(),
            user_name: "Олена".into(),
            has_password: true,
            since: "2026-12-10T08:00:00Z".into(),
            last_seen_at: at.into(),
            peer: String::new(),
            agent: String::new(),
            grant: None,
            delegation: None,
        }))
    }

    fn at_of(w: &ServiceWrite) -> String {
        match w {
            ServiceWrite::SessionSeen(info) => info.last_seen_at.clone(),
            ServiceWrite::AgentTokenUsed { token } => token.clone(),
            ServiceWrite::Verdict(v) => format!("{v:?}"),
        }
    }

    #[test]
    fn a_key_merges_and_a_token_is_written_once_in_its_interval() {
        let sw = ServiceWrites::default();
        assert!(sw.note("a", seen("s", "1")));
        assert!(sw.note("a", seen("s", "2")));
        assert_eq!(sw.health().buffered, 1, "one write per session");
        let token = || ServiceWrite::AgentTokenUsed { token: "t".into() };
        assert!(sw.note("a", token()));
        assert!(
            !sw.note("a", token()),
            "within the interval nothing is buffered"
        );
        assert!(sw.note("b", token()), "another base is another key");
        let taken: Vec<String> = sw.take("a").unwrap().writes.iter().map(at_of).collect();
        assert_eq!(taken, ["2", "t"], "the later value of a key wins");
    }

    /// Starvation: the write connection is busy without a break, so a write «if free» never gets
    /// it. Past the staleness bound, the buffer goes through the database's queue and is written.
    #[test]
    fn under_a_steady_load_the_service_writes_still_reach_the_base() {
        let dir = tempfile::tempdir().unwrap();
        let pool = crate::pool::BasePool::start();
        let path = dir.path().join("a.db");
        pool.with_conn(
            "a",
            || {
                let c = store::open(&path)?;
                c.execute_batch(
                    "CREATE TABLE pri_core_agent_tokens(id TEXT PRIMARY KEY, last_used_at TEXT);
                     INSERT INTO pri_core_agent_tokens(id) VALUES ('t');",
                )?;
                Ok(c)
            },
            |_| Ok(()),
        )
        .unwrap();
        let sw = ServiceWrites::with_bounds(3, Duration::from_secs(60));
        let stop = std::sync::atomic::AtomicBool::new(false);
        // The writer: the write connection held all the time of the flushes «if free».
        let held = std::sync::Barrier::new(2);
        std::thread::scope(|s| {
            s.spawn(|| {
                pool.with_write(
                    "a",
                    || unreachable!("open"),
                    |_| {
                        held.wait();
                        while !stop.load(Ordering::SeqCst) {
                            std::thread::sleep(Duration::from_millis(5));
                        }
                        Ok(())
                    },
                )
                .unwrap();
            });
            held.wait();
            assert!(sw.note("a", ServiceWrite::AgentTokenUsed { token: "t".into() }));
            assert_eq!(sw.flush_if_free(&pool, "a"), Flush::Skipped);
            assert_eq!(sw.flush_if_free(&pool, "a"), Flush::Skipped);
            assert_eq!(
                sw.flush_if_free(&pool, "a"),
                Flush::Stale,
                "past three skips"
            );
            // The writer finishes a moment later; the stale buffer waits in the queue for it.
            s.spawn(|| {
                std::thread::sleep(Duration::from_millis(100));
                stop.store(true, Ordering::SeqCst);
            });
            assert_eq!(sw.flush_by_lease(&pool, "a").unwrap(), Flush::Written);
        });
        let used: Option<String> = pool
            .with_conn(
                "a",
                || unreachable!("open"),
                |c| {
                    Ok(c.query_row(
                        "SELECT last_used_at FROM pri_core_agent_tokens WHERE id = 't'",
                        [],
                        |r| r.get(0),
                    )?)
                },
            )
            .unwrap();
        assert!(used.is_some(), "the use of the token is in the base");
        let h = sw.health();
        assert!(
            h.skipped >= 3 && h.by_lease == 1 && h.buffered == 0,
            "{h:?}"
        );
    }

    #[test]
    fn skips_past_the_bound_make_the_buffer_stale() {
        let sw = ServiceWrites::default();
        sw.note("a", seen("s", "1"));
        for n in 1..MAX_SKIPS {
            let w = sw.take("a").unwrap();
            assert!(!sw.put_back("a", w, true), "skip {n}");
        }
        let w = sw.take("a").unwrap();
        assert!(sw.put_back("a", w, true));
        // A newer value noted meanwhile wins over the one put back.
        let w = sw.take("a").unwrap();
        sw.note("a", seen("s", "9"));
        sw.put_back("a", w, false);
        let taken: Vec<String> = sw.take("a").unwrap().writes.iter().map(at_of).collect();
        assert_eq!(taken, ["9"]);
    }
}
