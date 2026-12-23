//! The service jobs of the process: **one queue** with priorities below the interactive requests.
//! All background work of the server runs here (the migrations and the re-closing after an upgrade,
//! the trial re-closing, the copies of the databases and of the catalog, the WAL checkpoints, the
//! pruning of copies and sessions, the service writes past their staleness bound, the delivery of
//! bug reports, the help warm-up), never on a dedicated thread (the rule `threads` of
//! `cargo xtask rules`: an OS thread is created only here, in the pool and at the server entry
//! point).
//!
//! | Priority | Jobs | Rule |
//! |---|---|---|
//! | [`Priority::UserOperation`] | the upgrade and the re-closing after it (immediately after startup) | first |
//! | [`Priority::Background`] | the trial re-closing, the service writes, the bug reports, the warm-up | after them |
//! | [`Priority::Maintenance`] | copies, checkpoints, pruning | last; **one per disk at a time** |
//!
//! * **One job per database at a time**, and the databases are served **round-robin**: a database
//!   with many jobs does not keep the others waiting behind all of them.
//! * **Heavy work** ([`Needs::heavy`]) runs with a [`HeavyPermit`] of the process semaphore
//!   ([`HeavyPermits`]: one for every core but one, limited by memory, round-robin across
//!   databases), the same semaphore that the `Computation` reads of the pool take.
//! * A job runs in **slices** ([`ServiceJob::run`] → [`Progress`]): a slice that is not the last
//!   goes back into the queue, so a job of a higher priority can run between two slices, and
//!   stopping the server waits for one slice at most.
//! * A job of a given kind and database waits in the queue only **once** ([`JobQueue::submit`]: a
//!   second one is the same job).
//!
//! The workers start with the first job; the owner (`Services`) stops the queue before it closes
//! the pool. A job keeps a weak handle to the server ([`Server`]), so the queue never keeps the
//! services alive.

pub mod heavy;
pub mod maintenance;
pub mod service_writes;

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, Weak};
use std::time::{Duration, Instant};

use engine::App;
use serde::Serialize;

pub use heavy::{HeavyPermit, HeavyPermits};
pub use service_writes::{ServiceWrite, ServiceWrites};

use crate::services::Services;

/// A job's priority; the queue follows the order of the variants.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Priority {
    /// Work a user is waiting for (upgrading the databases after startup and re-closing their
    /// months).
    UserOperation,
    /// Light work done while the databases are idle.
    Background,
    /// Copies, checkpoints and pruning: one a disk at a time.
    Maintenance,
}

/// The kind of a job: the closed list of the server's background work.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum JobKind {
    /// The migrations, run after startup, of a database from an older build (`crate::upgrade`).
    Upgrade,
    /// Re-closes a database's months after an upgrade that changed their norms (`crate::upgrade`,
    /// keyed by `reclosed_for`).
    Reclose,
    /// The scan of open databases for the trial re-closing (`crate::trial_reclose`). It is light:
    /// it queues the passes.
    TrialReclose,
    /// A trial re-closing of one database's stale closed months while the database is idle. Heavy.
    TrialPass,
    /// Flushes a database's service writes that are past their staleness bound ([`ServiceWrites`]).
    FlushServiceWrites,
    /// Delivers the bug report outbox (`crate::bug_report`).
    BugReports,
    /// The check of new versions of the program (`crate::update_check`): a request to the source
    /// of the build at most once a day.
    UpdateCheck,
    /// The warm-up after the start: the index of the help, the rule of compression, the
    /// artifacts of the build (`crate::artifacts::Warmup`).
    Warmup,
    /// The daily copy of a database (`crate::backups::daily`).
    DailyCopy,
    /// The daily copy of the catalog.
    CatalogCopy,
    /// `wal_checkpoint` of a database that has been idle for a while.
    Checkpoint,
    /// The copies past the rule of keeping (`crate::backups::BackupPolicy`), the trash.
    PruneBackups,
    /// The ended sessions past their keeping (`retention` of `sys_core_auth_sessions`).
    PruneSessions,
    /// The steps of a database's long writes (`crate::steps`): closing a year, a repost, the demo
    /// data. Each slice runs one step of the database's oldest running task.
    Steps,
    /// Checks the databases and queues any maintenance that is due (daily copies, checkpoints,
    /// pruning).
    Schedule,
    /// The work of an extension of the server (`crate::extension::ExtensionHooks::run`).
    Extension,
}

impl JobKind {
    pub const fn priority(self) -> Priority {
        match self {
            JobKind::Upgrade | JobKind::Reclose | JobKind::Steps => Priority::UserOperation,
            JobKind::TrialReclose
            | JobKind::TrialPass
            | JobKind::FlushServiceWrites
            | JobKind::BugReports
            | JobKind::UpdateCheck
            | JobKind::Warmup
            | JobKind::Schedule
            | JobKind::Extension => Priority::Background,
            JobKind::DailyCopy
            | JobKind::CatalogCopy
            | JobKind::Checkpoint
            | JobKind::PruneBackups
            | JobKind::PruneSessions => Priority::Maintenance,
        }
    }
}

/// What a job needs before a slice runs.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Needs {
    /// Needs a heavy work permit ([`HeavyPermits`]).
    pub heavy: bool,
    /// The disk it reads and writes: one [`Priority::Maintenance`] job a disk at a time.
    pub disk: Option<DiskId>,
}

/// A disk (the device of a file system).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[repr(transparent)]
pub struct DiskId(u64);

