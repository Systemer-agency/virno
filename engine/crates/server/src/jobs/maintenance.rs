//! Database maintenance: daily copies, WAL checkpoints, and pruning of copies, the trash and ended
//! sessions. These are jobs of the process queue ([`super::JobQueue`]) at
//! [`super::Priority::Maintenance`], one per disk at a time.
//!
//! **The schedule** ([`Schedule`], every [`TICK`]) looks over the databases and queues what is due:
//!
//! * **a daily copy** of a database changed since its last daily copy. A change is detected by the
//!   database's own marks, its generation and the head of its change feed, compared with those of
//!   the copy ([`content_mark`]; not by the file time, which a checkpoint moves). Copies are
//!   **spread over the day** ([`daily_due`]): each database has its own time of day ([`moment_of`],
//!   by its id), so the copies of forty databases do not all come in the morning peak. There is **a
//!   deadline**: a database whose last daily copy is a day old is copied immediately (the server
//!   was stopped at its time). A database that did not change keeps its last copies and gets no new
//!   one, so idle databases do not fill the disk. One copy a day across all processes of the data
//!   directory (the marks of `crate::catalog::daily`);
//! * **a WAL checkpoint** of an open database idle for [`CHECKPOINT_IDLE`] whose WAL was written
//!   since its last checkpoint, and one **right after a copy** (the copy's snapshot held the WAL
//!   back): `wal_checkpoint(RESTART)`, `TRUNCATE` past [`WAL_TRUNCATE_PAST`];
//! * once a day, removal of **the copies past the retention rule** (`crate::backups::POLICY`) in
//!   every directory of `backups/` and of trash past its 30 days, and of **the ended sessions** of
//!   the open databases older than [`SESSIONS_KEPT_DAYS`] (otherwise `sys_core_auth_sessions` would
//!   only grow).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use chrono::{NaiveDate, NaiveDateTime, NaiveTime};
use engine::Error;

use super::{JobEnv, JobKind, Live, Needs, Progress, Server, ServiceJob, disk_of};
use crate::backups::{self, Reason};
use crate::catalog::daily;

/// How often the schedule looks over the databases.
pub const TICK: Duration = Duration::from_secs(60);
/// A database with no writes for this long gets a checkpoint.
pub const CHECKPOINT_IDLE: Duration = Duration::from_secs(30);
/// A WAL past this size is truncated by its checkpoint (`TRUNCATE`, not `RESTART`).
pub const WAL_TRUNCATE_PAST: u64 = 64 * 1024 * 1024;
/// How long ended sessions are kept: the retention declared for `sys_core_auth_sessions`.
pub const SESSIONS_KEPT_DAYS: i64 =
    engine::storage::retention_days(engine::storage::tables::AUTH_SESSIONS);
/// A daily copy older than this is due regardless of the database's time of day.
pub const DAILY_DEADLINE: chrono::Duration = chrono::Duration::hours(24);

/// The time of day of the daily copy of database `id`, spread over the 24 hours by the id (the same
/// database gets the same time every day).
pub fn moment_of(id: &str) -> NaiveTime {
    // FNV-1a: stable across builds and machines
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in id.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    // saturate: h % 86 400 always fits u32
    let seconds = u32::try_from(h % 86_400).unwrap_or(0);
    // saturate: a second of the day below 86 400 is always a time
    NaiveTime::from_num_seconds_from_midnight_opt(seconds, 0).unwrap_or(NaiveTime::MIN)
}

/// What the database at `path` holds, by its own marks: its generation and the head of its change
/// feed (`None` if it is not a database of the program or cannot be read). A database and a copy
/// with the same mark hold the same changes; a reset or a restore starts another generation.
pub fn content_mark(path: &Path) -> Option<(String, i64)> {
    let conn = store::profile::open(
        path,
        store::profile::Profile::Inspect(Duration::from_secs(5)),
    )
    .ok()?;
    let generation = engine::platform::base_meta::generation(&conn).ok()?;
    let head = engine::platform::change_feed::head(&conn).ok()?;
    Some((generation, head))
}

