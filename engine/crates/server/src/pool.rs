//! `BasePool`: the open databases of the server.
//!
//! A request's database comes from its token, never from a «current base» of the process. For every
//! open database, the pool keeps:
//! * **one write connection with a queue**: the database's write semaphore (one permit, `tokio`,
//!   FIFO). A writing call waits for it *before* `spawn_blocking` ([`BasePool::lease`]), so a
//!   waiting call takes no thread and its wait is a plain `timeout` ([`PoolLimits::write_wait`],
//!   then 1009 `BUSY`). The queue rejects nothing before that;
//! * **a few read connections** ([`PoolLimits::readers`], WAL): `App::prepare_connection`, then
//!   `PRAGMA query_only=ON`. A read runs in its own snapshot and waits for no write. Only calls
//!   that never write, not even inside a `dry_run`, come here (routed by `crate::rpc::plan`); a
//!   write on a read connection is an error, never a silent write.
//!
//! A request holds a [`Lease`] on its database for the whole message: the permit and the first
//! connection it checked out, so the token check and the call run on one connection (`rpc.rs`). The
//! lease lives in a thread local of the blocking thread ([`enter`]), so the code under it
//! (`Services::with_base`, the use cases) finds it without passing it along.
//!
//! * The caller's opener opens a database on its first write (migrations, the backup before them,
//!   the daily copy); a read of a database not yet open goes to the write connection.
//! * At most [`PoolLimits::max_open`] databases stay open, and one idle for
//!   [`PoolLimits::idle_close`] is closed. The sweeper thread does both, never a request thread. It
//!   closes a database only when all its permits are free, keeps them while the connections are
//!   checkpointed (`wal_checkpoint(TRUNCATE)`) and closed, and only then removes the database from
//!   the map. A request that arrives meanwhile waits for the permits and reopens the database
//!   afterwards, never alongside the old connection.
//! * **Closing a database** ([`BasePool::with_closed`] for restore, delete, copy;
//!   [`BasePool::with_exclusive`] for reset): take all the read permits, then the write permit (the
//!   queue keeps new requests waiting), close every connection with a checkpoint and forget the
//!   file's chart of accounts. The caller then works with the file; the database reopens on its
//!   next request.
//! * **File identity** (device and inode; on Windows, the creation time) is compared with the one
//!   recorded at opening whenever a connection is handed out. If a file was replaced outside the
//!   server, the pool closes the whole database (taking every permit, as closing does, so requests
//!   still on the old file finish first) and only then opens the new file. The connections to the
//!   old file are closed with `SQLITE_FCNTL_PERSIST_WAL` and without a checkpoint: closing the last
//!   of them must not delete the `-wal` and `-shm` now at that name (they may belong to the new
//!   file). The pool removes the old `-wal` left at the name itself, so its frames are never
//!   applied to the new file.
//! * **Trial runs in the queue** (`engine::platform::trial`): every write lease has a rank
//!   ([`Rank`]): a write that keeps something, a trial a user waits for (`INTERACTIVE`, a dry run),
//!   a computation (`COMPUTATION`), or the background (`writers::in_background`). The rank comes
//!   from the class of a single-trial-run message ([`BasePool::lease_as`]) or of a trial element of
//!   a batch ([`with_write_rank`]). A trial waits in the queue with its rank, not as a writer, so
//!   the trial in progress gives way only to a higher rank (`engine::platform::writers`). If the
//!   permit reaches it while a higher-ranked waiter is queued, it gives the permit back and waits
//!   again behind that waiter ([`Slot::admit`]). So a writer waits only for the trial in progress,
//!   however many trials waited before it. **Not forever:** once a trial has been giving the permit
//!   back to higher ranks for as long as its patience allows, it stops. The time counts from the
//!   first time it gave the permit back (a wait behind an equal rank, such as the other computation
//!   of the closing screen, costs it nothing). A trial a user waits for then keeps the permit,
//!   after [`engine::platform::trial::last_limit`], with the last-attempt place (it runs to the end
//!   within its hold limit, [`Lease::holds_place`]). A computation, after the longer
//!   [`engine::platform::trial::computation_patience`], gives way without holding the writer and
//!   answers 1009 `GAVE_WAY`. So a preview still answers under nonstop writes, and a computation
//!   answers 1009 only when the database stays busy for long (one stopped under way runs again
//!   for as long: `crate::TrialAgain`). The permit holder gets the place only
//!   while no queued write has already waited for one ([`Slot::take_place`]): a write waits for one
//!   last attempt at most.
//! * **Writes «if free»** ([`BasePool::try_write`]): the service writes of
//!   `crate::jobs::ServiceWrites` (a session's `last_seen_at`, the use of an agent token) take the
//!   write connection only when nobody holds or waits for it; past their staleness bound they go
//!   through the queue.
//! * **Heavy work** ([`BasePool::heavy`]): a [`ReadClass::SlowOnLargeData`] read waits for one of
//!   the process's heavy work permits (`crate::jobs::HeavyPermits`: every core but one, in rotation
//!   across databases) before its database's computation permit; its lease holds both.
//! * **Copy turn** ([`BasePool::with_copy_turn`]): a copy of a database reads its file on its own
//!   connection (`crate::backups`), with no connection or permit of the reads or of the queue;
//!   closing the database (restore, delete, reset) waits for a copy in progress.
//! * **End of the pool** ([`BasePool::shutdown`]) is tied to its owner (`Services`), not to the
//!   last `Arc`: the sweeper and the daily copy hold the pool briefly through a `Weak` and must not
//!   end up closing it later on their own thread, while the owner already treats the files as
//!   closed (a test reading the file, a command copying it). After shutdown every connection is
//!   closed with a checkpoint, and nothing opens a database again.
//!
//! **Lock order** (no cycles): the slot map is locked only for lookups and never while waiting; a
//! slot's state mutex only to take or return a connection. Permits: a request holds the permits of
//! at most one database, its own, and waits for no other while holding them (a server use case
//! takes them one at a time). Closing a database takes the read permits *before* the write permit,
//! and nobody waits for a read permit while holding the write one: a read lease that needs the
//! write connection gives back its read permit before waiting for the write permit, and a writer
//! that finds the file replaced gives back the write permit before closing the database in that
//! order. Every wait has a deadline ([`PoolLimits::write_wait`]) and queues on its semaphore
//! (FIFO), on a blocking thread too ([`Slot::acquire_until`]).
//!
//! **Panics.** A panic inside a call leaves the pool as it was: the lease goes back to the thread
//! local of its (reused) blocking thread, a connection checked out for a closure goes back to its
//! slot, and a panic while opening (a migration) leaves the database closed, not «checked out»
//! forever.

use std::cell::RefCell;
use std::collections::HashMap;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, Weak};
use std::task::{Context, Poll, Wake, Waker};
use std::time::{Duration, Instant};

use engine::error::BusyKind;
use engine::platform::writers::Rank;
use engine::usecase::ReadClass;
use engine::{App, Error};
use rusqlite::Connection;
use tokio::sync::{OwnedSemaphorePermit, Semaphore, TryAcquireError};

use crate::auth::life::LiveTokens;

/// How the pool keeps databases: how many and for how long, how many read connections, and how long
/// a write waits. Every profile uses these defaults; the server configuration
/// (`AppState::with_pool_limits`) changes them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PoolLimits {
    /// The most databases open at once (past it, the least recently used idle one closes). The
    /// default depends on the node's memory (`crate::jobs::max_open_for`).
    pub max_open: usize,
    /// A database with no requests for this long is closed (with a checkpoint).
    pub idle_close: Duration,
    /// Read connections per database (with 0, reads go to the write connection). A database takes
    /// this value when it enters the pool.
    pub readers: usize,
    /// How long a write waits in its database's queue before 1009 `BUSY` (this also applies to a
    /// read waiting for a closed database and to a closing waiting for the database's requests).
    pub write_wait: Duration,
}

/// Default number of read connections per database.
pub const DEFAULT_READERS: usize = 4;

/// Default wait of a write in the queue: 50 s. It is longer than the longest single-call write
/// measured: a step of `infobase.demo.extend` (one month of the high-volume demo database) takes up
/// to 46 s, and closing a month of the largest database about 14 s. It is shorter than the client's
/// wait for a response (60 s, `RpcClient.timeout`), so the client gets 1009 and repeats the call
/// itself instead of giving up on a timeout.
pub const DEFAULT_WRITE_WAIT: Duration = Duration::from_secs(50);

impl Default for PoolLimits {
    fn default() -> Self {
        PoolLimits {
            max_open: crate::jobs::max_open_for(crate::jobs::total_memory()),
            idle_close: Duration::from_secs(10 * 60),
            readers: DEFAULT_READERS,
            write_wait: DEFAULT_WRITE_WAIT,
        }
    }
}

/// How a message reaches its database (`crate::rpc::plan`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Route {
    /// Only calls that never write: a read connection.
    Read,
    /// The write connection, through the queue.
    Write,
}

impl Route {
    /// The route of a message made of both parts.
    pub fn and(self, other: Route) -> Route {
        match (self, other) {
            (Route::Write, _) | (_, Route::Write) => Route::Write,
            (Route::Read, Route::Read) => Route::Read,
        }
    }
}

/// The identity of a file: a replaced file has another one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct FileId {
    #[cfg(unix)]
    dev: u64,
    #[cfg(unix)]
    ino: u64,
    /// `std::os::windows::fs::MetadataExt::file_index` is not stable (rust issue 63010). The
    /// creation time changes when a copy or rename overwrites the file, and SQLite on Windows opens
    /// files without `FILE_SHARE_DELETE`, so an open database cannot be replaced there anyway.
    #[cfg(windows)]
    created: u64,
}

fn file_id(path: &Path) -> Option<FileId> {
    let meta = std::fs::metadata(path).ok()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        Some(FileId {
            dev: meta.dev(),
            ino: meta.ino(),
        })
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        Some(FileId {
            created: meta.creation_time(),
        })
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = meta;
        None
    }
}

/// An open database's file and its identity at opening, plus the identities of its `-wal` and
/// `-shm` at that time (in WAL mode they exist while a connection is open).
#[derive(Debug, Clone)]
struct OpenFile {
    path: PathBuf,
    id: Option<FileId>,
    wal: Option<FileId>,
    shm: Option<FileId>,
}

/// `<path><suffix>`: the `-wal` and `-shm` of a database file.
fn side_file(path: &Path, suffix: &str) -> PathBuf {
    let mut p = path.as_os_str().to_owned();
    p.push(suffix);
    PathBuf::from(p)
}

impl OpenFile {
    /// The file of `conn`; `None` for an in-memory database (which has no read connections).
    fn of(conn: &Connection) -> Option<OpenFile> {
        let path = conn.path().filter(|p| !p.is_empty())?;
        let path = PathBuf::from(path);
        let id = file_id(&path);
        // A read makes SQLite create `-wal` and `-shm` if missing (a new file), so their identities
        // are recorded now rather than guessed later.
        if let Err(e) = store::schema_object_count(conn) {
            // The identities are then those of the files as they are (none yet: `None`).
            tracing::debug!(file = %path.display(), "читання для -wal / -shm не вдалося: {e}");
        }
        let wal = file_id(&side_file(&path, "-wal"));
        let shm = file_id(&side_file(&path, "-shm"));
        Some(OpenFile { path, id, wal, shm })
    }

    /// Whether the file on disk is still the one that was opened.
    fn same(&self) -> bool {
        self.id.is_none() || file_id(&self.path) == self.id
    }

    /// The side files (`-wal`, `-shm`) at the name that are still the ones of the opening.
    fn own_side_files(&self) -> Vec<PathBuf> {
        [("-wal", self.wal), ("-shm", self.shm)]
            .into_iter()
            .filter_map(|(suffix, id)| {
                let path = side_file(&self.path, suffix);
                (id.is_some() && file_id(&path) == id).then_some(path)
            })
            .collect()
    }
}

/// A slot's contents, behind its briefly held state mutex.
#[derive(Default)]
struct State {
    /// The write connection when nobody has it checked out.
    writer: Option<Connection>,
    /// The write connection is checked out (by the holder of the write permit).
    writer_out: bool,
    /// The database is open: the write connection exists (here or checked out).
    open: bool,
    /// Idle read connections with the epoch they were opened in.
    idle: Vec<(u64, Connection)>,
    /// The open database's file (`None` if it is in memory or not open).
    file: Option<OpenFile>,
    /// Incremented on every opening and closing; a read connection from another epoch is closed
    /// when returned.
    epoch: u64,
}

/// One database in the pool.
struct Slot {
    write: Arc<Semaphore>,
    read: Arc<Semaphore>,
    /// Permits for computations ([`ReadClass::SlowOnLargeData`]): `readers − 1` (one if the
    /// database has a single reader), taken before a read permit, so one read connection is always
    /// left for interactive reads.
    computation: Arc<Semaphore>,
    /// The database's copy turn ([`BasePool::with_copy_turn`]): one permit. Closing the database
    /// takes it after the others, so it waits for a copy in progress.
    copy: Arc<Semaphore>,
    readers: u32,
    state: Mutex<State>,
    /// Time of the last request, in milliseconds since the pool's epoch.
    last_used: AtomicU64,
    /// The slot has left the pool (its semaphores are closed), so a request that waited for it
    /// looks the database up again.
    retired: AtomicBool,
    /// A connection the pool cannot reopen (`ledgerd serve --db`, an in-memory test database):
    /// never evicted, never closed for idleness.
    pinned: bool,
    /// Blocking threads currently queued for a slot permit (for tests: a waiter is in the queue).
    waiting: AtomicUsize,
    /// Asynchronous reads currently queued for a computation or read connection permit (for tests:
    /// a read waits behind others).
    reads_waiting: AtomicUsize,
    /// Requests currently queued for the write permit, both asynchronous ([`BasePool::lease`]) and
    /// blocking: the length of the queue a message joins ([`LeaseTimes::write_queue`]).
    write_queued: AtomicUsize,
    /// Those requests by rank: computations, trials a user waits for, and writes that keep
    /// something ([`Rank`]; the background is not counted). A trial that gets the permit gives it
    /// back to a higher rank ([`Slot::admit`]).
    queued: [AtomicUsize; 3],
    /// When each write of the queue that keeps something began to wait, by the number of its
    /// entry: the oldest is first ([`Slot::take_place`]).
    write_entries: Mutex<std::collections::BTreeMap<u64, Instant>>,
    /// The number of the next entry of [`Slot::write_entries`].
    next_entry: AtomicU64,
    /// When the last lease that held the place of the last attempt ended ([`PlaceHeld`]).
    place_ended: Mutex<Option<Instant>>,
    /// Counts the ended write leases of client messages ([`Lease::user_write`]): the background
    /// trial re-closing (`crate::trial_reclose`) checks a database again after them.
    user_writes: AtomicU64,
    /// When the last of them ended: the trial waits until the database has been free for a while.
    user_write_end: Mutex<Option<Instant>>,
}

/// The number of computation permits for a database with `readers` read connections: all but one,
/// so an interactive read never waits behind computations alone. A database with one reader cannot
/// hold one back.
fn computation_permits(readers: usize) -> usize {
    if readers > 1 { readers - 1 } else { readers }
}

/// A semaphore of a slot.
#[derive(Debug, Clone, Copy)]
enum Sem {
    Read,
    Write,
    Copy,
}

impl Slot {
    fn new(pinned: bool, readers: usize) -> Slot {
        const MAX_READERS: u16 = 64;
        // saturate: a reader count beyond u16 gets the largest reader pool, 64
        let readers = u16::try_from(readers).map_or(MAX_READERS, |r| r.min(MAX_READERS));
        Slot {
            write: Arc::new(Semaphore::new(1)),
            read: Arc::new(Semaphore::new(usize::from(readers))),
            computation: Arc::new(Semaphore::new(computation_permits(usize::from(readers)))),
            copy: Arc::new(Semaphore::new(1)),
            readers: u32::from(readers),
            state: Mutex::new(State::default()),
            last_used: AtomicU64::new(0),
            retired: AtomicBool::new(false),
            pinned,
            waiting: AtomicUsize::new(0),
            reads_waiting: AtomicUsize::new(0),
            write_queued: AtomicUsize::new(0),
            queued: Default::default(),
            write_entries: Mutex::default(),
            next_entry: AtomicU64::new(0),
            place_ended: Mutex::new(None),
            user_writes: AtomicU64::new(0),
            user_write_end: Mutex::new(None),
        }
    }

    /// A write lease of a message of a client has ended ([`Lease::user_write`]).
    fn user_write_ended(&self) {
        *self
            .user_write_end
            .lock()
            .unwrap_or_else(|p| p.into_inner()) = Some(Instant::now());
        self.user_writes.fetch_add(1, Ordering::SeqCst);
    }

    /// Joins the write permit queue as a waiter of `rank`. Returns how many were already queued and
    /// the place in the queue, which is given up on drop (also when the wait is abandoned because
    /// the client went away).
    fn join_write_queue(&self, rank: Rank) -> (usize, InQueue<'_>) {
        let before = self.write_queued.fetch_add(1, Ordering::SeqCst);
        if let Some(n) = self.queued_of(rank) {
            n.fetch_add(1, Ordering::SeqCst);
        }
        let entry = (rank == Rank::Write).then(|| {
            let n = self.next_entry.fetch_add(1, Ordering::SeqCst);
            lock(&self.write_entries).insert(n, Instant::now());
            n
        });
        // A running trial sees its database's queue (`engine::platform::writers`) and gives way to
        // a higher-ranked waiter; a database that is not open has no running trial.
        let engine = self
            .state()
            .file
            .as_ref()
            .map(|f| engine::platform::writers::waiting_as(&f.path, rank));
        (
            before,
            InQueue {
                slot: self,
                rank,
                entry,
                _engine: engine,
            },
        )
    }