/// The disk that holds `path` (the disk of its directory if the file does not exist yet). On
/// systems that cannot report it (not Unix), all paths count as one disk.
pub fn disk_of(path: &Path) -> DiskId {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let probe = path
            .ancestors()
            // saturate: a path the system cannot read: the first one that exists names the disk
            .find_map(|p| std::fs::metadata(p).ok())
            .map(|m| m.dev());
        // saturate: no ancestor of the path exists: all such paths count as one disk
        DiskId(probe.unwrap_or(0))
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        DiskId(0)
    }
}

/// What a slice of a job came to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Progress {
    /// The job is done.
    Done,
    /// Run again after this pause (the next slice, or the next round of a periodic job).
    Again(Duration),
}

/// A job in the queue.
pub trait ServiceJob: Send + 'static {
    fn kind(&self) -> JobKind;
    /// The database the job works on (`None`: a job of the server or the catalog).
    fn base(&self) -> Option<String>;
    fn needs(&self) -> Needs {
        Needs::default()
    }
    /// One slice of the work.
    fn run(&mut self, env: &JobEnv<'_>) -> Progress;
}

/// What a slice of a job gets.
pub struct JobEnv<'a> {
    stop: &'a AtomicBool,
    /// The heavy work permit, if the job asked for one.
    pub heavy: Option<&'a HeavyPermit>,
}

impl JobEnv<'_> {
    /// The server stops: a long slice ends at its next boundary.
    pub fn stopping(&self) -> bool {
        self.stop.load(Ordering::SeqCst)
    }
}

/// The server as a job sees it: the application and a weak handle of the services.
#[derive(Clone)]
pub struct Server {
    app: Arc<App>,
    services: Weak<Services>,
}

impl Server {
    pub fn new(app: Arc<App>, services: &Arc<Services>) -> Server {
        Server {
            app,
            services: Arc::downgrade(services),
        }
    }

    /// A weak handle to the live server.
    pub fn of(live: &Live) -> Server {
        Server {
            app: live.app.clone(),
            services: Arc::downgrade(&live.services),
        }
    }

    /// The server while it lives and its pool is not shut.
    pub fn live(&self) -> Option<Live> {
        let services = self.services.upgrade()?;
        if services.pool_is_shut() {
            return None;
        }
        Some(Live {
            app: self.app.clone(),
            services,
        })
    }
}

/// The server held for one slice of a job.
#[derive(Clone)]
pub struct Live {
    app: Arc<App>,
    services: Arc<Services>,
}

impl Live {
    pub fn new(app: Arc<App>, services: Arc<Services>) -> Live {
        Live { app, services }
    }

    pub fn app(&self) -> &App {
        &self.app
    }

    pub fn services(&self) -> &Services {
        &self.services
    }

    /// Handles a JSON-RPC message from `caller` on this thread, like
    /// [`crate::AppState::dispatch_blocking`]. A job that calls methods of its own server (an
    /// extension, `crate::extension`) uses it, so each call goes through the dispatcher with all
    /// the usual checks.
    pub fn dispatch_blocking(&self, text: &str, caller: &crate::Caller) -> engine::RpcOutput {
        let mut h = crate::rpc::handle_message_as(&self.app, &self.services, text, caller);
        h.complete_answers(&self.app, &self.services);
        h.complete_jobs(&self.app, &Server::of(self));
        h.run_deferred();
        h.output
    }
}

struct Entry {
    seq: u64,
    kind: JobKind,
    base: Option<String>,
    /// What the job needs. It is asked once, at submission, never under the queue lock.
    needs: Needs,
    not_before: Instant,
    job: Box<dyn ServiceJob>,
}

struct Running {
    kind: JobKind,
    base: Option<String>,
    disk: Option<DiskId>,
    /// The job holds (or is waiting for) a heavy work permit.
    heavy: bool,
    /// The job was submitted again while it ran: it runs once more after its slice.
    again: bool,
}

#[derive(Default)]
struct State {
    pending: Vec<Entry>,
    running: HashMap<u64, Running>,
    seq: u64,
    /// The database of the job last picked at each priority.
    served: HashMap<Priority, String>,
    /// Slices run and panicked, by kind (`/health`).
    slices: BTreeMap<JobKind, u64>,
    panics: u64,
}

struct Inner {
    state: Mutex<State>,
    changed: Condvar,
    stop: AtomicBool,
    heavy: HeavyPermits,
    workers: Mutex<Vec<std::thread::JoinHandle<()>>>,
    size: usize,
    started: AtomicBool,
    submitted: AtomicU64,
}

/// The process's queue of service jobs.
#[derive(Clone)]
pub struct JobQueue {
    inner: Arc<Inner>,
}

impl std::fmt::Debug for JobQueue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("JobQueue")
            .field("workers", &self.inner.size)
            .finish_non_exhaustive()
    }
}

/// How long a worker waits for a heavy work permit before putting the job back into the queue.
const HEAVY_WAIT: Duration = Duration::from_secs(2);

/// How soon the queue rechecks a due heavy job that it skipped for lack of a permit.
const HEAVY_LOOK_AGAIN: Duration = Duration::from_millis(250);

/// What `/health` tells of the queue.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QueueHealth {
    pub workers: usize,
    pub pending: usize,
    pub running: Vec<JobKind>,
    pub slices: BTreeMap<JobKind, u64>,
    pub panics: u64,
}