/// Whether the daily copy of database `id` (its newest daily copy made at `newest`) is due at `now`
/// by time: its time of day has passed on a later day than the copy's, or the copy is past
/// [`DAILY_DEADLINE`]. Only then is it checked whether the database changed ([`content_mark`]).
pub fn daily_due(id: &str, newest: Option<NaiveDateTime>, now: NaiveDateTime) -> bool {
    match newest {
        Some(copy) if now - copy >= DAILY_DEADLINE => true,
        Some(copy) => copy.date() < now.date() && now.time() >= moment_of(id),
        None => now.time() >= moment_of(id),
    }
}

/// The maintenance schedule: a periodic job of the server.
pub struct Schedule {
    server: Server,
    /// When each open database was last checkpointed.
    checkpointed: HashMap<String, NaiveDateTime>,
    /// The day the copies and the trash were last pruned.
    pruned_on: Option<NaiveDate>,
    /// The day the sessions of each database were last pruned.
    sessions_on: HashMap<String, NaiveDate>,
    /// The marks read from the newest daily copies ([`content_mark`]), by file.
    copy_marks: HashMap<String, Option<(String, i64)>>,
    /// Whether the databases hinted as having running tasks have been resumed (on the first look
    /// after startup).
    hints_resumed: bool,
    /// The open databases already checked for running tasks since they were opened (opening a
    /// database reconciles the hint of the catalog with `sys_core_jobs`).
    steps_seen: std::collections::HashSet<String>,
}

impl Schedule {
    pub fn new(server: Server) -> Schedule {
        Schedule {
            server,
            checkpointed: HashMap::new(),
            pruned_on: None,
            sessions_on: HashMap::new(),
            copy_marks: HashMap::new(),
            hints_resumed: false,
            steps_seen: std::collections::HashSet::new(),
        }
    }

    /// Whether database `id` (its file `path`) changed since its newest daily copy `copy`.
    fn changed(
        &mut self,
        layout: &crate::paths::Layout,
        id: &str,
        path: &Path,
        copy: Option<&str>,
    ) -> bool {
        let Some(base) = content_mark(path) else {
            return false;
        };
        let Some(copy) = copy else {
            return true;
        };
        let file = layout.backups_dir(id).join(copy);
        let mark = self
            .copy_marks
            .entry(file.to_string_lossy().into_owned())
            .or_insert_with(|| content_mark(&file));
        mark.as_ref() != Some(&base)
    }

    /// One look over the databases at `now` (for the job and the tests).
    pub fn tick(&mut self, live: &Live, now: NaiveDateTime) {
        let services = live.services();
        let jobs = &services.jobs;
        if let Ok(dir) = services.bases() {
            match dir.registry() {
                Ok(registry) => {
                    for e in &registry.bases {
                        let path = dir.layout().resolve(&e.file);
                        let newest = backups::newest_daily_copy(dir.layout(), &e.id);
                        let at = newest.as_ref().map(|(t, _)| *t);
                        if daily_due(&e.id, at, now)
                            && self.changed(
                                dir.layout(),
                                &e.id,
                                &path,
                                newest.as_ref().map(|(_, f)| f.as_str()),
                            )
                        {
                            jobs.submit(DailyCopy::new(self.server.clone(), &e.id));
                        }
                    }
                }
                Err(e) => tracing::warn!("розклад копій: реєстр баз не прочитано: {e}"),
            }
            let catalog = dir.catalog().path();
            if !catalog.as_os_str().is_empty() {
                // The catalog changes with every login: one copy a day at its time.
                let newest = backups::newest_daily(dir.layout(), daily::CATALOG_COPY);
                if daily_due(daily::CATALOG_COPY, newest, now) {
                    jobs.submit(CatalogCopy::new(self.server.clone()));
                }
            }
            if self.pruned_on != Some(now.date()) {
                self.pruned_on = Some(now.date());
                jobs.submit(PruneBackups::new(self.server.clone()));
            }
        }
        // The long writes interrupted by the last stop resume: the hinted databases once, and every
        // database once it is open (the steps reconcile the hint with the database).
        if !self.hints_resumed {
            self.hints_resumed = true;
            crate::steps::resume_hinted(&self.server);
        }
        let open = services.pool.open_bases();
        self.steps_seen.retain(|id| open.contains(id));
        for id in &open {
            if self.steps_seen.insert(id.clone()) {
                crate::steps::resume(&self.server, id);
            }
        }
        self.checkpointed.retain(|id, _| open.contains(id));
        self.sessions_on.retain(|id, _| open.contains(id));
        for id in open {
            let Some(activity) = services.pool.write_activity(&id) else {
                continue;
            };
            let idle = !activity.busy && activity.since_last.is_none_or(|t| t >= CHECKPOINT_IDLE);
            let written = services
                .pool
                .file_of(&id)
                .and_then(|p| wal_written_at(&p))
                .is_some_and(|w| self.checkpointed.get(&id).is_none_or(|c| w > *c));
            if idle && written {
                self.checkpointed.insert(id.clone(), now);
                jobs.submit(Checkpoint::new(self.server.clone(), &id));
            }
            if self.sessions_on.get(&id) != Some(&now.date()) {
                self.sessions_on.insert(id.clone(), now.date());
                jobs.submit(PruneSessions::new(self.server.clone(), &id));
            }
        }
    }
}