    /// The write permit queue counter for `rank` (the background has none).
    fn queued_of(&self, rank: Rank) -> Option<&AtomicUsize> {
        match rank {
            Rank::Computation => Some(&self.queued[0]),
            Rank::Interactive => Some(&self.queued[1]),
            Rank::Write => Some(&self.queued[2]),
            Rank::Background => None,
        }
    }

    /// Whether a waiter ranked above `rank` is in the write permit queue.
    fn higher_queued(&self, rank: Rank) -> bool {
        let n = |i: usize| self.queued[i].load(Ordering::SeqCst);
        match rank {
            Rank::Write => false,
            Rank::Interactive => n(2) > 0,
            Rank::Computation => n(1) + n(2) > 0,
            Rank::Background => n(0) + n(1) + n(2) > 0,
        }
    }

    /// Decides what a lease of `turn` that got the write permit does with it (see the module doc);
    /// `yielding` is the time since it first gave the permit back ([`Yielding`]). It keeps the
    /// permit (with the last-attempt place, [`Slot::take_place`]), gives it back and waits again
    /// behind a higher-ranked waiter (its trial would give way to that waiter at its first check
    /// anyway, and a writer behind two trials would wait for both), or gives way without running.
    /// Past its patience a trial no longer gives the permit back (under nonstop writes it would
    /// wait until 1009 `BUSY`). A trial a user waits for then keeps it as the last attempt, after
    /// [`engine::platform::trial::last_limit`]; a computation answers 1009 `GAVE_WAY` without
    /// holding the writer, after [`engine::platform::trial::computation_patience`]. Patience counts
    /// from the first time it gave the permit back, not from joining the queue: a wait behind an
    /// equal rank (the closing screen asks for both the repost impact and its check) does not count
    /// as losing the permit to writes. A message's last attempt ([`Turn::LastAttempt`]) keeps the
    /// permit only with the place. The background gives way to everyone until its deadline.
    fn admit(self: &Arc<Self>, turn: Turn, yielding: Duration) -> Admit {
        let rank = turn.rank();
        let higher = self.higher_queued(rank);
        let patience = match rank {
            Rank::Computation => engine::platform::trial::computation_patience(),
            Rank::Background | Rank::Interactive | Rank::Write => {
                engine::platform::trial::last_limit()
            }
        };
        let impatient = higher && yielding >= patience;
        let place = || match self.take_place() {
            Some(p) => Admit::Keep(Some(p)),
            None => Admit::Yield,
        };
        match (turn, rank) {
            (Turn::LastAttempt, _) => place(),
            (Turn::Trial(_), Rank::Interactive) if impatient => place(),
            (Turn::Trial(_), Rank::Computation) if impatient => Admit::GiveWay,
            (Turn::Write | Turn::Trial(_), _) if higher => Admit::Yield,
            (Turn::Write | Turn::Trial(_), _) => Admit::Keep(None),
        }
    }

    /// The last-attempt place for the holder of the write permit. None while a queued write has
    /// already waited for a last attempt (it started waiting before the last place ended), so a
    /// write waits for one last attempt at most, however many trials are past their patience. Only
    /// one lease holds it at a time, since only the permit holder takes it.
    fn take_place(self: &Arc<Self>) -> Option<PlaceHeld> {
        let oldest = lock(&self.write_entries).values().next().copied();
        let ended = *lock(&self.place_ended);
        match (oldest, ended) {
            (Some(write), Some(ended)) if write <= ended => None,
            _ => Some(PlaceHeld(Arc::clone(self))),
        }
    }

    /// Waits on a blocking thread for the write permit until `deadline`, as a lease of `rank` (a
    /// trial, see [`with_write_rank`], or the background), keeping it or giving it back per
    /// [`Slot::admit`]. Returns the permit and the last-attempt place. `Ok(None)` if the semaphore
    /// was closed (the slot retired); 1009 `GAVE_WAY` for a computation past its patience.
    fn acquire_write(
        self: &Arc<Self>,
        rank: Rank,
        deadline: Instant,
    ) -> Result<Option<(OwnedSemaphorePermit, Option<PlaceHeld>)>, Error> {
        let turn = Turn::Trial(rank);
        let mut yielding = Yielding::default();
        let _in_queue = self.join_write_queue(rank).1;
        loop {
            let mut queued = false;
            let got = block_on_until(self.write.clone().acquire_owned(), deadline, || {
                queued = true;
                self.waiting.fetch_add(1, Ordering::SeqCst);
            });
            if queued {
                self.waiting.fetch_sub(1, Ordering::SeqCst);
            }
            match got {
                Some(Ok(p)) => match self.admit(turn, yielding.so_far()) {
                    Admit::Keep(place) => return Ok(Some((p, place))),
                    Admit::Yield => {
                        yielding.gave_back();
                        drop(p);
                        std::thread::yield_now();
                    }
                    Admit::GiveWay => return Err(Error::busy(BusyKind::GaveWay)),
                },
                Some(Err(_)) => return Ok(None),
                None => return Err(busy()),
            }
        }
    }

    /// Counts an asynchronous read in [`Slot::reads_waiting`] while it waits for a permit of `sem`,
    /// which has none free now.
    fn read_waits_for(&self, sem: &Semaphore) -> Waits<'_> {
        if sem.available_permits() > 0 {
            return Waits(None);
        }
        self.reads_waiting.fetch_add(1, Ordering::SeqCst);
        Waits(Some(&self.reads_waiting))
    }

    fn sem(&self, which: Sem) -> &Arc<Semaphore> {
        match which {
            Sem::Read => &self.read,
            Sem::Write => &self.write,
            Sem::Copy => &self.copy,
        }
    }

    /// Waits on a blocking thread, at most `wait`, for `n` permits of one of the slot's semaphores.
    fn acquire(
        &self,
        which: Sem,
        n: u32,
        wait: Duration,
    ) -> Result<Option<OwnedSemaphorePermit>, Error> {
        self.acquire_until(which, n, Instant::now() + wait)
    }

    /// Waits for `n` permits until `deadline` (then 1009 `BUSY`), taking its turn in the
    /// semaphore's queue (FIFO) like asynchronous waits: a thread polling `try_acquire` would never
    /// win while the queue has waiters, since released permits go to them. `Ok(None)` if the
    /// semaphore was closed (the slot retired).
    fn acquire_until(
        &self,
        which: Sem,
        n: u32,
        deadline: Instant,
    ) -> Result<Option<OwnedSemaphorePermit>, Error> {
        let sem = self.sem(which).clone();
        match sem.clone().try_acquire_many_owned(n) {
            Ok(p) => return Ok(Some(p)),
            Err(TryAcquireError::Closed) => return Ok(None),
            Err(TryAcquireError::NoPermits) => {}
        }
        let mut queued = false;
        // The server's own write (reopening or closing the database) counts as a write that keeps
        // something; a trial waits through [`Slot::acquire_write`].
        let _in_queue = matches!(which, Sem::Write).then(|| self.join_write_queue(Rank::Write).1);
        let got = block_on_until(sem.acquire_many_owned(n), deadline, || {
            queued = true;
            self.waiting.fetch_add(1, Ordering::SeqCst);
        });
        if queued {
            self.waiting.fetch_sub(1, Ordering::SeqCst);
        }
        match got {
            Some(Ok(p)) => Ok(Some(p)),
            Some(Err(_)) => Ok(None),
            None => Err(busy()),
        }
    }

    /// Whether the database is open on a file that is no longer at its path.
    fn replaced(&self) -> bool {
        let st = self.state();
        st.open && st.file.as_ref().is_some_and(|f| !f.same())
    }

    fn state(&self) -> MutexGuard<'_, State> {
        // The dispatcher catches a panic inside a request, and transactions keep the connections
        // consistent, so a poisoned mutex still holds usable ones.
        self.state.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn is_open(&self) -> bool {
        self.state().open
    }

    /// Whether reads have their own connections: the database is open, file-backed and has readers.
    fn reads_apart(&self) -> bool {
        let st = self.state();
        self.readers > 0 && st.open && st.file.is_some()
    }

    /// Takes every permit of the slot without waiting; `None` if some request holds or waits for
    /// one.
    fn try_all(self: &Arc<Self>) -> Option<Permits> {
        let reads = match self.read.clone().try_acquire_many_owned(self.readers) {
            Ok(p) => p,
            // saturate: no free read permit means some request holds or waits for one, so the slot
            // is busy and gives none (see the function doc)
            Err(_) => return None,
        };
        let write = self.write.clone().try_acquire_owned().ok()?;
        let copy = self.copy.clone().try_acquire_owned().ok()?;
        Some(Permits {
            _reads: Some(reads),
            _write: Some(write),
            _copy: Some(copy),
        })
    }

    /// Takes out every connection (the caller holds every permit) and marks the database closed.
    fn take_all(&self) -> (Option<Connection>, Vec<Connection>, Option<OpenFile>) {
        let mut st = self.state();
        st.open = false;
        st.epoch += 1;
        let writer = st.writer.take();
        let idle = std::mem::take(&mut st.idle)
            .into_iter()
            .map(|(_, c)| c)
            .collect();
        (writer, idle, st.file.take())
    }
}

/// A place in a slot's write permit queue ([`Slot::join_write_queue`]): its counters, the entry of
/// a write that keeps something, and the engine waiter (held only so that it is dropped with the
/// place).
struct InQueue<'a> {
    slot: &'a Slot,
    rank: Rank,
    /// Its entry in [`Slot::write_entries`].
    entry: Option<u64>,
    _engine: Option<engine::platform::writers::Waiting>,
}

/// How long a queued lease has been giving the write permit back to higher ranks, counted from the
/// first time ([`Slot::admit`]; a wait behind an equal rank does not count).
#[derive(Debug, Default)]
struct Yielding(Option<Instant>);

impl Yielding {
    /// Records that the lease just gave the permit back.
    fn gave_back(&mut self) {
        self.0.get_or_insert_with(Instant::now);
    }

    /// Time since the lease first gave the permit back; zero before that.
    fn so_far(&self) -> Duration {
        match self.0 {
            Some(first) => first.elapsed(),
            None => Duration::ZERO,
        }
    }
}

/// What a lease that got the write permit does with it ([`Slot::admit`]).
enum Admit {
    /// Keeps it, with the place of the last attempt or without.
    Keep(Option<PlaceHeld>),
    /// Gives it back and waits again in the queue.
    Yield,
    /// Gives it back and answers 1009 `GAVE_WAY` (a computation past its patience).
    GiveWay,
}

/// How a write lease waits in its database's queue (see the module doc).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Turn {
    /// A write that keeps something, a read on the write connection.
    Write,
    /// A trial run of a rank: of its class, or of the background.
    Trial(Rank),
    /// The last attempt of a trial message a user waits for; it keeps the permit only with the
    /// last-attempt place ([`Lease::holds_place`]).
    LastAttempt,
}

impl Turn {
    /// The rank it waits as.
    pub fn rank(self) -> Rank {
        match self {
            Turn::Write => Rank::Write,
            Turn::Trial(rank) => rank,
            Turn::LastAttempt => Rank::Interactive,
        }
    }
}

/// The last-attempt place ([`Slot::take_place`]) of the lease holding the write permit. When it
/// ends, the writes that waited meanwhile count as having waited for their last attempt.
struct PlaceHeld(Arc<Slot>);

impl Drop for PlaceHeld {
    fn drop(&mut self) {
        *lock(&self.0.place_ended) = Some(Instant::now());
    }
}

/// A mutex of a slot: its value is changed in one statement, so a poisoned one is still whole.
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

/// An asynchronous read counted in [`Slot::reads_waiting`] until dropped
/// ([`Slot::read_waits_for`]).
struct Waits<'a>(Option<&'a AtomicUsize>);

impl Drop for Waits<'_> {
    fn drop(&mut self) {
        if let Some(n) = self.0 {
            n.fetch_sub(1, Ordering::SeqCst);
        }
    }
}

impl Drop for InQueue<'_> {
    fn drop(&mut self) {
        self.slot.write_queued.fetch_sub(1, Ordering::SeqCst);
        if let Some(n) = self.slot.queued_of(self.rank) {
            n.fetch_sub(1, Ordering::SeqCst);
        }
        if let Some(entry) = self.entry {
            lock(&self.slot.write_entries).remove(&entry);
        }
    }
}

/// How long a message waited for its database connection and held the write connection (for the
/// request log). `None` if the message did not take that connection.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LeaseTimes {
    /// The wait for a read connection (its permit).
    pub read_wait: Option<Duration>,
    /// Total time the message spent in the write connection queue, across all its waits (a read
    /// that finds the database closed waits for the write connection after its read permit).
    pub write_wait: Option<Duration>,
    /// How many other requests were in the write connection queue when the message first joined it.
    /// `Some(0)`: nobody, so it got the connection or waited only for its holder.
    pub write_queue: Option<usize>,
    /// From the write permit to the end of the message: how long the others waited for it.
    pub write_hold: Option<Duration>,
}

/// The clock of a [`Lease`], shared with the dispatcher: it still reads the times after the
/// lease ended on its blocking thread ([`Lease::clock`], [`LeaseClock::times`]).
#[derive(Debug, Clone, Default)]
pub struct LeaseClock(Arc<Mutex<Clock>>);

#[derive(Debug, Default)]
struct Clock {
    times: LeaseTimes,
    /// The write permit came at this moment and is still held.
    writes_since: Option<Instant>,
}

impl LeaseClock {
    fn clock(&self) -> MutexGuard<'_, Clock> {
        self.0.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn read_waited(&self, waited: Duration) {
        let mut c = self.clock();
        c.times.read_wait = Some(plus(c.times.read_wait, waited));
    }

    /// Records a wait of `waited` for the write permit in a queue of `queue` others, even if it was
    /// in vain: a message rejected with 1009 `BUSY` past the limit reports its wait and queue too.
    fn write_waited(&self, waited: Duration, queue: usize) {
        let mut c = self.clock();
        c.times.write_wait = Some(plus(c.times.write_wait, waited));
        c.times.write_queue.get_or_insert(queue);
    }

    /// The write permit came after `waited` in a queue of `queue` others.
    fn write_came(&self, waited: Duration, queue: usize) {
        self.write_waited(waited, queue);
        let mut c = self.clock();
        if c.writes_since.is_none() {
            c.writes_since = Some(Instant::now());
        }
    }

    /// The write permit was given back (the end of the lease, or a step between two permits).
    fn write_gone(&self) {
        let mut c = self.clock();
        if let Some(since) = c.writes_since.take() {
            c.times.write_hold = Some(plus(c.times.write_hold, since.elapsed()));
        }
    }

    /// The lease times; a write permit still held is counted up to now.
    pub fn times(&self) -> LeaseTimes {
        let c = self.clock();
        let mut times = c.times;
        if let Some(since) = c.writes_since {
            times.write_hold = Some(plus(times.write_hold, since.elapsed()));
        }
        times
    }
}

/// A time of a [`LeaseTimes`] that grows by `d` (the first `d` when there was none).
fn plus(total: Option<Duration>, d: Duration) -> Duration {
    match total {
        Some(t) => t.saturating_add(d),
        None => d,
    }
}

/// Permits held together (closing, retiring).
struct Permits {
    _reads: Option<OwnedSemaphorePermit>,
    _write: Option<OwnedSemaphorePermit>,
    _copy: Option<OwnedSemaphorePermit>,
}

/// The permits of a [`ReadClass::SlowOnLargeData`] read: a process-wide heavy work permit, taken
/// first, and a computation permit of its database. The lease of such a read holds both, so a
/// computation cannot run without its heavy work permit.
struct Computation {
    _heavy: crate::jobs::HeavyPermit,
    _base: OwnedSemaphorePermit,
}

/// What a [`Lease`] holds on its database (the permit is held but never read).
#[expect(dead_code, reason = "the permit is held for its drop, never read")]
enum Held {
    Read(OwnedSemaphorePermit),
    Write(OwnedSemaphorePermit),
    /// Between two permits: the lease gave one back to take another in the order of the locks
    /// (a read lease that needs the write connection; a writer that closes a replaced file).
    Between,
}

/// One message's access to its database: a queue permit and, once used, its connection. Taken
/// before `spawn_blocking` ([`BasePool::lease`]) and held on the blocking thread by [`enter`].
pub struct Lease {
    base: String,
    slot: Arc<Slot>,
    held: Held,
    /// The connection checked out by this lease: `(epoch, connection)` of a read one, the write
    /// connection under a write permit. Returned when the lease ends.
    conn: Option<(u64, Connection)>,
    /// The write lease of a message of a client through the queue (not a service write «if
    /// free», not the work of the server itself): its end is counted ([`BasePool::write_activity`]).
    user_write: bool,
    /// The permits of a computation of a read lease ([`ReadClass::SlowOnLargeData`]); dropped with
    /// the lease, after its read permit.
    _computation: Option<Computation>,
    /// The waits of the lease and how long it held the write connection (the log of requests).
    clock: LeaseClock,
    /// The place of the last attempt ([`Slot::take_place`]): its trial runs as the last attempt.
    place: Option<PlaceHeld>,
}