impl JobQueue {
    /// Creates a queue whose heavy jobs take permits from `heavy` (the pool's semaphore). It has
    /// enough workers for every permit, plus one for light jobs.
    pub fn new(heavy: HeavyPermits) -> JobQueue {
        let size = (heavy.total() + 1).clamp(2, 8);
        JobQueue {
            inner: Arc::new(Inner {
                state: Mutex::new(State::default()),
                changed: Condvar::new(),
                stop: AtomicBool::new(false),
                heavy,
                workers: Mutex::new(Vec::new()),
                size,
                started: AtomicBool::new(false),
                submitted: AtomicU64::new(0),
            }),
        }
    }

    /// Queues `job` to run now. Returns `false` if the queue is stopping or a job of the same kind
    /// and database is already waiting (that one runs).
    pub fn submit(&self, job: impl ServiceJob) -> bool {
        self.submit_after(job, Duration::ZERO)
    }

    /// Queues `job` to run after `pause`. If a job of the same kind and database is already
    /// waiting, it is moved to the earlier of the two times and the new job is dropped.
    pub fn submit_after(&self, job: impl ServiceJob, pause: Duration) -> bool {
        if self.stopping() {
            return false;
        }
        let at = Instant::now() + pause;
        let (kind, base, needs) = (job.kind(), job.base(), job.needs());
        {
            let mut st = self.inner.state();
            if let Some(e) = st
                .pending
                .iter_mut()
                .find(|e| e.kind == kind && e.base == base)
            {
                e.not_before = e.not_before.min(at);
                drop(st);
                self.inner.changed.notify_all();
                return false;
            }
            // The same job is running: it runs once more after this slice, to pick up what arrived
            // meanwhile.
            if let Some(r) = st
                .running
                .values_mut()
                .find(|r| r.kind == kind && r.base == base)
            {
                r.again = true;
                return false;
            }
            st.seq += 1;
            let seq = st.seq;
            st.pending.push(Entry {
                seq,
                kind,
                base,
                needs,
                not_before: at,
                job: Box::new(job),
            });
        }
        self.inner.submitted.fetch_add(1, Ordering::Relaxed);
        self.start_workers();
        self.inner.changed.notify_all();
        true
    }

    /// Stops the queue: no new jobs, running slices finish, and the workers are joined (except the
    /// calling thread, when a job itself drops the server's last handle).
    pub fn stop(&self) {
        self.halt();
        self.join();
    }

    /// The queue stops taking and starting jobs; the slices under way go on (their owner closes
    /// what they use, then [`Self::join`]s them).
    pub fn halt(&self) {
        self.inner.stop.store(true, Ordering::SeqCst);
        self.inner.changed.notify_all();
    }

    /// Waits for the workers after [`Self::halt`] (all but the thread of the caller).
    pub fn join(&self) {
        let workers = std::mem::take(&mut *self.inner.workers());
        let me = std::thread::current().id();
        for w in workers {
            if w.thread().id() == me {
                continue;
            }
            if w.join().is_err() {
                tracing::warn!("потік службових задач завершився з помилкою");
            }
        }
        self.inner.state().pending.clear();
    }

    pub fn stopping(&self) -> bool {
        self.inner.stop.load(Ordering::SeqCst)
    }

    /// The heavy work semaphore the jobs draw permits from.
    pub fn heavy(&self) -> &HeavyPermits {
        &self.inner.heavy
    }

    /// Whether a job of `kind` (for database `base`, or for any database if `None`) is running or
    /// due now.
    pub fn busy_with(&self, kind: JobKind, base: Option<&str>) -> bool {
        let st = self.inner.state();
        let now = Instant::now();
        let matches = |k: JobKind, b: &Option<String>| {
            k == kind && base.is_none_or(|base| b.as_deref() == Some(base))
        };
        st.running.values().any(|r| matches(r.kind, &r.base))
            || st
                .pending
                .iter()
                .any(|e| matches(e.kind, &e.base) && e.not_before <= now)
    }