/// When the WAL of a database was last written, in local time; `None` if there is no WAL or it is
/// empty.
fn wal_written_at(path: &Path) -> Option<NaiveDateTime> {
    let mut wal = path.as_os_str().to_owned();
    wal.push("-wal");
    let m = std::fs::metadata(PathBuf::from(wal)).ok()?;
    if m.len() == 0 {
        return None;
    }
    m.modified()
        // saturate: a database file that cannot be read has no mark, so it is not copied now
        .ok()
        .map(|t| chrono::DateTime::<chrono::Local>::from(t).naive_local())
}

impl ServiceJob for Schedule {
    fn kind(&self) -> JobKind {
        JobKind::Schedule
    }
    fn base(&self) -> Option<String> {
        None
    }
    fn run(&mut self, _env: &JobEnv<'_>) -> Progress {
        let Some(live) = self.server.live() else {
            return Progress::Done;
        };
        let now = match live.services().bases() {
            Ok(dir) => dir.now(),
            Err(_) => crate::clock::local_now().naive_local(),
        };
        self.tick(&live, now);
        Progress::Again(TICK)
    }
}

/// The daily copy of a database.
pub struct DailyCopy {
    server: Server,
    id: String,
}

impl DailyCopy {
    pub fn new(server: Server, id: &str) -> DailyCopy {
        DailyCopy {
            server,
            id: id.to_string(),
        }
    }
}

impl ServiceJob for DailyCopy {
    fn kind(&self) -> JobKind {
        JobKind::DailyCopy
    }
    fn base(&self) -> Option<String> {
        Some(self.id.clone())
    }
    fn needs(&self) -> Needs {
        Needs {
            heavy: true,
            disk: self.server.live().and_then(|l| {
                l.services()
                    .bases()
                    // saturate: no WAL, or one that cannot be read: nothing to checkpoint
                    .ok()
                    .map(|d| disk_of(&d.layout().backups_root()))
            }),
        }
    }
    fn run(&mut self, _env: &JobEnv<'_>) -> Progress {
        let Some(live) = self.server.live() else {
            return Progress::Done;
        };
        if let Err(e) = daily_copy(&live, &self.id) {
            tracing::warn!(base = %self.id, "щоденну резервну копію не створено: {e}");
        }
        Progress::Done
    }
}

/// Makes the daily copy of database `id` now (the job [`DailyCopy`]): claimed among the processes,
/// made in the database's copy turn on a separate copy connection, with the checkpoint of the
/// database queued after it. `Ok(None)` if it was already made today or another process is making
/// it now.
pub fn daily_copy(live: &Live, id: &str) -> Result<Option<String>, Error> {
    let services = live.services();
    let dir = services.bases()?;
    let path = dir.file_of(id)?;
    let made = daily_copy_of(dir.catalog(), dir.layout(), id, &path, dir.now(), |copy| {
        services.pool.with_copy_turn(id, copy)
    })?;
    if made.is_some() {
        services.jobs.submit(Checkpoint::new(Server::of(live), id));
    }
    Ok(made)
}

/// The copy run in a turn ([`daily_copy_of`]).
pub type CopyInTurn<'a> = Box<dyn FnOnce() -> std::io::Result<String> + 'a>;