impl Lease {
    /// Whether the lease holds the last-attempt place (see the module doc); if so, a trial a user
    /// waits for runs as the last attempt (`engine::platform::trial::last_attempt`).
    pub fn holds_place(&self) -> bool {
        self.place.is_some()
    }

    /// The clock of the waits and the hold of this lease ([`LeaseTimes`]), readable after the
    /// lease has ended.
    pub fn clock(&self) -> LeaseClock {
        self.clock.clone()
    }

    /// The write permit `p`, after `waited` in a queue of `queue` others.
    fn hold_write(&mut self, p: OwnedSemaphorePermit, waited: Duration, queue: usize) {
        self.held = Held::Write(p);
        self.clock.write_came(waited, queue);
    }

    /// Gives the permit back so another can be taken in lock order.
    fn hold_between(&mut self) {
        if matches!(self.held, Held::Write(_)) {
            self.clock.write_gone();
            // A client write that takes the permit again later (a replaced file) is counted again
            // when it ends, so its end time is the latest one.
            if self.user_write {
                self.slot.user_write_ended();
            }
        }
        self.held = Held::Between;
    }

    pub fn base(&self) -> &str {
        &self.base
    }

    /// The lease has the write connection.
    pub fn writes(&self) -> bool {
        matches!(self.held, Held::Write(_))
    }
}

impl Drop for Lease {
    fn drop(&mut self) {
        // Release the place before passing on the permit, so the next holder sees the writes that
        // waited.
        drop(self.place.take());
        if matches!(self.held, Held::Write(_)) {
            self.clock.write_gone();
            if self.user_write {
                self.slot.user_write_ended();
            }
        }
        if let Some((epoch, conn)) = self.conn.take() {
            match self.held {
                Held::Write(_) => put_writer(&self.slot, conn),
                Held::Read(_) => put_reader(&self.slot, epoch, conn),
                // A connection is checked out only under a permit.
                Held::Between => close_reader(conn),
            }
        }
    }
}

/// What the current blocking thread holds: its message's leases and route.
#[derive(Default)]
struct ThreadHeld {
    leases: Vec<Lease>,
    /// Databases whose lease is taken out of `leases` while its connection runs a closure, so a
    /// nested use of the same database fails immediately instead of waiting on itself.
    busy: Vec<(String, bool)>,
    /// Whether the message only reads; if so, a database without a lease is read on a read
    /// connection.
    read_only: bool,
}

thread_local! {
    static HELD: RefCell<ThreadHeld> = RefCell::new(ThreadHeld::default());
    /// The rank of the write leases this thread takes in the queue ([`with_write_rank`]).
    static WRITE_RANK: std::cell::Cell<Rank> = const { std::cell::Cell::new(Rank::Write) };
}

/// Runs `f` with `rank` for the write leases this thread takes from the queue (a write to a
/// database without its message's lease: a batch element), so a user's trial run (of its class)
/// waits as a trial, not as a writer (see the module doc).
pub fn with_write_rank<T>(rank: Rank, f: impl FnOnce() -> T) -> T {
    #[repr(transparent)]
    struct Restore(Rank);
    impl Drop for Restore {
        fn drop(&mut self) {
            WRITE_RANK.with(|r| r.set(self.0));
        }
    }
    let _restore = Restore(WRITE_RANK.with(|r| r.replace(rank)));
    f()
}

/// The rank of a write lease of this thread: [`with_write_rank`], of the background inside
/// `writers::in_background`.
fn write_rank_here() -> Rank {
    engine::platform::writers::rank_here(WRITE_RANK.with(std::cell::Cell::get))
}

/// The lease of a message on its blocking thread; dropping it returns the connection and the
/// permit.
pub struct Entered {
    had_lease: bool,
    read_only: bool,
    /// How many databases were busy when the guard was created; the same number are busy when it
    /// ends.
    busy: usize,
    /// `!Send`: the guard ends on the thread it began on.
    _thread: std::marker::PhantomData<*const ()>,
}

/// Puts the lease of a message (if any) on the current thread for the duration of a job of the
/// server (a blocking thread of the runtime).
pub fn enter(lease: Option<Lease>, route: Route) -> Entered {
    enter_as(lease, route)
}

/// [`enter`] for a message handled outside a job of the server (tools, tests): the route only.
pub fn enter_tool(route: Route) -> Entered {
    enter_as(None, route)
}

fn enter_as(lease: Option<Lease>, route: Route) -> Entered {
    HELD.with(|h| {
        let mut h = h.borrow_mut();
        let entered = Entered {
            had_lease: lease.is_some(),
            read_only: h.read_only,
            busy: h.busy.len(),
            _thread: std::marker::PhantomData,
        };
        h.read_only = route == Route::Read;
        if let Some(l) = lease {
            h.leases.push(l);
        }
        entered
    })
}

impl Drop for Entered {
    fn drop(&mut self) {
        let lease = HELD.with(|h| {
            let mut h = h.borrow_mut();
            h.read_only = self.read_only;
            // Every use of a database inside the guard has ended ([`OnLease`] returns its lease
            // even on a panic); anything left would make this reused thread's next job see its
            // database «in use».
            debug_assert!(
                std::thread::panicking() || h.busy.len() == self.busy,
                "a base left busy on the thread"
            );
            h.busy.truncate(self.busy);
            if self.had_lease { h.leases.pop() } else { None }
        });
        // The connection and the permit go back outside the borrow of the thread local.
        drop(lease);
    }
}

/// A lease taken out of the thread local while its connection runs a closure, so a nested use of
/// the same database finds no connection (an error, not a deadlock). It is put back on drop, also
/// when the closure panics: the runtime reuses the blocking thread, and a stale «busy» entry would
/// reject every later use of the database on it.
struct OnLease {
    id: String,
    at: usize,
    lease: Option<Lease>,
}

impl OnLease {
    fn take(id: &str) -> Option<OnLease> {
        HELD.with(|h| {
            let mut h = h.borrow_mut();
            let at = h.leases.iter().rposition(|l| l.base == id)?;
            let lease = h.leases.remove(at);
            h.busy.push((id.to_string(), lease.writes()));
            Some(OnLease {
                id: id.to_string(),
                at,
                lease: Some(lease),
            })
        })
    }

    #[expect(
        clippy::expect_used,
        reason = "the lease is an `Option` only so that `Drop` can move it back: it is there until then"
    )]
    fn lease(&mut self) -> &mut Lease {
        self.lease.as_mut().expect("held until dropped")
    }

    /// The lease has the write connection now (a read lease may have taken it).
    fn mark_writes(&self) {
        let writes = self.lease.as_ref().is_some_and(Lease::writes);
        HELD.with(|h| {
            if let Some(b) = h
                .borrow_mut()
                .busy
                .iter_mut()
                .rev()
                .find(|(b, _)| *b == self.id)
            {
                b.1 = writes;
            }
        });
    }
}

impl Drop for OnLease {
    fn drop(&mut self) {
        let Some(lease) = self.lease.take() else {
            return;
        };
        let (id, at) = (&self.id, self.at);
        // A thread that ends drops the lease with its closure.
        #[expect(
            clippy::let_underscore_must_use,
            reason = "no thread local: the thread ends, and the lease is dropped with the closure (its connection goes back by its own `Drop`)"
        )]
        let _ = HELD.try_with(move |h| {
            let mut h = h.borrow_mut();
            if let Some(b) = h.busy.iter().rposition(|(b, _)| b == id) {
                h.busy.remove(b);
            }
            let at = at.min(h.leases.len());
            h.leases.insert(at, lease);
        });
    }
}

/// What the current thread holds of database `id`: `Some(true)` for its write connection,
/// `Some(false)` for a read one.
fn held_of(id: &str) -> Option<bool> {
    HELD.with(|h| {
        let h = h.borrow();
        h.leases
            .iter()
            .rev()
            .find(|l| l.base == id)
            .map(Lease::writes)
            .or_else(|| h.busy.iter().find(|(b, _)| b == id).map(|(_, w)| *w))
    })
}

/// Whether the current thread holds database `id`'s write connection through its message's lease.
/// If so, its next work on the database waits for nobody, while every other writer waits for it (a
/// document response is built after the lease is released: `crate::rpc`).
pub fn holds_write(id: &str) -> bool {
    held_of(id) == Some(true)
}

fn read_only_message() -> bool {
    HELD.with(|h| h.borrow().read_only)
}

fn busy() -> Error {
    Error::busy(BusyKind::Busy)
}

fn stopped() -> Error {
    Error::internal("сервер зупиняється: бази закрито")
}

fn nested() -> Error {
    Error::internal(
        "з'єднання бази вже використовується цим запитом (вкладене звернення до тієї самої бази)",
    )
}

/// What [`take_writer`] found.
enum Took {
    Conn(Connection),
    /// The database is open on a file replaced outside the server and must be closed first
    /// ([`BasePool::reclose`]).
    Replaced,
}

/// Takes `slot`'s write connection (the caller holds the write permit), opening the database with
/// `open` if needed.
fn take_writer<F: FnOnce() -> Result<Connection, Error>>(
    pool: &BasePool,
    slot: &Slot,
    open: &mut Option<F>,
) -> Result<Took, Error> {
    {
        let mut st = slot.state();
        if st.writer_out {
            return Err(nested());
        }
        if st.writer.is_some() && st.file.as_ref().is_some_and(|f| !f.same()) {
            return Ok(Took::Replaced);
        }
        if let Some(writer) = st.writer.take() {
            st.writer_out = true;
            return Ok(Took::Conn(writer));
        }
        st.writer_out = true;
    }
    // «checked out» only while the opening runs: an error or panic during it (a migration) leaves
    // the database closed, not checked out forever
    let mut opening = Opening { slot, armed: true };
    // Read under the write permit: a shutdown that set it waits for this permit, so an opening that
    // saw it unset is closed by that shutdown.
    if pool.is_shut() {
        return Err(stopped());
    }
    let open = open
        .take()
        .ok_or_else(|| Error::internal("базу вже відкривали в цьому зверненні"))?;
    let conn = open()?;
    opening.armed = false;
    let mut st = slot.state();
    st.file = OpenFile::of(&conn);
    st.open = true;
    st.epoch += 1;
    Ok(Took::Conn(conn))
}

/// An opening of the write connection in progress (see [`take_writer`]).
struct Opening<'a> {
    slot: &'a Slot,
    armed: bool,
}

impl Drop for Opening<'_> {
    fn drop(&mut self) {
        if self.armed {
            self.slot.state().writer_out = false;
        }
    }
}

/// The write connection of an open database, without opening one; `None` if it is not open, was
/// replaced or is checked out. It returns to the slot when the guard is dropped (also on a panic in
/// the closure).
fn take_open_writer(slot: &Slot) -> Option<CheckedOut<'_>> {
    let mut st = slot.state();
    if st.writer_out || !st.file.as_ref().is_none_or(OpenFile::same) {
        return None;
    }
    let conn = st.writer.take()?;
    st.writer_out = true;
    Some(CheckedOut {
        slot,
        conn: Some(conn),
    })
}

/// The write connection checked out of its slot for one closure.
struct CheckedOut<'a> {
    slot: &'a Slot,
    conn: Option<Connection>,
}

impl CheckedOut<'_> {
    #[expect(
        clippy::expect_used,
        reason = "the connection is an `Option` only so that `Drop` can move it back: it is there until then"
    )]
    fn conn(&mut self) -> &mut Connection {
        self.conn.as_mut().expect("held until dropped")
    }
}

impl Drop for CheckedOut<'_> {
    fn drop(&mut self) {
        if let Some(conn) = self.conn.take() {
            put_writer(self.slot, conn);
        }
    }
}

fn put_writer(slot: &Slot, conn: Connection) {
    let mut st = slot.state();
    st.writer = Some(conn);
    st.writer_out = false;
}

/// An idle or new read connection of `slot` (the caller holds a read permit). `None` if the
/// database has no separate reads (not open, or in memory) or its file was replaced (the writer
/// reopens it).
fn take_reader(pool: &BasePool, slot: &Slot) -> Option<Result<(u64, Connection), Error>> {
    let (epoch, path) = {
        let mut st = slot.state();
        if !st.open || slot.readers == 0 {
            return None;
        }
        let file = st.file.clone()?;
        if !file.same() {
            return None;
        }
        let epoch = st.epoch;
        while let Some((e, conn)) = st.idle.pop() {
            if e == epoch {
                return Some(Ok((e, conn)));
            }
            drop(conn);
        }
        (epoch, file.path)
    };
    Some(pool.open_reader(&path).map(|c| (epoch, c)))
}

fn put_reader(slot: &Slot, epoch: u64, conn: Connection) {
    let mut st = slot.state();
    if st.open
        && st.epoch == epoch
        && u32::try_from(st.idle.len()).is_ok_and(|idle| idle < slot.readers)
    {
        st.idle.push((epoch, conn));
    } else {
        drop(st);
        close_reader(conn);
    }
}

fn close_reader(conn: Connection) {
    if let Err((_, e)) = conn.close() {
        tracing::warn!("з'єднання читання не закрито коректно: {e}");
    }
}

/// Wakes the thread parked in [`block_on_until`].
struct Unpark(std::thread::Thread);

impl Wake for Unpark {
    fn wake(self: Arc<Self>) {
        self.0.unpark();
    }

    fn wake_by_ref(self: &Arc<Self>) {
        self.0.unpark();
    }
}

/// Runs `fut` on the current thread until it is ready or `deadline` passes (then returns `None` and
/// drops the future, so a semaphore wait leaves its queue). Calls `queued` once, when the first
/// poll is pending. No runtime is needed: `tokio::sync` semaphores work with any executor.
fn block_on_until<F: Future>(
    fut: F,
    deadline: Instant,
    queued: impl FnOnce(),
) -> Option<F::Output> {
    let waker = Waker::from(Arc::new(Unpark(std::thread::current())));
    let mut cx = Context::from_waker(&waker);
    let mut fut = std::pin::pin!(fut);
    let mut queued = Some(queued);
    loop {
        if let Poll::Ready(v) = fut.as_mut().poll(&mut cx) {
            return Some(v);
        }
        if let Some(q) = queued.take() {
            q();
        }
        let now = Instant::now();
        if now >= deadline {
            return None;
        }
        std::thread::park_timeout(deadline - now);
    }
}

/// One round of a closing's wait for its database's requests (it waits round after round).
const CLOSING_WAIT: Duration = Duration::from_secs(60);

/// Client write activity on an open database ([`BasePool::write_activity`]), which the background
/// trial re-closing (`crate::trial_reclose`) checks so as to run only while the database is free.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WriteActivity {
    /// Counter of client message write leases ended since startup.
    pub writes: u64,
    /// How long ago the last of them ended (`None` if none has yet).
    pub since_last: Option<Duration>,
    /// Whether the write connection is held or awaited right now.
    pub busy: bool,
}

/// Work on a write connection queued for later (`BasePool::write_soon`).
pub type WriteJob = Box<dyn FnOnce(&mut Connection) -> Result<(), Error> + Send>;

/// The server's open databases.
pub struct BasePool {
    slots: Mutex<HashMap<String, Arc<Slot>>>,
    max_open: AtomicUsize,
    idle_close_ms: AtomicU64,
    readers: AtomicUsize,
    write_wait_ms: AtomicU64,
    epoch: Instant,
    /// The application: it prepares read connections, and a closed database drops its chart of
    /// accounts from it. `None` for a pool of plain connections (unit tests).
    app: OnceLock<Arc<App>>,
    /// The process's cache of live tokens (`crate::auth::life`). Every connection lease is a scope
    /// of it, the one boundary after which a write that may have ended a token clears it.
    /// `crate::services::Services` gives the same cache to its `AuthService`.
    live: LiveTokens,
    /// The databases this pool serves, each with its requirement that every write to its file that
    /// may end a token happens within a lease (`engine::platform::token_life::require_scope`);
    /// dropped when the pool closes its databases.
    required: Mutex<HashMap<PathBuf, engine::platform::token_life::Required>>,
    /// Wakes the sweeper when a database is opened beyond `max_open`.
    wake: Arc<(Mutex<bool>, Condvar)>,
    /// One sweep at a time (the sweeper thread, a test).
    sweeping: Mutex<()>,
    /// How many times requests checked out a database connection (for tests: a call checks its
    /// session and runs on one connection, one acquisition). Service writes «if free» and the copy
    /// connection are not counted.
    acquisitions: AtomicU64,
    /// How many times a service write «if free» took the write connection ([`BasePool::try_write`];
    /// for tests: a delegated agent token call takes none).
    free_writes: AtomicU64,
    /// Whether [`BasePool::shutdown`] was called; after that no database is opened again and no
    /// copy is made.
    shut: AtomicBool,
    /// The heavy work of the process ([`BasePool::heavy`]).
    heavy: crate::jobs::HeavyPermits,
}