    /// Waits until no job of `kind` (for database `base`) is running or due, and returns `false`
    /// after `timeout` (used when a stand starts, and in tests).
    pub fn wait_for(&self, kind: JobKind, base: Option<&str>, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        while self.busy_with(kind, base) {
            if Instant::now() >= deadline {
                return false;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        true
    }

    /// The queue statistics for `/health`.
    pub fn health(&self) -> QueueHealth {
        let st = self.inner.state();
        QueueHealth {
            workers: self.inner.size,
            pending: st.pending.len(),
            running: st.running.values().map(|r| r.kind).collect(),
            slices: st.slices.clone(),
            panics: st.panics,
        }
    }

    fn start_workers(&self) {
        if self.inner.started.swap(true, Ordering::SeqCst) {
            return;
        }
        let mut workers = self.inner.workers();
        for n in 0..self.inner.size {
            let inner = Arc::downgrade(&self.inner);
            let spawned = std::thread::Builder::new()
                .name(format!("service-jobs-{n}"))
                .spawn(move || work(&inner));
            match spawned {
                Ok(h) => workers.push(h),
                Err(e) => tracing::error!("потік службових задач не запущено: {e}"),
            }
        }
    }
}

impl Inner {
    fn state(&self) -> MutexGuard<'_, State> {
        // Whole statements under the lock: a poisoned state is whole.
        self.state.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn workers(&self) -> MutexGuard<'_, Vec<std::thread::JoinHandle<()>>> {
        self.workers.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Picks the next job that may run now: the highest priority first; within it, the database
    /// after the one served last, then that database's oldest job. Databases with a running job,
    /// and disks with a running maintenance job, have to wait. Returns `Err` if nothing can run
    /// now, with the time the next job is due.
    fn pick(&self, st: &mut State, now: Instant) -> Result<Entry, Option<Instant>> {
        let busy_bases: Vec<&str> = st
            .running
            .values()
            .filter_map(|r| r.base.as_deref())
            .collect();
        let busy_disks: Vec<DiskId> = st.running.values().filter_map(|r| r.disk).collect();
        // Start a heavy job only if a job permit is free now, and keep at least one worker for
        // light jobs, so service writes stay within their staleness bound even while every database
        // is being re-closed.
        let heavy_running = st.running.values().filter(|r| r.heavy).count();
        let heavy_may_start = heavy_running + 1 < self.size
            && heavy_running < self.heavy.job_cap()
            && self.heavy.job_available();
        let mut next_due: Option<Instant> = None;
        let mut best: Option<(Priority, bool, &str, u64, usize)> = None;
        for (i, e) in st.pending.iter().enumerate() {
            if e.not_before > now {
                // saturate: the first due moment found
                next_due = Some(next_due.map_or(e.not_before, |d| d.min(e.not_before)));
                continue;
            }
            // saturate: a server job, not tied to a database, counts as database ""
            let base = e.base.as_deref().unwrap_or("");
            if e.base.is_some() && busy_bases.contains(&base) {
                continue;
            }
            if e.needs.heavy && !heavy_may_start {
                // Returning a permit does not wake the queue, so check again soon.
                let soon = now + HEAVY_LOOK_AGAIN;
                // saturate: the first due moment found
                next_due = Some(next_due.map_or(soon, |d| d.min(soon)));
                continue;
            }
            let priority = e.kind.priority();
            if priority == Priority::Maintenance
                && let Some(d) = e.needs.disk
                && busy_disks.contains(&d)
            {
                continue;
            }
            // Rotate through the databases: those after the last one served come first.
            let served = st.served.get(&priority).map(String::as_str);
            let later = served.is_none_or(|s| base > s);
            let key = (priority, !later, base, e.seq, i);
            if best.is_none_or(|b| (key.0, key.1, key.2, key.3) < (b.0, b.1, b.2, b.3)) {
                best = Some(key);
            }
        }
        match best {
            Some((priority, _, base, _, i)) => {
                let base = base.to_string();
                st.served.insert(priority, base);
                Ok(st.pending.swap_remove(i))
            }
            None => Err(next_due),
        }
    }
}

/// A worker of the queue.
fn work(inner: &Weak<Inner>) {
    loop {
        let Some(inner) = inner.upgrade() else {
            return;
        };
        let mut st = inner.state();
        if inner.stop.load(Ordering::SeqCst) {
            return;
        }
        let entry = match inner.pick(&mut st, Instant::now()) {
            Ok(e) => e,
            Err(due) => {
                // saturate: nothing due: look again in a minute
                let wait = due.map_or(Duration::from_secs(60), |d| {
                    d.saturating_duration_since(Instant::now())
                });
                let wait = wait.clamp(Duration::from_millis(1), Duration::from_secs(60));
                let (g, _) = inner
                    .changed
                    .wait_timeout(st, wait)
                    .unwrap_or_else(|p| p.into_inner());
                drop(g);
                continue;
            }
        };
        let needs = entry.needs.clone();
        st.running.insert(
            entry.seq,
            Running {
                kind: entry.kind,
                base: entry.base.clone(),
                disk: needs
                    .disk
                    .filter(|_| entry.kind.priority() == Priority::Maintenance),
                heavy: needs.heavy,
                again: false,
            },
        );
        drop(st);
        let Entry {
            seq,
            kind,
            base,
            needs: _,
            mut job,
            ..
        } = entry;
        let heavy = if needs.heavy {
            // saturate: a server job takes its permit as database ""
            let key = base.as_deref().unwrap_or("");
            match inner
                .heavy
                .acquire_blocking(key, Instant::now() + HEAVY_WAIT)
            {
                Some(p) => Some(p),
                None => {
                    finish(
                        &inner,
                        seq,
                        kind,
                        base,
                        needs,
                        job,
                        Some(Duration::from_millis(200)),
                        false,
                    );
                    continue;
                }
            }
        } else {
            None
        };
        let env = JobEnv {
            stop: &inner.stop,
            heavy: heavy.as_ref(),
        };
        let ran = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| job.run(&env)));
        drop(heavy);
        let (again, panicked) = match ran {
            Ok(Progress::Done) => (None, false),
            Ok(Progress::Again(d)) => (Some(d), false),
            Err(_) => {
                tracing::error!(?kind, base = ?base, "службова задача обірвалася");
                (None, true)
            }
        };
        finish(&inner, seq, kind, base, needs, job, again, panicked);
    }
}

/// Ends a slice: the job leaves the running set and, if `again` is set, goes back into the queue
/// after that pause.
#[expect(
    clippy::too_many_arguments,
    reason = "the parts of one entry of the queue taken apart for its slice"
)]
fn finish(
    inner: &Inner,
    seq: u64,
    kind: JobKind,
    base: Option<String>,
    needs: Needs,
    job: Box<dyn ServiceJob>,
    again: Option<Duration>,
    panicked: bool,
) {
    let mut st = inner.state();
    let wanted = st.running.remove(&seq).is_some_and(|r| r.again);
    // Submitted again while it ran: run once more, immediately.
    let again = again.or(wanted.then_some(Duration::ZERO));
    *st.slices.entry(kind).or_insert(0) += 1;
    if panicked {
        st.panics += 1;
    }
    if let Some(pause) = again
        && !inner.stop.load(Ordering::SeqCst)
    {
        let at = Instant::now() + pause;
        // A job of the same kind and database submitted meanwhile is this one: keep the earlier
        // time.
        if let Some(e) = st
            .pending
            .iter_mut()
            .find(|e| e.kind == kind && e.base == base)
        {
            e.not_before = e.not_before.min(at);
        } else {
            st.seq += 1;
            let seq = st.seq;
            st.pending.push(Entry {
                seq,
                kind,
                base,
                needs,
                not_before: at,
                job,
            });
        }
    }
    drop(st);
    inner.changed.notify_all();
}