/// Makes the daily copy of database `id` (its file `path`) at `now`, claimed among the processes of
/// the data directory in `catalog` (`crate::catalog::daily`). `turn` runs the copy in the
/// database's copy turn (`BasePool::with_copy_turn`; `None` means no turn: the claim is given up,
/// and a later look copies it). `Ok(None)` if it was already made that day or another process is
/// making it now.
pub fn daily_copy_of(
    catalog: &crate::catalog::Catalog,
    layout: &crate::paths::Layout,
    id: &str,
    path: &Path,
    now: NaiveDateTime,
    turn: impl FnOnce(CopyInTurn<'_>) -> Option<std::io::Result<String>>,
) -> Result<Option<String>, Error> {
    let day = now.date();
    match daily::claim(catalog, id, day, now)? {
        daily::Claim::Mine => {}
        daily::Claim::Done | daily::Claim::Busy => return Ok(None),
    }
    let finish = |made: Result<&str, &str>| {
        if let Err(e) = daily::finish(catalog, id, day, now, made) {
            tracing::warn!(base = %id, "позначку щоденної копії не записано: {e}");
        }
    };
    if backups::has_daily(layout, id, day) {
        finish(Ok(""));
        return Ok(None);
    }
    let made = turn(Box::new(|| {
        backups::create_at(path, layout, id, &Reason::Daily, now)
    }));
    match made {
        Some(Ok(file)) => {
            finish(Ok(&file));
            Ok(Some(file))
        }
        Some(Err(e)) => {
            finish(Err(&e.to_string()));
            Err(Error::internal(format!("щоденна резервна копія: {e}")))
        }
        None => {
            if let Err(e) = daily::release(catalog, id, day) {
                tracing::warn!(base = %id, "позначку щоденної копії не знято: {e}");
            }
            Ok(None)
        }
    }
}

/// The daily copy of the data directory's catalog.
pub struct CatalogCopy {
    server: Server,
}

impl CatalogCopy {
    pub fn new(server: Server) -> CatalogCopy {
        CatalogCopy { server }
    }
}

impl ServiceJob for CatalogCopy {
    fn kind(&self) -> JobKind {
        JobKind::CatalogCopy
    }
    fn base(&self) -> Option<String> {
        Some(daily::CATALOG_COPY.to_string())
    }
    fn needs(&self) -> Needs {
        Needs {
            heavy: false,
            disk: self.server.live().and_then(|l| {
                l.services()
                    .bases()
                    // saturate: a data directory that is not on a disk the system tells: one disk
                    .ok()
                    .map(|d| disk_of(&d.layout().backups_root()))
            }),
        }
    }
    fn run(&mut self, _env: &JobEnv<'_>) -> Progress {
        let Some(live) = self.server.live() else {
            return Progress::Done;
        };
        if let Err(e) = catalog_copy(&live) {
            tracing::warn!("щоденну копію каталогу не створено: {e}");
        }
        Progress::Done
    }
}

/// Makes the daily copy of the catalog, `backups/_catalog/<час>_daily.db`: once a day across the
/// processes, on a separate copy connection.
pub fn catalog_copy(live: &Live) -> Result<Option<String>, Error> {
    let dir = live.services().bases()?;
    let now = dir.now();
    let day = now.date();
    let catalog = dir.catalog();
    if backups::has_daily(dir.layout(), daily::CATALOG_COPY, day) {
        return Ok(None);
    }
    match daily::claim(catalog, daily::CATALOG_COPY, day, now)? {
        daily::Claim::Mine => {}
        daily::Claim::Done | daily::Claim::Busy => return Ok(None),
    }
    let made = backups::create_at(
        catalog.path(),
        dir.layout(),
        daily::CATALOG_COPY,
        &Reason::Daily,
        now,
    );
    let finished = match &made {
        Ok(file) => daily::finish(catalog, daily::CATALOG_COPY, day, now, Ok(file)),
        Err(e) => daily::finish(catalog, daily::CATALOG_COPY, day, now, Err(&e.to_string())),
    };
    if let Err(e) = finished {
        tracing::warn!("позначку копії каталогу не записано: {e}");
    }
    made.map(Some)
        .map_err(|e| Error::internal(format!("копія каталогу: {e}")))
}

/// The WAL checkpoint of an open database.
pub struct Checkpoint {
    server: Server,
    id: String,
    tries: u32,
}

impl Checkpoint {
    pub fn new(server: Server, id: &str) -> Checkpoint {
        Checkpoint {
            server,
            id: id.to_string(),
            tries: 0,
        }
    }
}

/// How many times a checkpoint that found the write connection busy is tried again.
const CHECKPOINT_TRIES: u32 = 12;

impl ServiceJob for Checkpoint {
    fn kind(&self) -> JobKind {
        JobKind::Checkpoint
    }
    fn base(&self) -> Option<String> {
        Some(self.id.clone())
    }
    fn needs(&self) -> Needs {
        Needs {
            heavy: false,
            disk: self
                .server
                .live()
                .and_then(|l| l.services().pool.file_of(&self.id))
                .map(|p| disk_of(&p)),
        }
    }
    fn run(&mut self, _env: &JobEnv<'_>) -> Progress {
        let Some(live) = self.server.live() else {
            return Progress::Done;
        };
        match checkpoint(&live, &self.id) {
            Some(Ok(_)) => Progress::Done,
            Some(Err(e)) => {
                tracing::warn!(base = %self.id, "контрольну точку WAL не зроблено: {e}");
                Progress::Done
            }
            // The write connection is busy: retry a little later, while the database is open.
            None if self.tries < CHECKPOINT_TRIES && live.services().pool.is_open(&self.id) => {
                self.tries += 1;
                Progress::Again(Duration::from_secs(5))
            }
            None => Progress::Done,
        }
    }
}

/// What a checkpoint did (`PRAGMA wal_checkpoint`: busy, frames of the WAL, frames moved).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Checkpointed {
    pub truncate: bool,
    pub busy: bool,
    pub log: i64,
    pub moved: i64,
}