impl BasePool {
    /// A pool with the default limits and its sweeper thread (it stops with the pool).
    pub fn start() -> Arc<BasePool> {
        let limits = PoolLimits::default();
        let pool = Arc::new(BasePool {
            slots: Mutex::new(HashMap::new()),
            max_open: AtomicUsize::new(limits.max_open),
            idle_close_ms: AtomicU64::new(millis(limits.idle_close)),
            readers: AtomicUsize::new(limits.readers),
            write_wait_ms: AtomicU64::new(millis(limits.write_wait)),
            epoch: Instant::now(),
            app: OnceLock::new(),
            live: LiveTokens::default(),
            required: Mutex::new(HashMap::new()),
            wake: Arc::new((Mutex::new(false), Condvar::new())),
            sweeping: Mutex::new(()),
            acquisitions: AtomicU64::new(0),
            free_writes: AtomicU64::new(0),
            shut: AtomicBool::new(false),
            heavy: crate::jobs::HeavyPermits::of_machine(),
        });
        spawn_sweeper(Arc::downgrade(&pool), pool.wake.clone());
        pool
    }

    /// The semaphore of the heavy work of the process: the computations of the pool and the
    /// heavy service jobs (`crate::jobs::JobQueue`) take its permits.
    pub fn heavy(&self) -> &crate::jobs::HeavyPermits {
        &self.heavy
    }

    /// Runs `f` on a connection of database `id`, opening it with `open` if needed. It is the
    /// connection the current thread's lease holds; without a lease, a read connection for a
    /// message that only reads, otherwise the write connection through the queue.
    ///
    /// The lease is a scope of the live token cache (`crate::auth::life`): every transaction ends
    /// inside it, and a write in it that may have ended a token clears the cache afterwards.
    pub fn with_conn<T>(
        &self,
        id: &str,
        open: impl FnOnce() -> Result<Connection, Error>,
        f: impl FnOnce(&mut Connection) -> Result<T, Error>,
    ) -> Result<T, Error> {
        self.live.watching(|| self.with_conn_leased(id, open, f))
    }

    /// Runs `f`, which is not expected to write, on a connection that sees the committed data of
    /// database `id`: a read connection, or the write connection if the thread's lease holds it.
    ///
    /// The lease is a scope of the live token cache (`crate::auth::life`): every transaction ends
    /// inside it, and a write in it that may have ended a token clears the cache afterwards.
    pub fn with_read<T>(
        &self,
        id: &str,
        open: impl FnOnce() -> Result<Connection, Error>,
        f: impl FnOnce(&mut Connection) -> Result<T, Error>,
    ) -> Result<T, Error> {
        self.live.watching(|| self.with_read_leased(id, open, f))
    }

    /// Runs `f` on the write connection of database `id`: the one from the thread's lease, or one
    /// obtained through the queue.
    ///
    /// The lease is a scope of the live token cache (`crate::auth::life`): every transaction ends
    /// inside it, and a write in it that may have ended a token clears the cache afterwards.
    pub fn with_write<T>(
        &self,
        id: &str,
        open: impl FnOnce() -> Result<Connection, Error>,
        f: impl FnOnce(&mut Connection) -> Result<T, Error>,
    ) -> Result<T, Error> {
        self.live.watching(|| self.with_write_leased(id, open, f))
    }

    /// Like [`Self::with_conn`] on the write connection, but with the database closed around it:
    /// every request for the database waits, `f` runs on the write connection, then every
    /// connection is closed with a checkpoint (`infobase.reset` rebuilds the database; the next
    /// request opens it afresh).
    ///
    /// The lease is a scope of the live token cache (`crate::auth::life`): every transaction ends
    /// inside it, and a write in it that may have ended a token clears the cache afterwards.
    pub fn with_exclusive<T>(
        &self,
        id: &str,
        open: impl FnOnce() -> Result<Connection, Error>,
        f: impl FnOnce(&mut Connection) -> Result<T, Error>,
    ) -> Result<T, Error> {
        self.live
            .watching(|| self.with_exclusive_leased(id, open, f))
    }

    /// A service write «if free»: runs `f` on the write connection of open database `id` only when
    /// nobody holds or waits for it (or the thread's lease holds it); `None` if the write was
    /// skipped.
    ///
    /// The lease is a scope of the live token cache (`crate::auth::life`): every transaction ends
    /// inside it, and a write in it that may have ended a token clears the cache afterwards.
    pub fn try_write<T>(
        &self,
        id: &str,
        f: impl FnOnce(&mut Connection) -> Result<T, Error>,
    ) -> Option<Result<T, Error>> {
        self.live.watching(|| self.try_write_leased(id, f))
    }

    /// Runs `f` while no other request of database `id` writes, passing it the write connection if
    /// the database is open, or `None` if not, without opening it (no migrations). A caller that
    /// only reads (the sessions of a database before a shutdown) uses its own connection to the
    /// file of a database that is not open. If the database's writes do not end within
    /// [`PoolLimits::write_wait`], the result is 1009 `BUSY` and the caller reports it, so a
    /// shutdown does not hang on a long write.
    ///
    /// The lease is a scope of the live token cache (`crate::auth::life`): every transaction ends
    /// inside it, and a write in it that may have ended a token clears the cache afterwards.
    pub fn with_slot<T>(
        &self,
        id: &str,
        f: impl FnOnce(Option<&mut Connection>) -> T,
    ) -> Result<T, Error> {
        self.live.watching(|| self.with_slot_leased(id, f))
    }

    /// Closes database `id` (every read, then the write; every connection with a checkpoint) and
    /// runs `f` while its requests wait, so the file can be copied, replaced or moved. A database
    /// that is not open is held the same way. It reopens on its next request. Waiting for running
    /// requests has no deadline (a closing is never rejected).
    ///
    /// The lease is a scope of the live token cache (`crate::auth::life`): every transaction ends
    /// inside it, and a write in it that may have ended a token clears the cache afterwards.
    pub fn with_closed<T>(&self, id: &str, f: impl FnOnce() -> T) -> T {
        self.live.watching(|| self.with_closed_leased(id, f))
    }

    /// The live token cache, whose scopes are this pool's leases.
    pub fn live_tokens(&self) -> &LiveTokens {
        &self.live
    }

    /// Marks the database of `conn` as served by this pool: until the pool closes its databases, a
    /// write to its file outside a lease that may end a token is rejected
    /// (`engine::platform::token_life::require_scope`).
    pub fn require_scope(&self, conn: &Connection) {
        if let Some(required) = engine::platform::token_life::require_scope(conn) {
            self.required
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .entry(required.file().to_path_buf())
                .or_insert(required);
        }
    }

    /// The application attached to the pool ([`BasePool::attach_app`]).
    pub(crate) fn attached_app(&self) -> Option<Arc<App>> {
        self.app.get().cloned()
    }

    /// Attaches the application of the server to the pool (once, when the state is built).
    pub fn attach_app(&self, app: Arc<App>) {
        if self.app.set(app).is_err() {
            tracing::warn!("пул баз уже має застосунок: повторне приєднання пропущено");
        }
    }

    /// Changes the limits (at startup, in tests). The number of read connections applies to
    /// databases that enter the pool afterwards.
    pub fn set_limits(&self, limits: PoolLimits) {
        self.max_open
            .store(limits.max_open.max(1), Ordering::Relaxed);
        self.idle_close_ms
            .store(millis(limits.idle_close), Ordering::Relaxed);
        self.readers.store(limits.readers, Ordering::Relaxed);
        self.write_wait_ms
            .store(millis(limits.write_wait), Ordering::Relaxed);
    }

    pub fn limits(&self) -> PoolLimits {
        PoolLimits {
            max_open: self.max_open.load(Ordering::Relaxed),
            idle_close: Duration::from_millis(self.idle_close_ms.load(Ordering::Relaxed)),
            readers: self.readers.load(Ordering::Relaxed),
            write_wait: self.wait(),
        }
    }

    fn wait(&self) -> Duration {
        Duration::from_millis(self.write_wait_ms.load(Ordering::Relaxed))
    }

    /// Pins `conn` as database `id` permanently (`ledgerd serve --db`): a file also gets read
    /// connections, while an in-memory database reads on its single connection.
    pub fn pin(&self, id: &str, conn: Connection) {
        let slot = Arc::new(Slot::new(true, self.readers.load(Ordering::Relaxed)));
        {
            let mut st = slot.state();
            st.file = OpenFile::of(&conn);
            st.writer = Some(conn);
            st.open = true;
            st.epoch = 1;
        }
        slot.last_used.store(self.now(), Ordering::Relaxed);
        self.map().insert(id.to_string(), slot);
    }

    /// A message's lease on database `id` (taken before `spawn_blocking`). It waits in the
    /// database's queue without a thread, at most [`PoolLimits::write_wait`] in total (then 1009
    /// `BUSY`). One limit covers the whole wait, however many queues it goes through (a read that
    /// finds the database closed once its read permit arrives waits for the write permit within the
    /// same limit), so the response arrives before the client gives up (60 s).
    pub async fn lease(&self, id: &str, route: Route) -> Result<Lease, Error> {
        self.lease_on(id, route, LeaseClock::default()).await
    }

    /// [`Self::lease`] that records its waits on `clock` ([`Lease::clock`]), so the caller (the
    /// request log) can read them even if the lease was rejected (1009 `BUSY` past the limit).
    pub async fn lease_on(
        &self,
        id: &str,
        route: Route,
        clock: LeaseClock,
    ) -> Result<Lease, Error> {
        self.lease_as(id, route, ReadClass::Fast, Turn::Write, clock)
            .await
    }

    /// [`Self::lease_on`] for a message of class `class`. A [`ReadClass::SlowOnLargeData`] read
    /// lease first takes one of the database's `readers − 1` computation permits, so the last read
    /// connection is left for interactive reads. A write lease waits in the queue according to its
    /// `turn` (a single-trial-run message with its class's rank, its last attempt for the
    /// last-attempt place, [`Lease::holds_place`]) and keeps the permit or gives it back per
    /// [`Slot::admit`] (see the module doc).
    pub async fn lease_as(
        &self,
        id: &str,
        route: Route,
        class: ReadClass,
        turn: Turn,
        clock: LeaseClock,
    ) -> Result<Lease, Error> {
        match self.lease_in(id, route, class, turn, true, clock).await? {
            Some(lease) => Ok(lease),
            None => Err(not_open(id)),
        }
    }

    /// [`Self::lease_on`]; with `create`, a database without a slot gets one. Otherwise returns
    /// `None`, so a write queued for an open database does not bring back the slot of one closed
    /// meanwhile.
    async fn lease_in(
        &self,
        id: &str,
        route: Route,
        class: ReadClass,
        turn: Turn,
        create: bool,
        clock: LeaseClock,
    ) -> Result<Option<Lease>, Error> {
        let started = tokio::time::Instant::now();
        let deadline = started + self.wait();
        // The time already spent on a read permit that arrived for a database closed meanwhile.
        let mut read_from = started;
        loop {
            let slot = if create {
                self.slot(id)
            } else {
                match self.map().get(id).cloned() {
                    Some(slot) => slot,
                    None => return Ok(None),
                }
            };
            if route == Route::Read && slot.reads_apart() {
                // A computation first takes a process-wide heavy work permit, then one of the
                // database's computation permits.
                let computation = if class == ReadClass::SlowOnLargeData {
                    let heavy =
                        match tokio::time::timeout_at(deadline, self.heavy.acquire(id)).await {
                            Err(_) => {
                                clock.read_waited(read_from.elapsed());
                                return Err(busy());
                            }
                            Ok(h) => h,
                        };
                    let c = slot.computation.clone().acquire_owned();
                    let got = {
                        let _waits = slot.read_waits_for(&slot.computation);
                        tokio::time::timeout_at(deadline, c).await
                    };
                    match got {
                        Err(_) => {
                            clock.read_waited(read_from.elapsed());
                            return Err(busy());
                        }
                        Ok(Err(_)) => continue,
                        Ok(Ok(c)) => Some(Computation {
                            _heavy: heavy,
                            _base: c,
                        }),
                    }
                } else {
                    None
                };
                let read = slot.read.clone().acquire_owned();
                let got = {
                    let _waits = slot.read_waits_for(&slot.read);
                    tokio::time::timeout_at(deadline, read).await
                };
                let p = match got {
                    Err(_) => {
                        clock.read_waited(read_from.elapsed());
                        return Err(busy());
                    }
                    Ok(Err(_)) => continue,
                    Ok(Ok(p)) => p,
                };
                // The database may have been closed before the permit arrived.
                if slot.reads_apart() {
                    clock.read_waited(read_from.elapsed());
                    let mut lease = self.leased(id, slot, Held::Read(p), clock);
                    lease._computation = computation;
                    return Ok(Some(lease));
                }
                // Nobody waits for the write permit holding another one.
                drop(computation);
                drop(p);
                read_from = tokio::time::Instant::now();
            }
            let (queue, in_queue) = slot.join_write_queue(turn.rank());
            let mut yielding = Yielding::default();
            let got = loop {
                let write = slot.write.clone().acquire_owned();
                match tokio::time::timeout_at(deadline, write).await {
                    Err(_) => {
                        clock.write_waited(started.elapsed(), queue);
                        return Err(busy());
                    }
                    Ok(Err(_)) => break None,
                    // Kept, or given back to a waiter of a higher rank (the module doc).
                    Ok(Ok(p)) => match slot.admit(turn, yielding.so_far()) {
                        Admit::Keep(place) => break Some((p, place)),
                        Admit::Yield => {
                            yielding.gave_back();
                            drop(p);
                            tokio::task::yield_now().await;
                        }
                        Admit::GiveWay => {
                            drop(p);
                            clock.write_waited(started.elapsed(), queue);
                            return Err(Error::busy(BusyKind::GaveWay));
                        }
                    },
                }
            };
            let Some((p, place)) = got else { continue };
            drop(in_queue);
            // The whole wait of the message: a read permit that came in vain included.
            clock.write_came(started.elapsed(), queue);
            let mut lease = self.leased(id, slot, Held::Write(p), clock);
            lease.user_write = true;
            lease.place = place;
            return Ok(Some(lease));
        }
    }

    fn leased(&self, id: &str, slot: Arc<Slot>, held: Held, clock: LeaseClock) -> Lease {
        slot.last_used.store(self.now(), Ordering::Relaxed);
        Lease {
            base: id.to_string(),
            slot,
            held,
            conn: None,
            user_write: false,
            _computation: None,
            clock,
            place: None,
        }
    }

    /// [`Self::with_conn`] inside its scope of the live tokens.
    fn with_conn_leased<T>(
        &self,
        id: &str,
        open: impl FnOnce() -> Result<Connection, Error>,
        f: impl FnOnce(&mut Connection) -> Result<T, Error>,
    ) -> Result<T, Error> {
        match held_of(id) {
            Some(_) => self.on_lease(id, open, f),
            None if read_only_message() => self.read_unheld(id, open, f),
            None => self.write_unheld(id, open, f),
        }
    }

    /// [`Self::with_read`] inside its scope of the live tokens.
    fn with_read_leased<T>(
        &self,
        id: &str,
        open: impl FnOnce() -> Result<Connection, Error>,
        f: impl FnOnce(&mut Connection) -> Result<T, Error>,
    ) -> Result<T, Error> {
        match held_of(id) {
            Some(_) => self.on_lease(id, open, f),
            None => self.read_unheld(id, open, f),
        }
    }

    /// [`Self::with_write`] inside its scope of the live tokens.
    fn with_write_leased<T>(
        &self,
        id: &str,
        open: impl FnOnce() -> Result<Connection, Error>,
        f: impl FnOnce(&mut Connection) -> Result<T, Error>,
    ) -> Result<T, Error> {
        match held_of(id) {
            Some(true) => self.on_lease(id, open, f),
            _ => self.write_unheld(id, open, f),
        }
    }

    /// [`Self::try_write`] inside its scope of the live tokens.
    fn try_write_leased<T>(
        &self,
        id: &str,
        f: impl FnOnce(&mut Connection) -> Result<T, Error>,
    ) -> Option<Result<T, Error>> {
        if held_of(id) == Some(true) {
            return Some(self.on_lease(id, || Err(nested()), f));
        }
        let slot = self.map().get(id).cloned()?;
        let _permit = slot.write.clone().try_acquire_owned().ok()?;
        let mut conn = take_open_writer(&slot)?;
        self.free_writes.fetch_add(1, Ordering::Relaxed);
        Some(f(conn.conn()))
    }

    /// How many times [`BasePool::try_write`] took the write connection since the start (tests).
    pub fn free_writes(&self) -> u64 {
        self.free_writes.load(Ordering::Relaxed)
    }

    /// Queues a write the current request does not wait for (ending a session a read found idle):
    /// it runs immediately if the write connection is free or held by this thread, otherwise in a
    /// runtime task after the writes queued ahead of it. Only an open database is written; a closed
    /// one gets the write at its next request, which finds the same thing.
    pub fn write_soon(self: &Arc<Self>, id: &str, job: WriteJob) {
        let mut job = Some(job);
        let now = self.try_write(id, |conn| match job.take() {
            Some(j) => j(conn),
            None => Ok(()),
        });
        match (now, job) {
            (Some(Err(e)), _) => tracing::warn!(base = %id, "запис після запиту не виконано: {e}"),
            (None, Some(job)) => {
                self.spawn_write(id, job);
            }
            _ => {}
        }
    }