/// Starts a server's background work (`ledgerd app`, `ledgerd serve`), all as jobs in the one
/// queue: upgrading databases from an older build and, with `reclose`, re-closing them afterwards
/// (`crate::upgrade`); the trial re-closing (`crate::trial_reclose`); scheduled maintenance
/// ([`maintenance::Schedule`]: copies, checkpoints, pruning); delivery of bug reports; and the
/// check for new versions.
pub fn start_service_work(state: &crate::AppState, reclose: bool) {
    crate::upgrade::start(state, reclose);
    crate::trial_reclose::start(state, crate::trial_reclose::TrialConfig::default());
    let services = state.services();
    // The rule of the compression and the artifacts of the build (`buildId`, `metaHash`).
    crate::artifacts::Warmup::submit(&services.jobs, &state.app);
    services
        .jobs
        .submit(maintenance::Schedule::new(state.job_server()));
    if let Some(reporter) = services.bug_reports() {
        services.jobs.submit_after(
            crate::bug_report::Retry::new(reporter),
            crate::bug_report::RETRY_FIRST,
        );
    }
    if let Some(updates) = services.updates() {
        services.jobs.submit(crate::update_check::Job::new(updates));
    }
}

/// What `GET /health` reports about the service work: the queue, heavy work permits, service writes
/// (with their skips), the copies (their total size, what a user must delete, the free space and
/// the last rejected or failed copy) and the WAL of the open databases.
pub fn health(services: &Services) -> serde_json::Value {
    let backups = match services.bases() {
        Ok(dir) => {
            let layout = dir.layout();
            serde_json::json!({
                "held": crate::backups::held(layout),
                // saturate: if the disk does not report its free space, report it as unknown
                "freeBytes": fs4::available_space(layout.root()).ok(),
                "lastFailure": crate::backups::last_copy_failure(layout),
                "ruleProblem": crate::backups::rule_problem(layout),
            })
        }
        Err(_) => serde_json::Value::Null,
    };
    let wal: Vec<u64> = services
        .pool
        .open_bases()
        .iter()
        .filter_map(|id| services.pool.file_of(id))
        .map(|p| {
            let mut w = p.into_os_string();
            w.push("-wal");
            // saturate: no WAL: 0 bytes
            std::fs::metadata(PathBuf::from(w)).map_or(0, |m| m.len())
        })
        .collect();
    let holds = engine::platform::steps::holds::counts();
    serde_json::json!({
        "queue": services.jobs.health(),
        "heavy": services.jobs.heavy().health(),
        "serviceWrites": services.service_writes.health(),
        // How long calls and task steps held the writer since startup, compared with their class
        // budgets, and the last hold that exceeded one. `/health` needs no login, so for the unit
        // that held the writer it reports only the time and, for a part of a demo template, the
        // program's own label of that part, never database data (the kind, date or id of a
        // document): those are in the server log warning
        // (`engine::platform::steps::holds::note_step`).
        "holds": {
            "noted": holds.0,
            "overBudget": holds.1,
            "longestMs": holds.2,
            "lastOver": engine::platform::steps::holds::last_over().map(|o| serde_json::json!({
                "method": o.method,
                "hold": o.hold,
                "ms": o.took_ms,
                "budgetMs": o.budget_ms,
                "part": o.unit.as_ref().and_then(|u| u.part),
                // saturate: a hold never reaches u64::MAX ms
                "unitMs": o.unit.map(|u| u64::try_from(u.took.as_millis()).unwrap_or(u64::MAX)),
            })),
        },
        "backups": backups,
        "wal": {
            "bases": wal.len(),
            "bytes": wal.iter().sum::<u64>(),
            // saturate: with no open database, the largest WAL is 0
            "largestBytes": wal.iter().max().copied().unwrap_or(0),
        },
    })
}

/// Reaps a helper process the server started (a browser, a file manager) when it ends. Its exit
/// status means nothing; the wait only frees the process entry.
pub fn reap(mut child: std::process::Child) {
    let spawned = std::thread::Builder::new()
        .name("reap-child".into())
        .spawn(move || {
            if let Err(e) = child.wait() {
                tracing::debug!("допоміжний процес не дочекано: {e}");
            }
        });
    if let Err(e) = spawned {
        tracing::debug!("допоміжний процес не дочекано: {e}");
    }
}

/// The memory available now, in bytes: `MemAvailable` from `/proc/meminfo`, or less if the server
/// runs in a container whose limit (cgroup v2 `memory.max`) leaves less. `None` if the system
/// cannot report it (not Linux).
pub fn available_memory() -> Option<u64> {
    // saturate: without the file the system cannot report memory (not Linux), so memory sets no
    // limit
    let system = std::fs::read_to_string("/proc/meminfo").ok();
    let system = system.and_then(|t| meminfo_value(&t, "MemAvailable:"));
    let container = container_free();
    match (system, container) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, b) => a.or(b),
    }
}