/// Runs `wal_checkpoint(RESTART)` (`TRUNCATE` past [`WAL_TRUNCATE_PAST`]) on the write connection
/// of open database `id` if it is free now; `None` if it is busy or the database is not open.
pub fn checkpoint(live: &Live, id: &str) -> Option<Result<Checkpointed, Error>> {
    let pool = &live.services().pool;
    // saturate: a database that is not open has no WAL to measure
    let wal = pool.file_of(id).map_or(0, |p| {
        let mut w = p.into_os_string();
        w.push("-wal");
        // saturate: no WAL: 0 bytes
        std::fs::metadata(PathBuf::from(w)).map_or(0, |m| m.len())
    });
    // A read in progress keeps its WAL snapshot, and a checkpoint that waited for it would hold the
    // write connection, so use `PASSIVE` then.
    let truncate = wal > WAL_TRUNCATE_PAST && !pool.reads_under_way(id);
    let mode = if pool.reads_under_way(id) {
        store::CheckpointMode::Passive
    } else if truncate {
        store::CheckpointMode::Truncate
    } else {
        store::CheckpointMode::Restart
    };
    pool.try_write(id, |conn| {
        let done = store::wal_checkpoint(conn, mode)?;
        Ok(Checkpointed {
            truncate,
            busy: done.busy,
            log: done.log,
            moved: done.moved,
        })
    })
}

/// Copies past the retention rule in every directory of `backups/`, and trash past its days.
pub struct PruneBackups {
    server: Server,
}

impl PruneBackups {
    pub fn new(server: Server) -> PruneBackups {
        PruneBackups { server }
    }
}

impl ServiceJob for PruneBackups {
    fn kind(&self) -> JobKind {
        JobKind::PruneBackups
    }
    fn base(&self) -> Option<String> {
        None
    }
    fn needs(&self) -> Needs {
        Needs {
            heavy: false,
            disk: self.server.live().and_then(|l| {
                l.services()
                    .bases()
                    // saturate: a data directory that is not on a disk the system tells: one disk
                    .ok()
                    .map(|d| disk_of(&d.layout().backups_root()))
            }),
        }
    }
    fn run(&mut self, _env: &JobEnv<'_>) -> Progress {
        let Some(live) = self.server.live() else {
            return Progress::Done;
        };
        if let Ok(dir) = live.services().bases() {
            prune_backups(dir.layout(), dir.now());
        }
        Progress::Done
    }
}

/// Removes the copies past the retention rule in every directory of `backups/` and the trash
/// entries past their days.
pub fn prune_backups(layout: &crate::paths::Layout, now: NaiveDateTime) {
    for id in backups::backup_dirs(layout) {
        if let Err(e) = backups::prune(layout, &id, now, None) {
            tracing::warn!(base = %id, "старі резервні копії не прибрано: {e}");
        }
    }
    match backups::purge_trash(layout, now) {
        Ok(removed) if !removed.is_empty() => {
            tracing::info!("з кошика остаточно видалено: {}", removed.join(", "));
        }
        Ok(_) => {}
        Err(e) => tracing::warn!("кошик не очищено: {e}"),
    }
}