    /// The task for a write queued by [`Self::write_soon`] (`None` if it ran immediately, without a
    /// runtime).
    fn spawn_write(
        self: &Arc<Self>,
        id: &str,
        job: WriteJob,
    ) -> Option<tokio::task::JoinHandle<()>> {
        let run_now = |pool: &BasePool, job: WriteJob| {
            if let Some(Err(e)) = pool.with_open_writer(id, job) {
                tracing::warn!(base = %id, "запис після запиту не виконано: {e}");
            }
        };
        let Ok(handle) = tokio::runtime::Handle::try_current() else {
            run_now(self, job);
            return None;
        };
        let pool = self.clone();
        let id = id.to_string();
        Some(handle.spawn(async move {
            // Only for a database still in the pool; a closed one gets the write at its next
            // request.
            let lease = match pool
                .lease_in(
                    &id,
                    Route::Write,
                    ReadClass::Fast,
                    Turn::Write,
                    false,
                    LeaseClock::default(),
                )
                .await
            {
                Ok(Some(l)) => l,
                Ok(None) => return,
                Err(e) => {
                    tracing::warn!(base = %id, "запис після запиту не виконано: {e}");
                    return;
                }
            };
            let base = id.clone();
            let task = tokio::task::spawn_blocking(move || {
                let _held = enter(Some(lease), Route::Write);
                if let Some(Err(e)) = pool.with_open_writer(&id, job) {
                    tracing::warn!(base = %id, "запис після запиту не виконано: {e}");
                }
            });
            if let Err(e) = task.await {
                tracing::error!(base = %base, "запис після запиту обірвався: {e}");
            }
        }))
    }

    /// Runs `job` on the write connection of open database `id` (waiting in the queue unless the
    /// thread already holds it); `None` if the database is not open.
    fn with_open_writer(&self, id: &str, job: WriteJob) -> Option<Result<(), Error>> {
        let slot = self.map().get(id).cloned()?;
        if !slot.is_open() {
            return None;
        }
        Some(self.with_write(id, || Err(not_open(id)), job))
    }

    /// Runs `f` on the connection of this thread's lease for database `id`, checked out on first
    /// use and kept until the lease ends.
    #[expect(
        clippy::expect_used,
        reason = "`checkout` has just put the connection in the lease (or returned its error)"
    )]
    fn on_lease<T>(
        &self,
        id: &str,
        open: impl FnOnce() -> Result<Connection, Error>,
        f: impl FnOnce(&mut Connection) -> Result<T, Error>,
    ) -> Result<T, Error> {
        // The lease is out of the thread local while `f` runs: `f` may use the pool again (another
        // database), and a nested use of this database finds no connection (an error, not a
        // deadlock); it goes back when `taken` is dropped, also after a panic in `f`.
        let Some(mut taken) = OnLease::take(id) else {
            return Err(nested());
        };
        self.checkout(taken.lease(), open)?;
        taken.mark_writes();
        let (_, conn) = taken.lease().conn.as_mut().expect("checked out above");
        f(conn)
    }

    #[expect(
        clippy::expect_used,
        reason = "`checkout` has just put the connection in the lease (or returned its error)"
    )]
    fn run_on<T>(
        &self,
        lease: &mut Lease,
        open: impl FnOnce() -> Result<Connection, Error>,
        f: impl FnOnce(&mut Connection) -> Result<T, Error>,
    ) -> Result<T, Error> {
        self.checkout(lease, open)?;
        let (_, conn) = lease.conn.as_mut().expect("checked out above");
        f(conn)
    }

    /// Checks the connection of `lease` out on its first use.
    fn checkout(
        &self,
        lease: &mut Lease,
        open: impl FnOnce() -> Result<Connection, Error>,
    ) -> Result<(), Error> {
        if lease.conn.is_some() {
            return Ok(());
        }
        self.acquisitions.fetch_add(1, Ordering::Relaxed);
        let slot = lease.slot.clone();
        if matches!(lease.held, Held::Read(_)) {
            match take_reader(self, &slot) {
                Some(r) => {
                    lease.conn = Some(r?);
                    return Ok(());
                }
                None => {
                    // The file was replaced (or the database closed): this lease takes the write
                    // connection instead and reopens the database, giving back its read permit
                    // first (a closing holds the read permits while waiting for the write one).
                    lease.hold_between();
                    let waiting = Instant::now();
                    let queue = slot.write_queued.load(Ordering::SeqCst);
                    let got = slot.acquire(Sem::Write, 1, self.wait());
                    if !matches!(got, Ok(Some(_))) {
                        lease.clock.write_waited(waiting.elapsed(), queue);
                    }
                    let Some(p) = got? else {
                        return Err(busy());
                    };
                    lease.hold_write(p, waiting.elapsed(), queue);
                }
            }
        }
        let conn = self.checkout_writer(lease, open)?;
        lease.conn = Some((0, conn));
        Ok(())
    }

    /// The write connection for `lease` (which holds the write permit), opening the database if
    /// needed; a database open on a replaced file is closed first ([`Self::reclose`]).
    fn checkout_writer(
        &self,
        lease: &mut Lease,
        open: impl FnOnce() -> Result<Connection, Error>,
    ) -> Result<Connection, Error> {
        let slot = lease.slot.clone();
        let mut open = Some(open);
        // A file replaced again between the closing and the opening is closed again; a few rounds,
        // then the call is refused (busy) rather than spinning.
        for _ in 0..3 {
            let opened = !slot.is_open();
            match take_writer(self, &slot, &mut open)? {
                Took::Conn(conn) => {
                    if opened {
                        self.wake_sweeper();
                    }
                    return Ok(conn);
                }
                Took::Replaced => {
                    lease.hold_between();
                    let waiting = Instant::now();
                    let queue = slot.write_queued.load(Ordering::SeqCst);
                    let got = self.reclose(&slot);
                    if got.is_err() {
                        lease.clock.write_waited(waiting.elapsed(), queue);
                    }
                    lease.hold_write(got?, waiting.elapsed(), queue);
                }
            }
        }
        Err(busy())
    }

    /// Closes a database found open on a replaced file and returns the write permit. The caller has
    /// given back its write permit; permits are taken in lock order, every read permit and then the
    /// write one, so requests still reading the old file finish first and no connection to it
    /// remains when the new file is opened.
    fn reclose(&self, slot: &Slot) -> Result<OwnedSemaphorePermit, Error> {
        let deadline = Instant::now() + self.wait();
        let reads = slot
            .acquire_until(Sem::Read, slot.readers, deadline)?
            .ok_or_else(busy)?;
        let write = slot
            .acquire_until(Sem::Write, 1, deadline)?
            .ok_or_else(busy)?;
        // Another request may have done it meanwhile.
        if slot.replaced() {
            tracing::warn!("файл бази замінено поза сервером: базу закрито й відкрито новий файл");
            let (writer, idle, file) = slot.take_all();
            self.close_conns(writer, idle, file.as_ref());
        }
        drop(reads);
        Ok(write)
    }

    /// A write to a database this thread holds no lease on: waits in the queue (FIFO) on this
    /// thread.
    fn write_unheld<T>(
        &self,
        id: &str,
        open: impl FnOnce() -> Result<Connection, Error>,
        f: impl FnOnce(&mut Connection) -> Result<T, Error>,
    ) -> Result<T, Error> {
        let wait = self.wait();
        // A write waits as the work of its thread: a trial of an element of a batch, the background
        // ([`with_write_rank`]).
        let rank = write_rank_here();
        loop {
            let slot = self.slot(id);
            let got = if rank == Rank::Write {
                slot.acquire(Sem::Write, 1, wait)?.map(|p| (p, None))
            } else {
                slot.acquire_write(rank, Instant::now() + wait)?
            };
            let Some((p, place)) = got else {
                continue;
            };
            let mut lease = self.leased(id, slot, Held::Write(p), LeaseClock::default());
            let last = place.is_some();
            lease.place = place;
            // With the place, a trial a person waits for runs as the last attempt.
            let out = if last {
                engine::platform::trial::last_attempt(engine::platform::trial::last_limit(), || {
                    self.run_on(&mut lease, open, f)
                })
            } else {
                self.run_on(&mut lease, open, f)
            };
            let failed_open = !lease.slot.is_open();
            let slot = lease.slot.clone();
            drop(lease);
            if failed_open {
                // Leave no empty slot for a database that cannot be opened (a token for a
                // nonexistent database must not grow the pool).
                self.drop_if_closed(id, &slot);
            }
            return out;
        }
    }

    /// A read of a database this thread holds no lease on.
    fn read_unheld<T>(
        &self,
        id: &str,
        open: impl FnOnce() -> Result<Connection, Error>,
        f: impl FnOnce(&mut Connection) -> Result<T, Error>,
    ) -> Result<T, Error> {
        let wait = self.wait();
        loop {
            let slot = self.slot(id);
            if !slot.reads_apart() {
                return self.write_unheld(id, open, f);
            }
            let Some(p) = slot.acquire(Sem::Read, 1, wait)? else {
                continue;
            };
            let mut lease = self.leased(id, slot, Held::Read(p), LeaseClock::default());
            return self.run_on(&mut lease, open, f);
        }
    }

    /// [`Self::with_exclusive`] inside its scope of the live tokens.
    fn with_exclusive_leased<T>(
        &self,
        id: &str,
        open: impl FnOnce() -> Result<Connection, Error>,
        f: impl FnOnce(&mut Connection) -> Result<T, Error>,
    ) -> Result<T, Error> {
        let (slot, permits) = self.close_base(id, self.wait())?;
        let out = (|| {
            if self.is_shut() {
                return Err(stopped());
            }
            let mut conn = open()?;
            let out = f(&mut conn);
            let file = OpenFile::of(&conn);
            self.close_conns(Some(conn), Vec::new(), file.as_ref());
            out
        })();
        drop(permits);
        self.drop_if_closed(id, &slot);
        out
    }

    /// [`Self::with_closed`] inside its scope of the live tokens.
    fn with_closed_leased<T>(&self, id: &str, f: impl FnOnce() -> T) -> T {
        assert!(
            held_of(id).is_none(),
            "a request closes the base it holds a lease of"
        );
        let (slot, permits) = loop {
            match self.close_base(id, CLOSING_WAIT) {
                Ok(done) => break done,
                Err(e) => tracing::warn!(base = %id, "базу ще не закрито: {e}"),
            }
        };
        let out = f();
        drop(permits);
        self.drop_if_closed(id, &slot);
        out
    }

    /// Takes every permit of database `id` (read permits first) and closes its connections.
    fn close_base(&self, id: &str, wait: Duration) -> Result<(Arc<Slot>, Permits), Error> {
        if held_of(id).is_some() {
            // This thread holds the database itself, so waiting for it would never end.
            return Err(nested());
        }
        let deadline = Instant::now() + wait;
        loop {
            let slot = self.slot(id);
            let Some(reads) = slot.acquire_until(Sem::Read, slot.readers, deadline)? else {
                continue;
            };
            let Some(write) = slot.acquire_until(Sem::Write, 1, deadline)? else {
                continue;
            };
            // The copy under way ends first: the file is not replaced or moved under it.
            let Some(copy) = slot.acquire_until(Sem::Copy, 1, deadline)? else {
                continue;
            };
            self.acquisitions.fetch_add(1, Ordering::Relaxed);
            let (writer, idle, file) = slot.take_all();
            self.close_conns(writer, idle, file.as_ref());
            return Ok((
                slot,
                Permits {
                    _reads: Some(reads),
                    _write: Some(write),
                    _copy: Some(copy),
                },
            ));
        }
    }

    /// Closes a database's connections (the write one with a checkpoint) and drops its file's chart
    /// of accounts.
    fn close_conns(
        &self,
        writer: Option<Connection>,
        readers: Vec<Connection>,
        file: Option<&OpenFile>,
    ) {
        #[cfg(test)]
        {
            let ms = tests::CLOSE_DELAY_MS.load(Ordering::Relaxed);
            if ms > 0 && writer.is_some() {
                tests::CLOSED_ON
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .push(std::thread::current().id());
                std::thread::sleep(Duration::from_millis(ms));
            }
        }
        match file.filter(|f| !f.same()) {
            Some(file) => {
                // The file is no longer at its path, and the current `-wal` and `-shm` may belong
                // to the new file, which closing the last connection would delete by name. So the
                // old connections keep them (and do not checkpoint into the old file either), and
                // the pool removes the side files that are still the old ones, so the new file is
                // never read with the old WAL.
                let own = file.own_side_files();
                for conn in readers.into_iter().chain(writer) {
                    close_detached(conn);
                }
                for path in own {
                    if let Err(e) = std::fs::remove_file(&path)
                        && e.kind() != std::io::ErrorKind::NotFound
                    {
                        tracing::warn!(
                            "старий файл {} не видалено: {e}",
                            // saturate: a path without a file name logs an empty name
                            path.file_name().unwrap_or_default().to_string_lossy()
                        );
                    }
                }
            }
            None => {
                for r in readers {
                    close_reader(r);
                }
                if let Some(w) = writer {
                    close(w);
                }
            }
        }
        if let (Some(app), Some(file)) = (self.app.get(), file) {
            app.forget_base(&file.path.to_string_lossy());
        }
    }

    /// The slot of `id`, created when there is none.
    fn slot(&self, id: &str) -> Arc<Slot> {
        let readers = self.readers.load(Ordering::Relaxed);
        let mut map = self.map();
        map.entry(id.to_string())
            .or_insert_with(|| Arc::new(Slot::new(false, readers)))
            .clone()
    }

    /// Removes the slot from the pool if it is still `slot`, idle and not open.
    fn drop_if_closed(&self, id: &str, slot: &Arc<Slot>) {
        if slot.pinned || slot.is_open() {
            return;
        }
        let Some(_permits) = slot.try_all() else {
            return;
        };
        if slot.is_open() {
            return;
        }
        self.retire(id, slot);
    }

    /// Marks a slot whose permits the caller all holds as retired and removes it from the map, so
    /// requests waiting on its semaphores look the database up again.
    fn retire(&self, id: &str, slot: &Arc<Slot>) {
        slot.retired.store(true, Ordering::Release);
        slot.write.close();
        slot.read.close();
        slot.copy.close();
        let mut map = self.map();
        if map.get(id).is_some_and(|s| Arc::ptr_eq(s, slot)) {
            map.remove(id);
        }
    }

    /// Closes database `id` of `slot` if it is idle: takes every permit, closes the connections
    /// with a checkpoint while holding them, and only then removes it from the map.
    fn close_idle(&self, id: &str, slot: &Arc<Slot>, why: &str) -> bool {
        let Some(_permits) = slot.try_all() else {
            return false;
        };
        let (writer, idle, file) = slot.take_all();
        let was_open = writer.is_some();
        self.close_conns(writer, idle, file.as_ref());
        self.retire(id, slot);
        if was_open {
            tracing::info!(base = %id, "{why}");
        }
        true
    }

    fn wake_sweeper(&self) {
        let (lock, cv) = &*self.wake;
        *lock.lock().unwrap_or_else(|p| p.into_inner()) = true;
        cv.notify_one();
    }

    /// Closes databases idle longer than `idle_close` and the least recently used idle ones beyond
    /// `max_open` (for the sweeper thread and tests).
    pub fn sweep(&self) {
        let _one = self.sweeping.lock().unwrap_or_else(|p| p.into_inner());
        if self.is_shut() {
            return;
        }
        let idle = self.idle_close_ms.load(Ordering::Relaxed);
        let now = self.now();
        let mut slots: Vec<(String, Arc<Slot>)> = self
            .map()
            .iter()
            .filter(|(_, s)| !s.pinned)
            .map(|(k, s)| (k.clone(), s.clone()))
            .collect();
        slots.sort_by_key(|(_, s)| s.last_used.load(Ordering::Relaxed));
        let max = self.max_open.load(Ordering::Relaxed);
        for (id, slot) in slots {
            let stale = now.saturating_sub(slot.last_used.load(Ordering::Relaxed)) >= idle;
            if stale {
                self.close_idle(&id, &slot, "базу закрито після простою");
            } else if self.open_count() > max {
                // A database serving a request is not idle: it stays, and the limit is briefly
                // exceeded.
                self.close_idle(
                    &id,
                    &slot,
                    "базу закрито: найдавніше використана понад ліміт пулу",
                );
            }
        }
    }

    /// Ends the pool; its owner calls this (`Services`, when dropped). From now on no database is
    /// opened and no copy is made. Before returning, it closes every open database, waiting for the
    /// requests, the sweeper's closing and the daily copy that hold its permits. A thread still
    /// holding the pool (the sweeper, a daily copy, a write queued by [`Self::write_soon`]) finds
    /// every database closed and opens none.
    ///
    /// On a thread of a single-threaded runtime, it cannot wait for a write queued by a task of
    /// that runtime (the permit goes to the task, which this thread runs): that database stays open
    /// after [`PoolLimits::write_wait`], with a warning, as with [`Self::close_all`].
    pub fn shutdown(&self) {
        self.shut.store(true, Ordering::SeqCst);
        self.close_all();
    }

    /// [`Self::shutdown`] was called.
    pub fn is_shut_down(&self) -> bool {
        self.is_shut()
    }

    fn is_shut(&self) -> bool {
        self.shut.load(Ordering::SeqCst)
    }

    /// Closes every database, waiting for running requests (at shutdown).
    pub fn close_all(&self) {
        let slots: Vec<(String, Arc<Slot>)> = self
            .map()
            .iter()
            .map(|(k, s)| (k.clone(), s.clone()))
            .collect();
        let wait = self.wait();
        for (id, slot) in slots {
            let deadline = Instant::now() + wait;
            let reads = slot.acquire_until(Sem::Read, slot.readers, deadline);
            let write = slot.acquire_until(Sem::Write, 1, deadline);
            // Wait for the copy in progress to finish first (it has its own connection to the
            // file).
            let copy = slot.acquire_until(Sem::Copy, 1, deadline);
            match (reads, write, copy) {
                (Ok(_r), Ok(_w), Ok(_c)) => {
                    let (writer, idle, file) = slot.take_all();
                    self.close_conns(writer, idle, file.as_ref());
                }
                _ => tracing::warn!(base = %id, "базу не закрито: її запити не завершилися"),
            }
        }
        // The pool now serves no database, so their files are freed from its requirement (reopening
        // a database requires it again, `crate::services::Services::open`).
        self.required
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clear();
    }

    /// Runs `f` in database `id`'s copy turn. `f` reads the database file on its own connection
    /// (`crate::backups::CopyConn`) and takes no connection or permit of the reads or of the write
    /// queue, so requests to the database never wait for a copy. Closing the database (restore,
    /// delete, reset) waits for the copy in progress, so the file is not replaced or moved under
    /// it; a database the pool does not keep open is held the same way. Returns `None` if the pool
    /// is shut down or the copy did not get its turn within [`PoolLimits::write_wait`] (the
    /// database was being closed).
    pub fn with_copy_turn<T>(&self, id: &str, f: impl FnOnce() -> T) -> Option<T> {
        let deadline = Instant::now() + self.wait();
        let (slot, permit) = loop {
            if self.is_shut() {
                return None;
            }
            let slot = self.slot(id);
            match slot.acquire_until(Sem::Copy, 1, deadline) {
                Ok(Some(p)) => break (slot, p),
                // Retired meanwhile: look the database up again.
                Ok(None) => continue,
                Err(_) => {
                    self.drop_if_closed(id, &slot);
                    return None;
                }
            }
        };
        let out = (!self.is_shut()).then(f);
        drop(permit);
        self.drop_if_closed(id, &slot);
        out
    }

    /// [`Self::with_slot`] inside its scope of the live tokens.
    #[expect(
        clippy::expect_used,
        reason = "`f` runs on exactly one path: inside the lease when it has the connection, otherwise after it with `None`; or once on the slot"
    )]
    fn with_slot_leased<T>(
        &self,
        id: &str,
        f: impl FnOnce(Option<&mut Connection>) -> T,
    ) -> Result<T, Error> {
        let mut f = Some(f);
        if held_of(id) == Some(true) {
            let mut out = None;
            // An error means the database is not open (or is in nested use); `f` gets `None` below.
            if let Err(e) = self.on_lease(
                id,
                || Err(not_open(id)),
                |c| {
                    out = Some((f.take().expect("run once"))(Some(c)));
                    Ok(())
                },
            ) {
                tracing::debug!(base = id, "з'єднання оренди немає: {e}");
            }
            return Ok(match out {
                Some(v) => v,
                None => (f.take().expect("run once"))(None),
            });
        }
        let deadline = Instant::now() + self.wait();
        loop {
            let slot = self.slot(id);
            let permit = match slot.acquire_until(Sem::Write, 1, deadline) {
                Ok(Some(p)) => p,
                // Retired meanwhile: look the database up again.
                Ok(None) => continue,
                Err(e) => {
                    self.drop_if_closed(id, &slot);
                    return Err(e);
                }
            };
            self.acquisitions.fetch_add(1, Ordering::Relaxed);
            let out = match take_open_writer(&slot) {
                Some(mut conn) => (f.take().expect("run once"))(Some(conn.conn())),
                None => (f.take().expect("run once"))(None),
            };
            drop(permit);
            self.drop_if_closed(id, &slot);
            return Ok(out);
        }
    }

    /// How many times requests have checked out a database connection since startup (tests check
    /// that a call checks its session and runs on one connection).
    pub fn acquisitions(&self) -> u64 {
        self.acquisitions.load(Ordering::Relaxed)
    }

    /// Removes database `id` from the pool when its message found nothing to open (a token for a
    /// nonexistent database must not grow the pool).
    pub fn release_unopened(&self, id: &str) {
        let slot = self.map().get(id).cloned();
        if let Some(slot) = slot {
            self.drop_if_closed(id, &slot);
        }
    }

    /// The number of databases open now (`GET /health`).
    pub fn open_count(&self) -> usize {
        self.map().values().filter(|s| s.is_open()).count()
    }

    /// Whether a read currently holds one of database `id`'s read connections (a checkpoint that
    /// would wait for it runs as `PASSIVE`, `crate::jobs::maintenance`).
    pub fn reads_under_way(&self, id: &str) -> bool {
        self.map().get(id).is_some_and(|s| {
            // saturate: a count of read connections (at most 64) always fits a usize
            let readers = usize::try_from(s.readers).unwrap_or(usize::MAX);
            s.read.available_permits() < readers
        })
    }

    /// The file of open database `id` (`None` if not open or in memory).
    pub fn file_of(&self, id: &str) -> Option<PathBuf> {
        let slot = self.map().get(id).cloned()?;
        let st = slot.state();
        st.open
            .then(|| st.file.as_ref().map(|f| f.path.clone()))
            .flatten()
    }

    /// Whether database `id` is open now.
    pub fn is_open(&self, id: &str) -> bool {
        self.map().get(id).is_some_and(|s| s.is_open())
    }

    /// The ids of the open databases.
    pub fn open_bases(&self) -> Vec<String> {
        self.map()
            .iter()
            .filter(|(_, s)| s.is_open())
            .map(|(id, _)| id.clone())
            .collect()
    }

    /// Client write activity on open database `id` ([`WriteActivity`]); `None` if it is not open.
    pub fn write_activity(&self, id: &str) -> Option<WriteActivity> {
        let slot = self.map().get(id).cloned()?;
        if !slot.is_open() {
            return None;
        }
        let end = *slot
            .user_write_end
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        Some(WriteActivity {
            writes: slot.user_writes.load(Ordering::SeqCst),
            since_last: end.map(|t| t.elapsed()),
            busy: slot.write.available_permits() == 0
                || slot.write_queued.load(Ordering::SeqCst) > 0,
        })
    }

    /// How many blocking threads are waiting for a permit of database `id` (for tests).
    pub fn waiting(&self, id: &str) -> usize {
        self.map()
            .get(id)
            // saturate: a database not in the pool has no waiting requests
            .map_or(0, |s| s.waiting.load(Ordering::SeqCst))
    }

    /// How many asynchronous reads of database `id` are waiting for a computation or read
    /// connection permit (for tests); `None` if the database has no slot in the pool.
    pub fn reads_waiting(&self, id: &str) -> Option<usize> {
        self.map()
            .get(id)
            .map(|s| s.reads_waiting.load(Ordering::SeqCst))
    }

    /// How many read connections of database `id` are idle (for tests).
    pub fn idle_readers(&self, id: &str) -> usize {
        // saturate: a database not in the pool has no idle read connections
        self.map().get(id).map_or(0, |s| s.state().idle.len())
    }

    fn map(&self) -> MutexGuard<'_, HashMap<String, Arc<Slot>>> {
        self.slots.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn now(&self) -> u64 {
        millis(self.epoch.elapsed())
    }

    /// A read connection of a file: the connection of the application, then `query_only`.
    fn open_reader(&self, path: &Path) -> Result<Connection, Error> {
        if !path.is_file() {
            return Err(Error::internal(format!(
                "файл бази зник: {}",
                // saturate: a path without a file name is shown with an empty name in the message
                path.file_name().unwrap_or_default().to_string_lossy()
            )));
        }
        let mut conn = store::open_with(path, store::OpenOptions::durable())?;
        if let Some(app) = self.app.get() {
            app.prepare_connection(&mut conn)?;
        }
        // This comes after `prepare_connection`; from then on nothing is written on this
        // connection, not even by mistake.
        store::set_query_only(&conn)?;
        Ok(conn)
    }
}