/// The memory of the node: `MemTotal`, or the limit of the container when it is lower.
pub fn total_memory() -> Option<u64> {
    // saturate: without the file the system cannot report it
    let system = std::fs::read_to_string("/proc/meminfo").ok();
    let system = system.and_then(|t| meminfo_value(&t, "MemTotal:"));
    // saturate: no cgroup v2 file means no container limit
    let limit = std::fs::read_to_string("/sys/fs/cgroup/memory.max")
        // saturate: no file of the system: the memory does not limit
        .ok()
        // saturate: no limit of the container (`max`)
        .and_then(|t| t.trim().parse::<u64>().ok());
    match (system, limit) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, b) => a.or(b),
    }
}

/// Reads a value such as `MemAvailable:` from the text of `/proc/meminfo`, in bytes.
fn meminfo_value(text: &str, key: &str) -> Option<u64> {
    let line = text.lines().find(|l| l.starts_with(key))?;
    let kib: u64 = line.split_whitespace().nth(1)?.parse().ok()?;
    kib.checked_mul(1024)
}

/// The memory a container may still take: its limit less its usage.
fn container_free() -> Option<u64> {
    // saturate: no cgroup v2 file means no container limit
    let max = std::fs::read_to_string("/sys/fs/cgroup/memory.max").ok();
    // saturate: no cgroup v2 file means no container limit
    let current = std::fs::read_to_string("/sys/fs/cgroup/memory.current").ok();
    cgroup_free(max, current)
}

/// The memory a container may still use: its limit minus its usage. `None` if there is no limit
/// (`max`) or no cgroup.
fn cgroup_free(max: Option<String>, current: Option<String>) -> Option<u64> {
    let max: u64 = max?.trim().parse().ok()?;
    let current: u64 = current?.trim().parse().ok()?;
    Some(max.saturating_sub(current))
}

/// How many databases a pool keeps open at once on a node with `memory` bytes. An open database
/// holds its page cache and connections, about 64 MB for a full one; they get a quarter of the
/// memory, within 4 to 64 databases. If the memory is unknown, the limit is 16.
pub fn max_open_for(memory: Option<u64>) -> usize {
    const PER_BASE: u64 = 64 * 1024 * 1024;
    match memory {
        Some(m) => usize::try_from(m / 4 / PER_BASE)
            // saturate: a count beyond usize means no limit (clamped below)
            .unwrap_or(usize::MAX)
            .clamp(4, 64),
        None => 16,
    }
}

/// Disk space that a copy or an upgrade must leave free.
pub const DISK_RESERVE: u64 = 512 * 1024 * 1024;

/// Checks that the disk of `dir` has room for a file of `size` bytes: the free space must hold the
/// file × 1,2 plus [`DISK_RESERVE`]. `Err` holds the reason, worded for the user.
pub fn check_space(dir: &Path, size: u64) -> Result<(), String> {
    #[cfg(test)]
    if let Some(free) = FREE_IN_TESTS.with(std::cell::Cell::get) {
        return space_verdict(free, size);
    }
    let probe = dir
        .ancestors()
        .find(|p| p.exists())
        .map_or_else(|| PathBuf::from("."), Path::to_path_buf);
    let free = fs4::available_space(&probe)
        .map_err(|e| format!("вільне місце на диску не визначено: {e}"))?;
    space_verdict(free, size)
}

#[cfg(test)]
thread_local! {
    /// The free space [`check_space`] sees on this thread of a test (a full disk without one).
    pub static FREE_IN_TESTS: std::cell::Cell<Option<u64>> = const { std::cell::Cell::new(None) };
}