/// The ended sessions of an open database older than [`SESSIONS_KEPT_DAYS`].
pub struct PruneSessions {
    server: Server,
    id: String,
}

impl PruneSessions {
    pub fn new(server: Server, id: &str) -> PruneSessions {
        PruneSessions {
            server,
            id: id.to_string(),
        }
    }
}

/// The ended sessions removed in one transaction (a slice of the job).
const SESSIONS_A_SLICE: i64 = 1000;

impl ServiceJob for PruneSessions {
    fn kind(&self) -> JobKind {
        JobKind::PruneSessions
    }
    fn base(&self) -> Option<String> {
        Some(self.id.clone())
    }
    fn run(&mut self, _env: &JobEnv<'_>) -> Progress {
        let Some(live) = self.server.live() else {
            return Progress::Done;
        };
        match prune_sessions(&live, &self.id, crate::clock::now()) {
            Ok(n) if n >= SESSIONS_A_SLICE => Progress::Again(Duration::from_millis(200)),
            Ok(_) => Progress::Done,
            Err(e) => {
                tracing::warn!(base = %self.id, "завершені сеанси не прибрано: {e}");
                Progress::Done
            }
        }
    }
}

/// Removes up to [`SESSIONS_A_SLICE`] sessions of open database `id` that ended more than
/// [`SESSIONS_KEPT_DAYS`] before `now` (one short transaction through the queue of the database); a
/// database that is not open is not opened for this. Returns how many were removed.
pub fn prune_sessions(
    live: &Live,
    id: &str,
    now: chrono::DateTime<chrono::Utc>,
) -> Result<i64, Error> {
    let pool = &live.services().pool;
    if !pool.is_open(id) {
        return Ok(0);
    }
    let cutoff = engine::Stamp::at(now - chrono::Duration::days(SESSIONS_KEPT_DAYS)).to_string();
    let open = || Err(Error::internal(format!("база «{id}» не відкрита")));
    // Through the session writer (`crate::auth::life`): it opens the transaction itself, so there
    // must be no outer one, or the writer rejects a write whose commit nobody watches.
    let tokens = pool.live_tokens();
    pool.with_write(id, open, |conn| {
        let (n, _) = tokens.write(conn, |tx| tx.prune_ended(&cutoff, SESSIONS_A_SLICE))?;
        // saturate: a count of removed rows never passes i64
        Ok(i64::try_from(n).unwrap_or(i64::MAX))
    })
}

#[cfg(test)]
mod tests {
    use chrono::Timelike;

    use super::*;

    fn second_of(t: NaiveTime) -> u32 {
        t.num_seconds_from_midnight()
    }

    fn at(s: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M:%S").unwrap()
    }

    #[test]
    fn the_moments_of_the_bases_spread_over_the_day() {
        let ids: Vec<String> = (0..48).map(|n| format!("b-{n:04}")).collect();
        let mut hours: Vec<u32> = ids.iter().map(|id| moment_of(id).hour()).collect();
        hours.sort_unstable();
        hours.dedup();
        assert!(
            hours.len() >= 12,
            "48 bases over at least 12 hours: {hours:?}"
        );
        assert_eq!(moment_of("b-0001"), moment_of("b-0001"));
        assert!(second_of(moment_of("b-0001")) < 86_400);
    }

    #[test]
    fn a_daily_copy_is_due_at_its_moment_or_past_its_deadline() {
        let id = "b-0001";
        let m = moment_of(id);
        let day = |d: u32, t: NaiveTime| at(&format!("2026-12-{d:02} 00:00:00")).date().and_time(t);
        let after = m + chrono::Duration::minutes(1);
        // Yesterday's copy: due at its moment today, not before.
        let copied = day(9, m);
        if m >= NaiveTime::from_hms_opt(0, 1, 0).unwrap() {
            let before = m - chrono::Duration::minutes(1);
            assert!(!daily_due(id, Some(copied), day(10, before)));
        }
        assert!(daily_due(id, Some(copied), day(10, after)));
        // Today's copy: not again today.
        assert!(!daily_due(id, Some(day(10, m)), day(10, after)));
        // A copy a day old is due immediately (the server was stopped at its time).
        assert!(daily_due(id, Some(copied), copied + DAILY_DEADLINE));
        // No copy yet: due at its time.
        assert!(daily_due(id, None, day(10, after)));
    }
}