fn not_open(id: &str) -> Error {
    Error::internal(format!("база «{id}» не відкрита"))
}

impl Drop for BasePool {
    fn drop(&mut self) {
        self.close_all();
    }
}

fn millis(d: Duration) -> u64 {
    // saturate: a duration beyond u64 milliseconds is the largest count of milliseconds
    u64::try_from(d.as_millis()).unwrap_or(u64::MAX)
}

/// The sweeper thread closes idle databases and those beyond the limit for as long as the pool
/// lives.
fn spawn_sweeper(pool: Weak<BasePool>, wake: Arc<(Mutex<bool>, Condvar)>) {
    let spawned = std::thread::Builder::new()
        .name("base-pool-sweeper".into())
        .spawn(move || {
            loop {
                let tick = match pool.upgrade() {
                    Some(p) => {
                        let idle = p.limits().idle_close;
                        drop(p);
                        (idle / 2).clamp(Duration::from_millis(50), Duration::from_secs(30))
                    }
                    None => return,
                };
                {
                    let (lock, cv) = &*wake;
                    let woken = lock.lock().unwrap_or_else(|p| p.into_inner());
                    let (mut woken, _) = cv
                        .wait_timeout_while(woken, tick, |w| !*w)
                        .unwrap_or_else(|p| p.into_inner());
                    *woken = false;
                }
                match pool.upgrade() {
                    Some(p) => p.sweep(),
                    None => return,
                }
            }
        });
    if let Err(e) = spawned {
        tracing::warn!("потік закриття неактивних баз не запущено: {e}");
    }
}

/// Closes a connection to a file no longer at its path (replaced outside the server) without a
/// checkpoint and with `SQLITE_FCNTL_PERSIST_WAL`: SQLite deletes `-wal` and `-shm` *by name* when
/// a file's last connection closes, and those names may now belong to the new file.
fn close_detached(conn: Connection) {
    let mut persist: std::ffi::c_int = 1;
    if let Err(e) = conn.file_control(
        rusqlite::DEFAULT_NAME,
        rusqlite::FileControl::PersistWal(&mut persist),
    ) {
        tracing::warn!("SQLITE_FCNTL_PERSIST_WAL не встановлено: {e}");
    }
    if let Err((_, e)) = conn.close() {
        tracing::warn!("з'єднання із заміненим файлом бази не закрито коректно: {e}");
    }
}