/// [`check_space`] of `free` bytes for a file of `size`.
pub fn space_verdict(free: u64, size: u64) -> Result<(), String> {
    let need = size.saturating_add(size / 5).saturating_add(DISK_RESERVE);
    if free >= need {
        return Ok(());
    }
    Err(format!(
        "Бракує місця на диску: потрібно {} МБ (розмір бази × 1,2 і резерв {} МБ), вільно {} МБ",
        need / (1024 * 1024),
        DISK_RESERVE / (1024 * 1024),
        free / (1024 * 1024)
    ))
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicUsize;

    use super::*;

    fn queue() -> JobQueue {
        JobQueue::new(HeavyPermits::new(2, Arc::new(|| Some(u64::MAX))))
    }

    /// A job that records its runs into `log` and sleeps `took` a slice, `slices` slices.
    struct Probe {
        kind: JobKind,
        base: Option<&'static str>,
        disk: Option<DiskId>,
        heavy: bool,
        took: Duration,
        slices: usize,
        log: Log,
        running: Arc<AtomicUsize>,
        most: Arc<AtomicUsize>,
    }

    impl ServiceJob for Probe {
        fn kind(&self) -> JobKind {
            self.kind
        }
        fn base(&self) -> Option<String> {
            self.base.map(str::to_string)
        }
        fn needs(&self) -> Needs {
            Needs {
                heavy: self.heavy,
                disk: self.disk,
            }
        }
        fn run(&mut self, _env: &JobEnv<'_>) -> Progress {
            let n = self.running.fetch_add(1, Ordering::SeqCst) + 1;
            self.most.fetch_max(n, Ordering::SeqCst);
            self.log.lock().unwrap().push((self.kind, self.base));
            std::thread::sleep(self.took);
            self.running.fetch_sub(1, Ordering::SeqCst);
            self.slices = self.slices.saturating_sub(1);
            if self.slices == 0 {
                Progress::Done
            } else {
                Progress::Again(Duration::ZERO)
            }
        }
    }

    type Log = Arc<Mutex<Vec<(JobKind, Option<&'static str>)>>>;

    fn probe(kind: JobKind, base: Option<&'static str>, log: &Log) -> Probe {
        Probe {
            kind,
            base,
            disk: None,
            heavy: false,
            took: Duration::from_millis(5),
            slices: 1,
            log: log.clone(),
            running: Arc::new(AtomicUsize::new(0)),
            most: Arc::new(AtomicUsize::new(0)),
        }
    }

    /// Re-closing many databases (heavy jobs) must neither starve the light jobs nor take more
    /// permits than jobs may hold (one is left for the reports). Each heavy job holds its worker
    /// until the light one runs: if the light job got no worker, nothing would release them (the
    /// test's guard then fails it). No wall-clock time decides the result.
    #[test]
    fn the_light_jobs_go_on_while_the_heavy_ones_wait_for_their_permits() {
        struct Held {
            base: &'static str,
            released: Arc<AtomicBool>,
            running: Arc<AtomicUsize>,
            most: Arc<AtomicUsize>,
        }
        impl ServiceJob for Held {
            fn kind(&self) -> JobKind {
                JobKind::Reclose
            }
            fn base(&self) -> Option<String> {
                Some(self.base.into())
            }
            fn needs(&self) -> Needs {
                Needs {
                    heavy: true,
                    disk: None,
                }
            }
            fn run(&mut self, _: &JobEnv<'_>) -> Progress {
                let n = self.running.fetch_add(1, Ordering::SeqCst) + 1;
                self.most.fetch_max(n, Ordering::SeqCst);
                let guard = Instant::now() + Duration::from_secs(20);
                while !self.released.load(Ordering::SeqCst) && Instant::now() < guard {
                    std::thread::sleep(Duration::from_millis(1));
                }
                self.running.fetch_sub(1, Ordering::SeqCst);
                Progress::Done
            }
        }
        struct Release {
            released: Arc<AtomicBool>,
            heavy_running: Arc<AtomicUsize>,
            seen: Arc<AtomicUsize>,
        }
        impl ServiceJob for Release {
            fn kind(&self) -> JobKind {
                JobKind::FlushServiceWrites
            }
            fn base(&self) -> Option<String> {
                Some("e".into())
            }
            fn run(&mut self, _: &JobEnv<'_>) -> Progress {
                self.seen
                    .store(self.heavy_running.load(Ordering::SeqCst), Ordering::SeqCst);
                self.released.store(true, Ordering::SeqCst);
                Progress::Done
            }
        }
        let q = JobQueue::new(HeavyPermits::new(2, Arc::new(|| Some(u64::MAX))));
        let released = Arc::new(AtomicBool::new(false));
        let running = Arc::new(AtomicUsize::new(0));
        let most = Arc::new(AtomicUsize::new(0));
        for base in ["a", "b", "c", "d"] {
            q.submit(Held {
                base,
                released: released.clone(),
                running: running.clone(),
                most: most.clone(),
            });
        }
        // A heavy job holds its permit.
        let guard = Instant::now() + Duration::from_secs(20);
        while running.load(Ordering::SeqCst) == 0 {
            assert!(Instant::now() < guard, "no heavy job started");
            std::thread::sleep(Duration::from_millis(1));
        }
        let seen = Arc::new(AtomicUsize::new(0));
        q.submit(Release {
            released: released.clone(),
            heavy_running: running.clone(),
            seen: seen.clone(),
        });
        assert!(
            q.wait_for(JobKind::FlushServiceWrites, None, Duration::from_secs(20)),
            "the light job got no worker behind the heavy ones"
        );
        assert_eq!(
            seen.load(Ordering::SeqCst),
            1,
            "it ran while a heavy job held its permit"
        );
        assert!(q.wait_for(JobKind::Reclose, None, Duration::from_secs(20)));
        assert_eq!(
            most.load(Ordering::SeqCst),
            1,
            "the jobs hold one permit of two"
        );
        q.stop();
    }

    #[test]
    fn one_copy_a_disk_at_a_time() {
        // Twenty databases on one disk with copies due: never two copies at once.
        let q = queue();
        let log: Log = Arc::default();
        let running = Arc::new(AtomicUsize::new(0));
        let most = Arc::new(AtomicUsize::new(0));
        const BASES: [&str; 20] = [
            "b01", "b02", "b03", "b04", "b05", "b06", "b07", "b08", "b09", "b10", "b11", "b12",
            "b13", "b14", "b15", "b16", "b17", "b18", "b19", "b20",
        ];
        for b in BASES {
            let mut p = probe(JobKind::DailyCopy, Some(b), &log);
            p.disk = Some(DiskId(7));
            p.running = running.clone();
            p.most = most.clone();
            assert!(q.submit(p));
        }
        assert!(q.wait_for(JobKind::DailyCopy, None, Duration::from_secs(10)));
        assert_eq!(log.lock().unwrap().len(), 20);
        assert_eq!(most.load(Ordering::SeqCst), 1, "one copy a disk");
        q.stop();
    }

    #[test]
    fn higher_priority_comes_between_slices_and_a_job_waits_once() {
        let q = queue();
        let log: Log = Arc::default();
        let mut long = probe(JobKind::DailyCopy, Some("a"), &log);
        long.slices = 5;
        long.took = Duration::from_millis(20);
        long.disk = Some(DiskId(1));
        q.submit(long);
        std::thread::sleep(Duration::from_millis(5));
        // A second copy of the same database is the same job.
        assert!(!q.submit(probe(JobKind::DailyCopy, Some("a"), &log)));
        q.submit(probe(JobKind::Upgrade, Some("a"), &log));
        assert!(q.wait_for(JobKind::DailyCopy, Some("a"), Duration::from_secs(10)));
        let log = log.lock().unwrap().clone();
        let upgrade = log.iter().position(|e| e.0 == JobKind::Upgrade).unwrap();
        assert!(
            upgrade < log.len() - 1,
            "the upgrade came between the slices: {log:?}"
        );
        assert_eq!(log.iter().filter(|e| e.0 == JobKind::Upgrade).count(), 1);
        // Five slices: submitting the job again while it ran did not create a second job, and the
        // same one simply went on.
        assert_eq!(
            log.iter().filter(|e| e.0 == JobKind::DailyCopy).count(),
            5,
            "{log:?}"
        );
        q.stop();
    }

    #[test]
    fn the_bases_go_round() {
        let q = JobQueue::new(HeavyPermits::new(1, Arc::new(|| Some(u64::MAX))));
        let log: Log = Arc::default();
        // A blocker keeps both workers busy while the queue fills.
        let gate = Arc::new(Mutex::new(()));
        let held = gate.lock().unwrap();
        let holding = Arc::new(AtomicUsize::new(0));
        struct Hold(Arc<Mutex<()>>, &'static str, Arc<AtomicUsize>);
        impl ServiceJob for Hold {
            fn kind(&self) -> JobKind {
                JobKind::Warmup
            }
            fn base(&self) -> Option<String> {
                Some(self.1.into())
            }
            fn run(&mut self, _: &JobEnv<'_>) -> Progress {
                self.2.fetch_add(1, Ordering::SeqCst);
                drop(self.0.lock().unwrap());
                Progress::Done
            }
        }
        q.submit(Hold(gate.clone(), "h1", holding.clone()));
        q.submit(Hold(gate.clone(), "h2", holding.clone()));
        // Both workers hold their blocker before the queue fills.
        let guard = Instant::now() + Duration::from_secs(20);
        while holding.load(Ordering::SeqCst) < 2 {
            assert!(Instant::now() < guard, "the blockers did not start");
            std::thread::sleep(Duration::from_millis(1));
        }
        for (kind, base) in [
            (JobKind::TrialReclose, "a"),
            (JobKind::FlushServiceWrites, "a"),
            (JobKind::BugReports, "a"),
            (JobKind::TrialReclose, "b"),
        ] {
            q.submit(probe(kind, Some(base), &log));
        }
        drop(held);
        for k in [
            JobKind::TrialReclose,
            JobKind::FlushServiceWrites,
            JobKind::BugReports,
        ] {
            assert!(q.wait_for(k, None, Duration::from_secs(10)));
        }
        let bases: Vec<_> = log.lock().unwrap().iter().map(|e| e.1.unwrap()).collect();
        assert_eq!(bases.len(), 4);
        let b = bases.iter().position(|b| *b == "b").unwrap();
        assert!(
            b <= 1,
            "«b» is not left behind all the jobs of «a»: {bases:?}"
        );
        q.stop();
    }

    #[test]
    fn a_panicking_job_is_counted_and_the_queue_goes_on() {
        struct Boom;
        impl ServiceJob for Boom {
            fn kind(&self) -> JobKind {
                JobKind::Warmup
            }
            fn base(&self) -> Option<String> {
                None
            }
            fn run(&mut self, _: &JobEnv<'_>) -> Progress {
                panic!("a job that fails (test)")
            }
        }
        let q = queue();
        q.submit(Boom);
        assert!(q.wait_for(JobKind::Warmup, None, Duration::from_secs(5)));
        let log: Log = Arc::default();
        q.submit(probe(JobKind::Checkpoint, Some("a"), &log));
        assert!(q.wait_for(JobKind::Checkpoint, None, Duration::from_secs(5)));
        assert_eq!(q.health().panics, 1);
        assert_eq!(log.lock().unwrap().len(), 1);
        q.stop();
        assert!(!q.submit(probe(JobKind::Checkpoint, Some("a"), &log)));
    }

    #[test]
    fn space_is_size_and_a_fifth_and_the_reserve() {
        let mb = 1024 * 1024;
        assert!(space_verdict(DISK_RESERVE + 120 * mb, 100 * mb).is_ok());
        let refused = space_verdict(DISK_RESERVE + 119 * mb, 100 * mb).unwrap_err();
        assert!(refused.starts_with("Бракує місця на диску"), "{refused}");
    }

    #[test]
    fn the_open_bases_follow_the_memory() {
        let gb = 1024 * 1024 * 1024;
        assert_eq!(max_open_for(None), 16);
        assert_eq!(max_open_for(Some(gb)), 4);
        assert_eq!(max_open_for(Some(8 * gb)), 32);
        assert_eq!(max_open_for(Some(64 * gb)), 64);
    }

    #[test]
    fn memory_of_the_container_is_its_limit_less_its_use() {
        assert_eq!(
            cgroup_free(Some("1000\n".into()), Some("400\n".into())),
            Some(600)
        );
        assert_eq!(cgroup_free(Some("max\n".into()), Some("400".into())), None);
        assert_eq!(
            meminfo_value(
                "MemTotal: 8 kB\nMemAvailable:    2048 kB\n",
                "MemAvailable:"
            ),
            Some(2048 * 1024)
        );
    }
}