/// Checkpoints the WAL into the database file and closes the connection, logging failures
/// (the data is committed either way; a checkpoint only makes the file self-contained).
pub fn close(conn: Connection) {
    if let Err(e) = store::checkpoint(&conn) {
        tracing::warn!("wal_checkpoint не виконано: {e}");
    }
    if let Err((_, e)) = conn.close() {
        tracing::warn!("з'єднання з базою не закрито коректно: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A pause in the closing of a write connection (the checkpoint of a big WAL), for tests.
    pub(super) static CLOSE_DELAY_MS: AtomicU64 = AtomicU64::new(0);

    /// The threads that closed a write connection while [`CLOSE_DELAY_MS`] was set, so a test can
    /// check who did the slow closing instead of timing its own request.
    pub(super) static CLOSED_ON: Mutex<Vec<std::thread::ThreadId>> = Mutex::new(Vec::new());

    /// The tests that set [`CLOSE_DELAY_MS`] run one at a time.
    static DELAYED: Mutex<()> = Mutex::new(());

    fn opener(
        dir: &std::path::Path,
        id: &str,
        count: &AtomicUsize,
    ) -> impl FnOnce() -> Result<Connection, Error> {
        let path = dir.join(format!("{id}.db"));
        count.fetch_add(1, Ordering::SeqCst);
        move || Ok(store::open(path)?)
    }

    fn write(conn: &mut Connection, v: i64) -> Result<(), Error> {
        conn.execute_batch("CREATE TABLE IF NOT EXISTS t(v INTEGER)")?;
        conn.execute("INSERT INTO t VALUES (?1)", [v])?;
        Ok(())
    }

    fn count_rows(conn: &mut Connection) -> Result<i64, Error> {
        Ok(conn.query_row("SELECT count(*) FROM t", [], |r| r.get(0))?)
    }

    fn limits(max_open: usize, idle_close: Duration) -> PoolLimits {
        PoolLimits {
            max_open,
            idle_close,
            ..PoolLimits::default()
        }
    }

    #[test]
    fn a_base_is_opened_once_and_reopened_after_eviction() {
        let dir = tempfile::tempdir().unwrap();
        let pool = BasePool::start();
        pool.set_limits(limits(2, Duration::from_secs(3600)));
        let opens = AtomicUsize::new(0);
        for id in ["a", "b", "c"] {
            pool.with_conn(id, opener(dir.path(), id, &opens), |c| write(c, 1))
                .unwrap();
        }
        // The sweeper keeps the limit: it closed the least recently used one (`a`).
        pool.sweep();
        assert_eq!(pool.open_count(), 2);
        assert!(!pool.is_open("a"));
        // `a` is reopened transparently: its data is there
        let n = pool
            .with_conn("a", opener(dir.path(), "a", &opens), count_rows)
            .unwrap();
        assert_eq!(n, 1);
        pool.sweep();
        assert_eq!(pool.open_count(), 2);
    }

    #[test]
    fn a_failed_open_leaves_no_slot() {
        let pool = BasePool::start();
        let r: Result<(), Error> = pool.with_conn(
            "nope",
            || Err(Error::not_found("infobase", "nope", "немає")),
            |_| Ok(()),
        );
        assert!(r.is_err());
        assert!(pool.map().is_empty());
    }

    #[test]
    fn idle_bases_are_closed_by_the_sweep() {
        let dir = tempfile::tempdir().unwrap();
        let pool = BasePool::start();
        pool.set_limits(limits(8, Duration::ZERO));
        let opens = AtomicUsize::new(0);
        pool.with_conn("a", opener(dir.path(), "a", &opens), |c| write(c, 1))
            .unwrap();
        pool.sweep();
        assert_eq!(pool.open_count(), 0);
        // The WAL was checkpointed into the file.
        let wal = dir.path().join("a.db-wal");
        assert!(std::fs::metadata(&wal).map_or(true, |m| m.len() == 0));
    }

    #[test]
    fn closed_keeps_the_requests_of_the_base_waiting() {
        let dir = tempfile::tempdir().unwrap();
        let pool = BasePool::start();
        let opens = AtomicUsize::new(0);
        pool.with_conn("a", opener(dir.path(), "a", &opens), |c| write(c, 1))
            .unwrap();
        let entered = std::sync::Barrier::new(2);
        std::thread::scope(|s| {
            s.spawn(|| {
                pool.with_closed("a", || {
                    entered.wait();
                    std::thread::sleep(Duration::from_millis(200));
                    // The file is not open anywhere in the pool now.
                    std::fs::remove_file(dir.path().join("a.db")).unwrap();
                });
            });
            entered.wait();
            let started = Instant::now();
            let n = pool
                .with_conn("a", opener(dir.path(), "a", &opens), |c| {
                    c.execute_batch("CREATE TABLE IF NOT EXISTS t(v INTEGER)")?;
                    count_rows(c)
                })
                .unwrap();
            assert!(started.elapsed() >= Duration::from_millis(150));
            assert_eq!(n, 0, "the request waited and opened the new file");
        });
    }

    /// A read connection is `query_only`: a write routed to it by mistake is an error, and
    /// nothing is written.
    #[test]
    fn a_read_connection_cannot_write() {
        let dir = tempfile::tempdir().unwrap();
        let pool = BasePool::start();
        let opens = AtomicUsize::new(0);
        pool.with_conn("a", opener(dir.path(), "a", &opens), |c| write(c, 1))
            .unwrap();
        let r = pool.with_read("a", || unreachable!("open"), |c| write(c, 2));
        let e = r.unwrap_err();
        assert!(
            e.to_string().contains("readonly") || e.to_string().contains("read-only"),
            "{e}"
        );
        // A message that only reads gets a read connection without asking for one.
        let n = {
            let _held = enter(None, Route::Read);
            pool.with_conn(
                "a",
                || unreachable!("open"),
                |c| {
                    assert!(c.execute("DELETE FROM t", []).is_err());
                    count_rows(c)
                },
            )
            .unwrap()
        };
        assert_eq!(n, 1);
        assert_eq!(pool.idle_readers("a"), 1, "the read connection went back");
    }

    /// The sweeper closes a database while holding its permits: a request arriving while the old
    /// connection checkpoints waits and only then reopens the database, never opening a second
    /// connection beside the closing one. A request that opens a database beyond the limit does not
    /// close another itself.
    #[test]
    fn a_closing_base_is_not_opened_again_until_it_is_closed() {
        let _one = DELAYED.lock().unwrap_or_else(|p| p.into_inner());
        let dir = tempfile::tempdir().unwrap();
        let pool = BasePool::start();
        pool.set_limits(limits(1, Duration::from_secs(3600)));
        let opens = AtomicUsize::new(0);
        pool.with_conn("a", opener(dir.path(), "a", &opens), |c| write(c, 1))
            .unwrap();
        CLOSE_DELAY_MS.store(400, Ordering::Relaxed);
        // Past the limit, the request for `b` returns without closing `a`; the sweeper it woke does
        // the slow closing. The test checks who closed, not how long the request took: on a loaded
        // machine, opening `b` alone can exceed a time bound (2 of 10 runs failed at load 30).
        pool.with_conn("b", opener(dir.path(), "b", &opens), |c| write(c, 1))
            .unwrap();
        let me = std::thread::current().id();
        assert!(
            !CLOSED_ON
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .contains(&me),
            "the request of `b` closed `a` itself"
        );
        std::thread::scope(|s| {
            // The sweeper (here: this thread) closes `a` slowly.
            let closing = s.spawn(|| {
                pool.set_limits(limits(1, Duration::ZERO));
                pool.sweep();
            });
            // The closing of `a` (the oldest database) has begun: it holds the permits and sleeps.
            // Poll rather than sleep: a fixed 100 ms sleep would lose the race to a sweeper not yet
            // scheduled (seen at load 20–23).
            until("a sweeper closes `a`", || {
                pool.map().get("a").is_none_or(|s| !s.is_open())
            });
            let opened_before = opens.load(Ordering::SeqCst);
            let started = Instant::now();
            let n = pool
                .with_conn("a", opener(dir.path(), "a", &opens), count_rows)
                .unwrap();
            assert_eq!(n, 1);
            assert!(
                started.elapsed() >= Duration::from_millis(200),
                "the request waited for the closing ({:?})",
                started.elapsed()
            );
            assert_eq!(opens.load(Ordering::SeqCst), opened_before + 1);
            closing.join().unwrap();
        });
        CLOSE_DELAY_MS.store(0, Ordering::Relaxed);
    }

    /// Waits for a condition another thread makes true (at most 30 s).
    fn until(what: &str, done: impl Fn() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(30);
        while !done() {
            assert!(Instant::now() < deadline, "timed out: {what}");
            std::thread::yield_now();
        }
    }

    /// The background trial re-closing (`crate::trial_reclose`) runs while a database has no client
    /// writes: a message's write lease is counted when it ends, with the time; a service write «if
    /// free» and the server's own work (`with_write` without a lease) are not; a held or awaited
    /// write connection means busy.
    #[test]
    fn the_writes_of_the_clients_are_counted_when_they_end() {
        let dir = tempfile::tempdir().unwrap();
        let pool = BasePool::start();
        assert_eq!(pool.write_activity("a"), None, "a base not open");
        let opens = AtomicUsize::new(0);
        pool.with_write("a", opener(dir.path(), "a", &opens), |c| write(c, 1))
            .unwrap();
        let quiet = WriteActivity {
            writes: 0,
            since_last: None,
            busy: false,
        };
        assert_eq!(
            pool.write_activity("a"),
            Some(quiet),
            "the work of the server"
        );
        assert_eq!(pool.open_bases(), vec!["a".to_string()]);
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        assert!(pool.try_write("a", |_| Ok(())).is_some());
        assert_eq!(pool.write_activity("a"), Some(quiet), "a service write");
        let lease = rt.block_on(pool.lease("a", Route::Write)).unwrap();
        let held = pool.write_activity("a").unwrap();
        assert!(held.busy && held.writes == 0, "{held:?}");
        drop(lease);
        let ended = pool.write_activity("a").unwrap();
        assert_eq!((ended.writes, ended.busy), (1, false), "{ended:?}");
        assert!(
            ended
                .since_last
                .is_some_and(|t| t < Duration::from_secs(60))
        );
    }

    /// A use case panics on its message's lease: the runtime reuses the blocking thread, and the
    /// database must not stay «in use» there. Otherwise the thread's next job would find the
    /// database busy: a nested-use error for every call and a panic in `with_closed` (restore,
    /// delete, copy).
    #[test]
    fn a_panic_on_the_lease_leaves_nothing_busy_on_the_thread() {
        let dir = tempfile::tempdir().unwrap();
        let pool = BasePool::start();
        let opens = AtomicUsize::new(0);
        pool.with_conn("a", opener(dir.path(), "a", &opens), |c| write(c, 1))
            .unwrap();
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let panic_on_lease = || {
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let _: Result<(), Error> = pool.with_conn(
                    "a",
                    || unreachable!("open"),
                    |_| panic!("a bug in a use case"),
                );
            }))
        };
        // A panic caught inside the message; the message continues with its lease.
        let lease = rt.block_on(pool.lease("a", Route::Write)).unwrap();
        {
            let _held = enter(Some(lease), Route::Write);
            assert!(panic_on_lease().is_err());
            let n = pool
                .with_conn("a", || unreachable!("open"), count_rows)
                .unwrap();
            assert_eq!(n, 1, "the lease is back on the thread");
        }
        // A panic that ends the job.
        let lease = rt.block_on(pool.lease("a", Route::Write)).unwrap();
        let panicked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _held = enter(Some(lease), Route::Write);
            let _ = panic_on_lease().map_err(std::panic::resume_unwind);
        }));
        assert!(panicked.is_err());
        assert_eq!(held_of("a"), None, "the base is not in use on this thread");
        pool.with_closed("a", || ());
        let n = pool
            .with_conn("a", opener(dir.path(), "a", &opens), count_rows)
            .unwrap();
        assert_eq!(n, 1);
    }

    /// An opening that panics (a migration) leaves the database closed, so the next request opens
    /// it, instead of leaving its write connection «checked out» forever.
    #[test]
    fn a_panic_while_opening_leaves_the_base_closed() {
        let dir = tempfile::tempdir().unwrap();
        let pool = BasePool::start();
        let opens = AtomicUsize::new(0);
        let panicked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            pool.with_conn(
                "a",
                || -> Result<Connection, Error> { panic!("a migration fails") },
                count_rows,
            )
        }));
        assert!(panicked.is_err());
        assert!(!pool.is_open("a"));
        pool.with_conn("a", opener(dir.path(), "a", &opens), |c| write(c, 1))
            .unwrap();
        assert!(pool.is_open("a"));
    }

    /// A panic in a closure holding the checked-out write connection (a service write «if free»,
    /// the session read before a shutdown) returns the connection to its slot.
    #[test]
    fn a_panic_on_a_checked_out_writer_gives_it_back() {
        let dir = tempfile::tempdir().unwrap();
        let pool = BasePool::start();
        let opens = AtomicUsize::new(0);
        pool.with_conn("a", opener(dir.path(), "a", &opens), |c| write(c, 1))
            .unwrap();
        let panicked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            pool.try_write("a", |_| -> Result<(), Error> { panic!("a service write") })
        }));
        assert!(panicked.is_err());
        assert!(
            pool.try_write("a", |c| write(c, 2)).is_some(),
            "the write connection is back"
        );
        let panicked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            pool.with_slot("a", |_| -> () { panic!("a read of the sessions") })
        }));
        assert!(panicked.is_err());
        let n = pool
            .with_conn("a", || unreachable!("open"), count_rows)
            .unwrap();
        assert_eq!(n, 2);
    }

    /// `with_slot` (reading a database's sessions before a shutdown) waits one round for the
    /// database's writes, then tells the caller the database is busy; it never waits forever.
    #[test]
    fn a_slot_busy_past_the_wait_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let pool = BasePool::start();
        pool.set_limits(PoolLimits {
            write_wait: Duration::from_millis(200),
            ..PoolLimits::default()
        });
        let opens = AtomicUsize::new(0);
        pool.with_conn("a", opener(dir.path(), "a", &opens), |c| write(c, 1))
            .unwrap();
        let (inside, is_inside) = std::sync::mpsc::channel();
        let (go, wait_go) = std::sync::mpsc::channel::<()>();
        let (answer, got) = std::sync::mpsc::channel();
        let pool = &pool;
        std::thread::scope(|s| {
            s.spawn(move || {
                pool.with_write(
                    "a",
                    || unreachable!("open"),
                    |_| {
                        inside.send(()).unwrap();
                        wait_go.recv().unwrap();
                        Ok(())
                    },
                )
                .unwrap();
            });
            is_inside.recv().unwrap();
            s.spawn(move || answer.send(pool.with_slot("a", |c| c.is_some())).unwrap());
            let r = got.recv_timeout(Duration::from_secs(20));
            go.send(()).unwrap();
            let e = r.expect("with_slot returned").unwrap_err();
            assert_eq!(e.code(), 1009, "{e}");
        });
        assert!(pool.with_slot("a", |c| c.is_some()).unwrap());
    }

    /// A blocking wait (the daily copy, a closing, a request of the server) takes its turn in the
    /// semaphore's queue. Polling `try_acquire` would never win while the queue has waiters
    /// (released permits go to them), so the copy of a busy database would fail with 1009 after the
    /// whole wait.
    #[test]
    fn a_blocking_wait_takes_its_turn_in_the_queue() {
        let dir = tempfile::tempdir().unwrap();
        let pool = BasePool::start();
        pool.set_limits(PoolLimits {
            readers: 0,
            write_wait: Duration::from_secs(3),
            ..PoolLimits::default()
        });
        let opens = AtomicUsize::new(0);
        pool.with_conn("a", opener(dir.path(), "a", &opens), |c| write(c, 1))
            .unwrap();
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .unwrap();
        let _rt = rt.enter();
        let first = rt.block_on(pool.lease("a", Route::Write)).unwrap();
        std::thread::scope(|s| {
            // A blocking wait for the write permit (a service write through the queue).
            let blocking = s.spawn(|| pool.with_slot("a", |_| ()));
            until("the blocking wait is in the queue", || {
                pool.waiting("a") == 1
            });
            // A write queued after it.
            let mut later = Box::pin(pool.lease("a", Route::Write));
            let mut cx = Context::from_waker(Waker::noop());
            assert!(later.as_mut().poll(&mut cx).is_pending());
            drop(first);
            let waited = blocking.join().unwrap();
            assert!(
                waited.is_ok(),
                "the blocking wait came before the write queued after it: {:?}",
                waited.map_err(|e| e.to_string())
            );
            assert!(rt.block_on(later).is_ok());
        });
    }

    /// The file is replaced outside the server while a request still reads the old one: the
    /// database is reopened only after every connection to the old file is closed. Opening the new
    /// file immediately, next to the old connections, would share their `-shm` (the new file read
    /// through the old WAL's index), and the last old connection would delete the new file's `-wal`
    /// by name on close.
    #[test]
    fn a_replaced_file_is_opened_after_its_old_connections_are_closed() {
        let dir = tempfile::tempdir().unwrap();
        let pool = BasePool::start();
        let opens = AtomicUsize::new(0);
        let file = dir.path().join("a.db");
        pool.with_conn("a", opener(dir.path(), "a", &opens), |c| write(c, 1))
            .unwrap();
        let (inside, is_inside) = std::sync::mpsc::channel();
        let (go, wait_go) = std::sync::mpsc::channel::<()>();
        let (pool, dir, opens) = (&pool, &dir, &opens);
        std::thread::scope(|s| {
            let reader = s.spawn(move || {
                pool.with_read(
                    "a",
                    || unreachable!("open"),
                    |c| {
                        inside.send(()).unwrap();
                        wait_go.recv().unwrap();
                        count_rows(c)
                    },
                )
            });
            is_inside.recv().unwrap();
            // Put a file with two rows committed into its own WAL (not checkpointed) over the
            // database.
            let other = dir.path().join("other.db");
            let mut keep = store::open(&other).unwrap();
            write(&mut keep, 1).unwrap();
            write(&mut keep, 2).unwrap();
            let staged = dir.path().join("staged.db");
            let staged_wal = dir.path().join("staged.db-wal");
            std::fs::copy(&other, &staged).unwrap();
            std::fs::copy(dir.path().join("other.db-wal"), &staged_wal).unwrap();
            drop(keep);
            std::fs::rename(&staged_wal, dir.path().join("a.db-wal")).unwrap();
            std::fs::rename(&staged, &file).unwrap();
            let writer =
                s.spawn(move || pool.with_conn("a", opener(dir.path(), "a", opens), count_rows));
            until("the writer waits for the old reader", || {
                pool.waiting("a") == 1 || writer.is_finished()
            });
            go.send(()).unwrap();
            assert_eq!(
                reader.join().unwrap().unwrap(),
                1,
                "the old file to its end"
            );
            assert_eq!(
                writer.join().unwrap().unwrap(),
                2,
                "the new file with its own WAL"
            );
        });
        pool.with_conn("a", || unreachable!("open"), |c| write(c, 3))
            .unwrap();
        pool.shutdown();
        let mut conn = store::open(&file).unwrap();
        assert_eq!(
            count_rows(&mut conn).unwrap(),
            3,
            "nothing of the new file lost"
        );
    }

    /// The file is replaced outside the server (a manual restore): the next connection handed out
    /// opens the new file. The old `-wal` and `-shm` left at the name (holding the old file's
    /// frames) are not applied to the new one.
    #[test]
    fn a_file_replaced_outside_is_opened_again() {
        let dir = tempfile::tempdir().unwrap();
        let pool = BasePool::start();
        let opens = AtomicUsize::new(0);
        pool.with_conn("a", opener(dir.path(), "a", &opens), |c| write(c, 1))
            .unwrap();
        // A copy with three rows put over the file.
        let other = dir.path().join("other.db");
        {
            let mut c = store::open(&other).unwrap();
            for v in 1..=3 {
                write(&mut c, v).unwrap();
            }
            close(c);
        }
        // The old WAL has frames of the old file (two rows).
        pool.with_conn("a", || unreachable!("open"), |c| write(c, 9))
            .unwrap();
        assert!(!wal_empty(&dir.path().join("a.db")));
        std::fs::rename(&other, dir.path().join("a.db")).unwrap();
        // A read finds the file replaced and goes to the write connection, which reopens it.
        let n = pool
            .with_read("a", opener(dir.path(), "a", &opens), count_rows)
            .unwrap();
        assert_eq!(n, 3, "the new file, not the pages of the old WAL");
        assert_eq!(opens.load(Ordering::SeqCst), 2);
        let n = pool
            .with_conn("a", opener(dir.path(), "a", &opens), count_rows)
            .unwrap();
        assert_eq!(n, 3);
        pool.shutdown();
        let mut conn = store::open(dir.path().join("a.db")).unwrap();
        assert_eq!(count_rows(&mut conn).unwrap(), 3);
    }

    /// A copy holds no connection or permit of the database: reads and writes continue while it
    /// runs on its own connection, and closing the database waits for it.
    #[test]
    fn a_copy_takes_no_reader_and_the_closing_waits_for_it() {
        let dir = tempfile::tempdir().unwrap();
        let pool = BasePool::start();
        let opens = AtomicUsize::new(0);
        pool.with_conn("a", opener(dir.path(), "a", &opens), |c| write(c, 1))
            .unwrap();
        let file = dir.path().join("a.db");
        let vacuum = |to: &std::path::Path| {
            let c = store::open(&file).unwrap();
            c.execute("VACUUM INTO ?1", [to.to_string_lossy().as_ref()])
                .unwrap();
        };
        let inside = std::sync::Barrier::new(2);
        let (go, wait_go) = std::sync::mpsc::channel::<()>();
        std::thread::scope(|s| {
            s.spawn(|| {
                let wait_go = wait_go;
                pool.with_copy_turn("a", || {
                    inside.wait();
                    wait_go.recv().unwrap();
                    vacuum(&dir.path().join("copy-1.db"));
                })
                .expect("the turn of the copy");
            });
            inside.wait();
            // While the copy runs, every reader is free and writes do not wait for it.
            assert_eq!(pool.waiting("a"), 0, "nobody waits for the copy");
            pool.with_write("a", || unreachable!("open"), |c| write(c, 2))
                .unwrap();
            assert_eq!(
                pool.with_read("a", || unreachable!("open"), count_rows)
                    .unwrap(),
                2
            );
            let closing = s.spawn(|| {
                pool.with_closed("a", || {
                    assert!(
                        dir.path().join("copy-1.db").is_file(),
                        "the copy is complete before the closing"
                    );
                });
            });
            std::thread::sleep(Duration::from_millis(50));
            go.send(()).unwrap();
            closing.join().unwrap();
        });
        // A database the pool does not keep open also gets a copy turn.
        assert!(!pool.is_open("a"));
        assert_eq!(
            pool.with_copy_turn("a", || vacuum(&dir.path().join("copy-2.db"))),
            Some(())
        );
        assert!(dir.path().join("copy-2.db").is_file());
        assert!(pool.map().get("a").is_none(), "the turn leaves no slot");
    }

    /// Descriptors of this process open on `path` (Linux; elsewhere `None`): the connections of
    /// the pool to the file, counted by the system rather than by the pool itself.
    fn open_fds(path: &std::path::Path) -> Option<usize> {
        if !cfg!(target_os = "linux") {
            return None;
        }
        let target = std::fs::canonicalize(path).ok()?;
        let fds = std::fs::read_dir("/proc/self/fd").ok()?;
        Some(
            fds.filter_map(|e| e.ok())
                .filter(|e| std::fs::read_link(e.path()).is_ok_and(|l| l == target))
                .count(),
        )
    }

    fn wal_empty(db: &std::path::Path) -> bool {
        let mut wal = db.as_os_str().to_owned();
        wal.push("-wal");
        std::fs::metadata(std::path::PathBuf::from(wal)).map_or(true, |m| m.len() == 0)
    }

    /// The pool ends with its owner, not with the last `Arc`: a thread holding the pool for a
    /// moment (the sweeper between its `Weak::upgrade` and its sweep, a daily copy about to start)
    /// neither keeps files open after shutdown nor reopens them. Otherwise the files would stay
    /// open until that thread released the pool, and it would close them, checkpoint and all, on
    /// its own thread later.
    #[test]
    fn a_shutdown_closes_every_file_while_another_thread_holds_the_pool() {
        let dir = tempfile::tempdir().unwrap();
        let pool = BasePool::start();
        let opens = AtomicUsize::new(0);
        pool.with_conn("a", opener(dir.path(), "a", &opens), |c| write(c, 1))
            .unwrap();
        assert_eq!(
            pool.with_read("a", || unreachable!("open"), count_rows)
                .unwrap(),
            1
        );
        let file = dir.path().join("a.db");
        if let Some(n) = open_fds(&file) {
            assert!(n >= 2, "the write and the read connection are open: {n}");
        }
        assert!(!wal_empty(&file), "the write is in the WAL");
        // The sweeper or a daily copy upgraded its `Weak` just now.
        let held = pool.clone();
        pool.shutdown();
        drop(pool);
        assert!(!held.is_open("a"));
        if let Some(n) = open_fds(&file) {
            assert_eq!(n, 0, "no connection to the file is left open");
        }
        assert!(wal_empty(&file), "the WAL was checkpointed into the file");
        let before = std::fs::read(&file).unwrap();
        // What the holder does next opens nothing.
        held.sweep();
        assert!(held.with_copy_turn("a", || ()).is_none());
        let r = held.with_conn("a", opener(dir.path(), "a", &opens), count_rows);
        assert!(r.unwrap_err().to_string().contains("зупиняється"));
        let r = held.with_exclusive("a", opener(dir.path(), "a", &opens), count_rows);
        assert!(r.is_err());
        held.write_soon("a", Box::new(|c| write(c, 2)));
        if let Some(n) = open_fds(&file) {
            assert_eq!(n, 0);
        }
        assert_eq!(
            std::fs::read(&file).unwrap(),
            before,
            "the file is untouched"
        );
    }

    /// A copy is running when the owner ends the pool: shutdown returns only after the copy
    /// connection is closed, whichever of the two reaches the database first.
    #[test]
    fn a_shutdown_waits_for_the_copy_that_runs() {
        let dir = tempfile::tempdir().unwrap();
        let pool = BasePool::start();
        let opens = AtomicUsize::new(0);
        pool.with_conn("a", opener(dir.path(), "a", &opens), |c| write(c, 1))
            .unwrap();
        let file = dir.path().join("a.db");
        let copy = dir.path().join("copy.db");
        let copied = AtomicBool::new(false);
        let inside = std::sync::Barrier::new(2);
        let (go, wait_go) = std::sync::mpsc::channel::<()>();
        std::thread::scope(|s| {
            let held = pool.clone();
            let copier = s.spawn(|| {
                let (held, wait_go) = (held, wait_go);
                held.with_copy_turn("a", || {
                    inside.wait();
                    wait_go.recv().unwrap();
                    let c = store::open(&file).unwrap();
                    c.execute("VACUUM INTO ?1", [copy.to_string_lossy().as_ref()])
                        .unwrap();
                    drop(c);
                    copied.store(true, Ordering::SeqCst);
                })
                .expect("the turn of the copy");
            });
            inside.wait();
            let stopper = s.spawn(|| pool.shutdown());
            go.send(()).unwrap();
            stopper.join().unwrap();
            assert!(
                copied.load(Ordering::SeqCst),
                "the shutdown returned before the copy ended"
            );
            if let Some(n) = open_fds(&file) {
                assert_eq!(n, 0, "no connection to the file is left open");
            }
            copier.join().unwrap();
        });
        assert!(copy.is_file());
        assert!(!pool.is_open("a"));
    }

    /// «If free»: a write that waits for nobody runs, one behind a busy connection is skipped.
    #[test]
    fn a_service_write_is_skipped_while_the_connection_is_busy() {
        let dir = tempfile::tempdir().unwrap();
        let pool = BasePool::start();
        let opens = AtomicUsize::new(0);
        pool.with_conn("a", opener(dir.path(), "a", &opens), |c| write(c, 1))
            .unwrap();
        assert!(pool.try_write("a", |c| write(c, 2)).is_some());
        let inside = std::sync::Barrier::new(2);
        let done = std::sync::Barrier::new(2);
        std::thread::scope(|s| {
            s.spawn(|| {
                pool.with_write(
                    "a",
                    || unreachable!("open"),
                    |_| {
                        inside.wait();
                        done.wait();
                        Ok(())
                    },
                )
                .unwrap();
            });
            inside.wait();
            assert!(pool.try_write("a", |c| write(c, 3)).is_none());
            done.wait();
        });
        let n = pool
            .with_conn("a", || unreachable!("open"), count_rows)
            .unwrap();
        assert_eq!(n, 2);
        // A service write does not open a closed database.
        assert!(pool.try_write("b", |c| write(c, 1)).is_none());
    }

    /// A write queued for later (`write_soon`) for a database that has left the pool does not bring
    /// its slot back, because only the sweeper would remove an empty slot.
    #[test]
    fn a_queued_write_of_a_closed_base_leaves_no_slot() {
        let pool = BasePool::start();
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let task = {
            let _rt = rt.enter();
            pool.spawn_write("gone", Box::new(|c| write(c, 1)))
        };
        rt.block_on(task.expect("a task of the runtime")).unwrap();
        assert!(pool.map().get("gone").is_none());
    }

    /// A lease's clock (for the request log): a write behind another waits while the first holds
    /// the write connection and learns how many were queued ahead; the first write's hold is its
    /// whole lease; a read of an open database waits for nobody and has no write times; the times
    /// are read after the lease has ended.
    #[test]
    fn a_lease_tells_its_waits_and_its_hold() {
        let dir = tempfile::tempdir().unwrap();
        let pool = BasePool::start();
        let opens = AtomicUsize::new(0);
        pool.with_conn("a", opener(dir.path(), "a", &opens), |c| write(c, 1))
            .unwrap();
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .unwrap();
        let _rt = rt.enter();
        let hold = Duration::from_millis(150);
        let first = rt.block_on(pool.lease("a", Route::Write)).unwrap();
        let first_clock = first.clock();
        let mut cx = Context::from_waker(Waker::noop());
        let mut second = Box::pin(pool.lease("a", Route::Write));
        assert!(second.as_mut().poll(&mut cx).is_pending());
        let mut third = Box::pin(pool.lease("a", Route::Write));
        assert!(third.as_mut().poll(&mut cx).is_pending());
        // Reading the open database waits for no write.
        let read = rt.block_on(pool.lease("a", Route::Read)).unwrap();
        let r = read.clock().times();
        assert!(r.read_wait.is_some_and(|w| w < hold), "{r:?}");
        assert_eq!(
            (r.write_wait, r.write_queue, r.write_hold),
            (None, None, None)
        );
        drop(read);
        std::thread::sleep(hold);
        drop(first);
        let f = first_clock.times();
        assert!(f.write_hold.is_some_and(|h| h >= hold), "{f:?}");
        assert_eq!(f.write_queue, Some(0), "{f:?}");
        assert!(f.write_wait.is_some_and(|w| w < hold), "{f:?}");
        assert_eq!(f.read_wait, None);
        // An ended lease's hold time does not grow.
        assert_eq!(first_clock.times(), f);
        let second = rt.block_on(second).unwrap();
        let s = second.clock().times();
        assert!(s.write_wait.is_some_and(|w| w >= hold), "{s:?}");
        assert_eq!(s.write_queue, Some(0), "{s:?}");
        // The lease still holds the write connection, so the hold is counted up to now.
        assert!(s.write_hold.is_some(), "{s:?}");
        drop(second);
        let third = rt.block_on(third).unwrap();
        let t = third.clock().times();
        assert_eq!(t.write_queue, Some(1), "{t:?}");
        assert!(t.write_wait.is_some_and(|w| w >= hold), "{t:?}");
        drop(third);
        // Nobody is left in the queue.
        let slot = pool.map().get("a").cloned().unwrap();
        assert_eq!(slot.write_queued.load(Ordering::SeqCst), 0);
    }

    /// The read connection reserved for interactive reads (the pool's parallel test). Of four
    /// computations (a report, the heavy signals) on a database with four readers, three take read
    /// connections and the fourth waits. An interactive read (a document, a list) gets the last
    /// connection immediately instead of waiting behind them (1,69 s on x86, up to 16 s on the
    /// stand). The waiting computation runs when one of the three ends.
    #[test]
    fn a_reader_is_kept_back_from_the_computations() {
        let dir = tempfile::tempdir().unwrap();
        let pool = BasePool::start();
        assert_eq!(pool.limits().readers, DEFAULT_READERS);
        let opens = AtomicUsize::new(0);
        pool.with_conn("a", opener(dir.path(), "a", &opens), |c| write(c, 1))
            .unwrap();
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .unwrap();
        let _rt = rt.enter();
        fn heavy(pool: &BasePool) -> impl Future<Output = Result<Lease, Error>> + '_ {
            pool.lease_as(
                "a",
                Route::Read,
                ReadClass::SlowOnLargeData,
                Turn::Write,
                LeaseClock::default(),
            )
        }
        let mut cx = Context::from_waker(Waker::noop());
        let mut computations = Vec::new();
        for _ in 0..DEFAULT_READERS - 1 {
            computations.push(rt.block_on(heavy(&pool)).unwrap());
        }
        let mut fourth = Box::pin(heavy(&pool));
        assert!(
            fourth.as_mut().poll(&mut cx).is_pending(),
            "a computation past readers − 1 waits"
        );
        // The interactive read waits for no computation.
        let started = Instant::now();
        let read = rt.block_on(pool.lease("a", Route::Read)).unwrap();
        assert!(started.elapsed() < Duration::from_millis(100));
        let r = read.clock().times();
        assert!(
            r.read_wait.is_some_and(|w| w < Duration::from_millis(100)),
            "{r:?}"
        );
        // A query interactive by its input: `DependsOnParams` of the query, `engine::usecase`
        // (`a_query_by_input_reads_in_the_form_its_input_chooses`); the signals read ready first
        // (`rpc::tests::the_signals_are_interactive_first`).
        drop(read);
        drop(computations.pop());
        let fourth = rt.block_on(fourth).unwrap();
        drop(fourth);
        drop(computations);
        // A database with one reader reserves none.
        assert_eq!(computation_permits(1), 1);
        assert_eq!(computation_permits(4), 3);
    }

    /// A lease rejected past the limit (1009 `BUSY`) still records its wait and queue on the
    /// caller's clock (for logging the rejected message): for a write, the wait for the write
    /// permit, with no hold; for a read with every read connection busy, the read wait. A write
    /// queued for a database permit is a waiter the engine sees (`engine::platform::writers`), so
    /// the trial re-closing of a closed month gives way to it. Neither the permit holder nor a
    /// write that gave up waiting counts.
    #[test]
    fn a_queued_write_is_a_waiter_the_engine_sees() {
        let dir = tempfile::tempdir().unwrap();
        let pool = BasePool::start();
        pool.set_limits(PoolLimits {
            readers: 0,
            write_wait: Duration::from_secs(3),
            ..PoolLimits::default()
        });
        let opens = AtomicUsize::new(0);
        pool.with_conn("a", opener(dir.path(), "a", &opens), |c| write(c, 1))
            .unwrap();
        let slot = pool.map().get("a").cloned().unwrap();
        let file =
            std::fs::canonicalize(&slot.state().file.as_ref().expect("a file").path).unwrap();
        let waits = || engine::platform::writers::any_waiting(&file);
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .unwrap();
        let _rt = rt.enter();
        let holder = rt.block_on(pool.lease("a", Route::Write)).unwrap();
        assert!(!waits(), "the holder of the permit does not wait");
        let mut queued = Box::pin(pool.lease("a", Route::Write));
        let mut cx = Context::from_waker(Waker::noop());
        assert!(queued.as_mut().poll(&mut cx).is_pending());
        assert!(waits(), "a write in the queue of the permit");
        drop(queued);
        assert!(!waits(), "a wait given up");
        drop(holder);
    }

    #[test]
    fn a_refused_lease_tells_its_wait() {
        let dir = tempfile::tempdir().unwrap();
        let pool = BasePool::start();
        let wait = Duration::from_millis(150);
        pool.set_limits(PoolLimits {
            readers: 1,
            write_wait: wait,
            ..PoolLimits::default()
        });
        let opens = AtomicUsize::new(0);
        pool.with_conn("a", opener(dir.path(), "a", &opens), |c| write(c, 1))
            .unwrap();
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .unwrap();
        let holder = rt.block_on(pool.lease("a", Route::Write)).unwrap();
        let clock = LeaseClock::default();
        let refused = rt.block_on(pool.lease_on("a", Route::Write, clock.clone()));
        assert_eq!(refused.err().map(|e| e.code()), Some(1009));
        let w = clock.times();
        assert!(w.write_wait.is_some_and(|d| d >= wait), "{w:?}");
        assert_eq!(
            (w.write_queue, w.write_hold, w.read_wait),
            (Some(0), None, None)
        );
        drop(holder);
        let reader = rt.block_on(pool.lease("a", Route::Read)).unwrap();
        let clock = LeaseClock::default();
        let refused = rt.block_on(pool.lease_on("a", Route::Read, clock.clone()));
        assert_eq!(refused.err().map(|e| e.code()), Some(1009));
        let r = clock.times();
        assert!(r.read_wait.is_some_and(|d| d >= wait), "{r:?}");
        assert_eq!(
            (r.write_wait, r.write_queue, r.write_hold),
            (None, None, None)
        );
        drop(reader);
        let slot = pool.map().get("a").cloned().unwrap();
        assert_eq!(slot.write_queued.load(Ordering::SeqCst), 0);
    }

    /// A lease has one limit for its whole wait: a read that got its read permit late and found the
    /// database closed waits for the write permit only for the rest of the limit. A second whole
    /// limit would add up to 2 × 50 s, past the 60 s the client waits.
    ///
    /// The read gets its read permit only after the closing ends, so a lease that waits a whole
    /// limit from its read permit is rejected no sooner than one limit after the closing ended: a
    /// deadline never comes early, and the check fails such a lease on any machine. The lease with
    /// one limit is rejected one limit after its start: the closing lasts ¾ of the limit, leaving a
    /// margin for wake-ups on a loaded machine (a fixed «limit + ¼» failed at 1.88 s for 1.5 s).
    #[test]
    fn a_lease_has_one_limit_for_its_whole_wait() {
        let dir = tempfile::tempdir().unwrap();
        let pool = BasePool::start();
        let wait = Duration::from_secs(2);
        pool.set_limits(PoolLimits {
            readers: 1,
            write_wait: wait,
            ..PoolLimits::default()
        });
        let opens = AtomicUsize::new(0);
        pool.with_conn("a", opener(dir.path(), "a", &opens), |c| write(c, 1))
            .unwrap();
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .unwrap();
        let _rt = rt.enter();
        let (inside, is_inside) = std::sync::mpsc::channel();
        let (go, wait_go) = std::sync::mpsc::channel::<()>();
        let (closing, is_closing) = std::sync::mpsc::channel();
        let (end_closing, wait_end_closing) = std::sync::mpsc::channel::<()>();
        let (writing, is_writing) = std::sync::mpsc::channel();
        let (end_writing, wait_end_writing) = std::sync::mpsc::channel::<()>();
        let pool = &pool;
        std::thread::scope(|s| {
            // A read holds the one read permit.
            s.spawn(move || {
                pool.with_read(
                    "a",
                    || unreachable!("open"),
                    |_| {
                        inside.send(()).unwrap();
                        wait_go.recv().unwrap();
                        Ok(())
                    },
                )
                .unwrap();
            });
            is_inside.recv().unwrap();
            // A restore waits for it, then closes the database.
            s.spawn(move || {
                pool.with_closed("a", || {
                    closing.send(()).unwrap();
                    wait_end_closing.recv().unwrap();
                });
            });
            until("the closing is in the queue", || pool.waiting("a") == 1);
            // A message's read, queued behind the closing.
            let started = Instant::now();
            let mut read = Box::pin(pool.lease("a", Route::Read));
            let mut cx = Context::from_waker(Waker::noop());
            assert!(read.as_mut().poll(&mut cx).is_pending());
            go.send(()).unwrap();
            is_closing.recv().unwrap();
            // A write permit holder queued while the database is closed gets the permit first and
            // keeps the database closed (the session read before a shutdown).
            s.spawn(move || {
                pool.with_slot("a", |c| {
                    assert!(c.is_none(), "the base is closed");
                    writing.send(()).unwrap();
                    wait_end_writing.recv().unwrap();
                })
                .unwrap();
            });
            until("the write is in the queue", || pool.waiting("a") == 1);
            // The closing lasts a good part of the limit.
            std::thread::sleep(wait * 3 / 4);
            let closed = Instant::now();
            end_closing.send(()).unwrap();
            is_writing.recv().unwrap();
            let r = rt.block_on(read);
            let refused = Instant::now();
            end_writing.send(()).unwrap();
            assert_eq!(r.err().map(|e| e.code()), Some(1009));
            assert!(
                refused < closed + wait,
                "the lease was refused {:?} after its start and {:?} after the closing ended: a \
                 second whole limit {wait:?} from its read permit",
                refused - started,
                refused - closed
            );
        });
    }
}
