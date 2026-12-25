//! What every server request can reach: the pool of open databases, the database directory, the
//! logins, the bug reports, how the server listens, the process's queue of service jobs and its
//! buffer of service writes (`crate::jobs`; presence lives in process memory,
//! `engine::platform::presence::PresenceBoard`). Each part has its own locking:
//!
//! | Part | Lock | Held for |
//! |---|---|---|
//! | [`BasePool`] | the map: short; the queue of each database (write and read permits) | a lookup; the message of that database |
//! | [`CatalogDirectory`] | the catalog write lock | one short transaction of `catalog.db` |
//! | [`AuthService`] | its cache | a few map operations, never SQL |
//! | [`JobQueue`], [`ServiceWrites`] | their own | a push into a queue or a buffer |
//! | [`ServerInfo`], the outbox | `RwLock` | a copy |
//! | the signing keys ([`Services::keys`]) | `RwLock`; the check of their file: `try_lock` | a copy of a pointer; one caller per [`crate::secrets::KEYS_RECHECK`] |
//!
//! None of them is held while another *database* is locked, so a slow call on database A never
//! delays database B (see `crate::pool` for the lock order).

use std::sync::{Arc, Mutex, RwLock};

use engine::{App, Error};
use rusqlite::Connection;

use crate::auth::{AuthService, SINGLE_BASE};
use crate::directory::{CatalogDirectory, Directory};
use crate::jobs::{JobEnv, JobKind, JobQueue, Progress, ServiceJob, ServiceWrite, ServiceWrites};
use crate::pool::BasePool;

/// How the server listens.
#[derive(Debug, Clone, Default)]
pub struct ServerInfo {
    pub port: u16,
    /// Whether the server is currently listening on the local network.
    pub lan_active: bool,
    /// The address the server listens on (`None` if not given: the loopback is assumed).
    pub bind: Option<std::net::IpAddr>,
    /// This server's executable if the process supplied it (`server.agentSetup.get`); `None` means
    /// the executable of the current process.
    pub executable: Option<std::path::PathBuf>,
    /// The names of the channels the server mounted (`AppState::with_channels`), in the order of
    /// their routes (`server.agentSetup.get` → `channels`); none in a build without channels.
    pub channels: Vec<&'static str>,
    /// The data directory `server.agentSetup.get` reports instead of that of the database registry
    /// (for a test or script whose directory is a temporary one on the machine).
    pub data_dir: Option<std::path::PathBuf>,
    /// The kind of installation (`crate::profile`): whether the loopback is «this computer».
    pub profile: crate::profile::ServerProfile,
    /// Proxies whose `X-Forwarded-For` supplies the client address (`--trusted-proxy`).
    pub trusted_proxies: crate::profile::TrustedProxies,
    /// The «Мережевий доступ» settings given by the environment (`crate::config`): they override
    /// `settings.json`, and `server.network.set` does not change them.
    pub network_env: crate::config::NetworkEnv,
    /// `OBLIK_SERVER_ADMIN_PASSWORD` (or its `_FILE`) as at start: while it is set, it is the
    /// server administrator password.
    pub admin_password: Option<crate::config::Secret>,
    /// Whether the databases and their users are shown before the login (`OBLIK_LOGIN_BY_NAME`,
    /// `crate::usecases::auth::lists_hidden`).
    pub login_names: crate::profile::LoginNames,
    /// The state of the copies outside this server (`OBLIK_OFFSITE_STATUS`, `crate::offsite`).
    pub offsite_status: Option<std::path::PathBuf>,
    /// The access token of the local clients (`crate::local_token`): `ledgerd app` has one, and its
    /// loopback counts as «this computer» only for a request that carries it. With `None`, the
    /// profile alone makes the loopback this computer (`serve --db`, a test).
    pub local_token: Option<crate::local_token::LocalToken>,
    /// Whether the build (or the start) asks for the first-start consent (`crate::consent`): only
    /// the archives for download do.
    pub consent_asked: bool,
}

/// Server parts shared by all requests.
pub struct Services {
    pub pool: Arc<BasePool>,
    pub directory: Directory,
    pub auth: AuthService,
    /// Database states after start (`crate::upgrade`): a database awaiting its migrations or being
    /// upgraded rejects its calls with 1009 `UPGRADING`.
    pub upgrades: crate::upgrade::Upgrades,
    /// The process's single queue of service jobs (`crate::jobs`); its heavy jobs share the pool's
    /// semaphore for heavy work.
    pub jobs: JobQueue,
    /// The service writes of the databases, merged and bounded (`crate::jobs::ServiceWrites`).
    pub service_writes: ServiceWrites,
    /// A weak handle of these services once they are shared (`crate::AppState`): the jobs keep
    /// the server by it, never alive.
    me: std::sync::OnceLock<std::sync::Weak<Services>>,
    server: RwLock<ServerInfo>,
    /// The bug report outbox and delivery (`bug.report`); `None` if not configured.
    bug_reports: RwLock<Option<Arc<crate::bug_report::Reporter>>>,
    /// The new version check (`crate::update_check`); `None` if the build has none.
    updates: RwLock<Option<Arc<crate::update_check::Updates>>>,
    /// Methods of the composition's extensions (`crate::extension`), looked up after the server
    /// methods (`crate::usecases::find`); unset means none.
    extension_methods: std::sync::OnceLock<Vec<&'static crate::usecases::Method>>,
    /// Extensions started on this server (`crate::extension::ServerExtension::start`), in
    /// composition order; unset means none.
    extensions: std::sync::OnceLock<Vec<crate::extension::Started>>,
    /// The single database file of `ledgerd serve --db` (`None` if in memory or in app mode): the
    /// database is reopened from it if the file was replaced outside the server.
    single_file: Option<std::path::PathBuf>,
    /// The catalog in memory of `ledgerd serve --db` ([`Services::memory_catalog`]).
    memory_catalog: Mutex<Option<Arc<crate::catalog::Catalog>>>,
    /// The server's signing keys (`crate::secrets::ServerKeys`), which seal the delegated agent
    /// tokens and back the channel signers (`crate::channels`). Every reader takes them here,
    /// through [`Services::keys`]. They have their own lock, held only to copy a pointer; rereading
    /// replaces the set in place.
    keys: RwLock<crate::secrets::ServerKeys>,
    /// The state of key file rereading ([`Services::keys`]): what is known about the file. Its lock
    /// is only ever taken with `try_lock`: one caller checks the file while the others continue
    /// with the current set.
    keys_watch: Mutex<crate::secrets::KeyWatch>,
    /// When the file of the keys was last looked at, milliseconds of [`Services::monotonic`].
    keys_looked_at: std::sync::atomic::AtomicU64,
    /// The starting point of [`Services::monotonic`].
    born: std::time::Instant,
    /// The binding secret of delegated tokens: kept only in this process's memory, or taken from
    /// `OBLIK_DELEGATION_SECRET`.
    binding: RwLock<crate::auth_delegated::BindingSecret>,
    /// `WRITE` issues per session in the last hour (`crate::auth_delegated::IssueLog`).
    pub delegations: crate::auth_delegated::IssueLog,
    /// The limits of the dry runs of agent tokens (`crate::dry_runs`).
    pub dry_runs: crate::dry_runs::DryRunLimit,
    /// Messages the server is running now, for bug reports (`crate::running`).
    pub running: crate::running::Running,
    /// Seconds added to the delegated token clock ([`Services::now`]): a test of a lifetime moves
    /// it instead of waiting. Only with the tests' `test-clock` feature; the release `ledgerd` has
    /// no such field.
    #[cfg(feature = "test-clock")]
    clock_offset: std::sync::atomic::AtomicI64,
}

impl std::fmt::Debug for Services {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let keys = self.current_keys();
        f.debug_struct("Services")
            .field("app_mode", &self.is_app_mode())
            .field("keys", &keys.kids())
            .field("binding", &self.binding())
            .finish_non_exhaustive()
    }
}

impl Services {
    /// A server bound to one database (`ledgerd serve --db`): the database `local`, kept open.
    pub fn single(conn: Connection) -> Services {
        let file = conn
            .path()
            .filter(|p| !p.is_empty())
            .map(std::path::PathBuf::from);
        let pool = BasePool::start();
        // Every write to the single database happens in a pool lease (`crate::auth::life`).
        pool.require_scope(&conn);
        pool.pin(SINGLE_BASE, conn);
        let mut services = Services::new(pool, Directory::Single);
        services.single_file = file;
        services
    }

    /// App mode: the catalog of a data directory. A call without a database is a build artifact
    /// (`engine::artifacts`), answered without any connection.
    pub fn app_mode(directory: CatalogDirectory) -> Services {
        Services::new(BasePool::start(), Directory::Catalog(directory))
    }

    fn new(pool: Arc<BasePool>, directory: Directory) -> Self {
        let live = pool.live_tokens().clone();
        Services {
            jobs: JobQueue::new(pool.heavy().clone()),
            service_writes: ServiceWrites::default(),
            me: std::sync::OnceLock::new(),
            pool,
            directory,
            // The memory of the live tokens is the pool's: its leases are the scopes of the writes.
            auth: AuthService::sharing(Default::default(), 12, live),
            upgrades: crate::upgrade::Upgrades::default(),
            server: RwLock::new(ServerInfo::default()),
            bug_reports: RwLock::new(None),
            updates: RwLock::new(None),
            extension_methods: std::sync::OnceLock::new(),
            extensions: std::sync::OnceLock::new(),
            single_file: None,
            memory_catalog: Mutex::new(None),
            keys: RwLock::new(crate::secrets::ServerKeys::new(
                Vec::new(),
                crate::secrets::KeySource::Process,
            )),
            keys_watch: Mutex::new(crate::secrets::KeyWatch::default()),
            keys_looked_at: std::sync::atomic::AtomicU64::new(0),
            born: std::time::Instant::now(),
            binding: RwLock::new(crate::auth_delegated::BindingSecret::from_env()),
            delegations: crate::auth_delegated::IssueLog::default(),
            dry_runs: crate::dry_runs::DryRunLimit::of_environment(),
            running: crate::running::Running::default(),
            #[cfg(feature = "test-clock")]
            clock_offset: std::sync::atomic::AtomicI64::new(0),
        }
    }

    /// The moment of the delegated tokens, seconds of the Unix epoch: their issue, their terms,
    /// the window of their operations of the journal.
    #[cfg(not(feature = "test-clock"))]
    pub fn now(&self) -> u64 {
        channel::unix_now()
    }

    /// The moment of the delegated tokens, moved by the offset of a test (feature `test-clock`).
    #[cfg(feature = "test-clock")]
    pub fn now(&self) -> u64 {
        let offset = self.clock_offset.load(std::sync::atomic::Ordering::Relaxed);
        channel::unix_now().saturating_add_signed(offset)
    }

    /// Offsets the clock of [`Services::now`] and the session clock (their idle limit,
    /// `AuthService::set_clock_offset`) by `seconds` from real time, so a test of a lifetime or of
    /// the idle limit need not sleep. Only with the tests' `test-clock` feature.
    #[cfg(feature = "test-clock")]
    pub fn set_clock_offset(&self, seconds: i64) {
        self.clock_offset
            .store(seconds, std::sync::atomic::Ordering::Relaxed);
        self.auth.set_clock_offset(seconds);
    }

    /// The clock for key rereading: time since this `Services` was created, shifted by a test
    /// offset (feature `test-clock`). It is monotonic, so a jump of the machine clock has no
    /// effect.
    fn monotonic(&self) -> std::time::Duration {
        let real = self.born.elapsed();
        #[cfg(feature = "test-clock")]
        let real = {
            let offset = self.clock_offset.load(std::sync::atomic::Ordering::Relaxed);
            let moved = std::time::Duration::from_secs(offset.unsigned_abs());
            if offset >= 0 {
                real.saturating_add(moved)
            } else {
                real.saturating_sub(moved)
            }
        };
        real
    }

    /// The server's signing keys (a copy: the set is behind an `Arc`). Every reader takes them here
    /// (the check and issue of a delegated token, a channel signer), so a reread set takes effect
    /// on the next call of each. At most once per [`crate::secrets::KEYS_RECHECK`], the arriving
    /// call checks the key file ([`crate::secrets::KeyWatch::look`]); meanwhile others take the
    /// current set without waiting, and the set's lock is held only to copy or replace its pointer.
    /// Neither the file nor any database is written.
    pub fn keys(&self) -> crate::secrets::ServerKeys {
        self.reread_keys_if_due();
        self.current_keys()
    }

    /// The current set, without a look at the file.
    fn current_keys(&self) -> crate::secrets::ServerKeys {
        self.keys.read().unwrap_or_else(|p| p.into_inner()).clone()
    }

    /// One look at the file of the keys when [`crate::secrets::KEYS_RECHECK`] has passed since
    /// the last one (or since the keys were set); none from a caller that finds another one
    /// looking.
    fn reread_keys_if_due(&self) {
        use std::sync::atomic::Ordering;
        let every = millis(crate::secrets::KEYS_RECHECK);
        let due =
            |now: u64| now.saturating_sub(self.keys_looked_at.load(Ordering::Acquire)) >= every;
        let now = millis(self.monotonic());
        if !due(now) {
            return;
        }
        let Ok(mut watch) = self.keys_watch.try_lock() else {
            return;
        };
        // Another caller may have looked between the first test and the lock.
        if !due(now) {
            return;
        }
        self.keys_looked_at.store(now, Ordering::Release);
        let current = self.current_keys();
        if let Some(next) = watch.look(&current, self.wall_now()) {
            *self.keys.write().unwrap_or_else(|p| p.into_inner()) = next;
        }
    }

    /// Sets the server's keys (at start, `crate::AppState::with_services`, or in a test with its
    /// own keys). Rereading follows their source (`KeySource::watched_file`): the first check,
    /// [`crate::secrets::KEYS_RECHECK`] later, reads the file again, so a rotation between the read
    /// at start and this call is not missed.
    pub fn set_keys(&self, keys: crate::secrets::ServerKeys) {
        let mut watch = self.keys_watch.lock().unwrap_or_else(|p| p.into_inner());
        *watch = crate::secrets::KeyWatch::default();
        *self.keys.write().unwrap_or_else(|p| p.into_inner()) = keys;
        self.keys_looked_at.store(
            millis(self.monotonic()),
            std::sync::atomic::Ordering::Release,
        );
    }

    /// [`Services::now`] as a date: the moment against which retired keys expire.
    fn wall_now(&self) -> chrono::DateTime<chrono::Utc> {
        // saturate: a moment past the dates of `chrono` (beyond the year 262 000) is not a clock;
        // the real one then
        let at = i64::try_from(self.now()).ok();
        match at.and_then(|s| chrono::DateTime::from_timestamp(s, 0)) {
            Some(at) => at,
            None => crate::clock::now(),
        }
    }

    /// The binding secret of delegated agent tokens.
    pub fn binding(&self) -> crate::auth_delegated::BindingSecret {
        self.binding
            .read()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }

    /// Another secret of the binding: a shared one (a test of two processes) or a new secret of
    /// the process (a test of a restart).
    pub fn set_binding(&self, binding: crate::auth_delegated::BindingSecret) {
        *self.binding.write().unwrap_or_else(|p| p.into_inner()) = binding;
    }

    /// An in-memory catalog, created on first use, that counts server administrator password
    /// attempts where there is no data directory (`ledgerd serve --db`, `crate::server_admin`).
    pub fn memory_catalog(&self) -> Result<Arc<crate::catalog::Catalog>, Error> {
        let mut slot = self
            .memory_catalog
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        if let Some(c) = slot.as_ref() {
            return Ok(c.clone());
        }
        let made = Arc::new(crate::catalog::Catalog::in_memory()?);
        *slot = Some(made.clone());
        Ok(made)
    }

    pub fn is_app_mode(&self) -> bool {
        matches!(self.directory, Directory::Catalog(_))
    }

    /// The database directory and its catalog (app mode only).
    pub fn bases(&self) -> Result<&CatalogDirectory, Error> {
        self.directory.bases()
    }

    /// Runs `f` on a connection of database `id`, opening the database on first use (under the
    /// opening policy of the directory: migrations and the backup before them, or a rejection of a
    /// database that is not current). It uses the connection of the request's lease
    /// (`crate::pool::enter`); without a lease, a read connection if the message only reads,
    /// otherwise the write connection through the database's queue.
    pub fn with_base<T>(
        &self,
        app: &App,
        id: &str,
        f: impl FnOnce(&mut Connection) -> Result<T, Error>,
    ) -> Result<T, Error> {
        self.refuse_upgrading(id)?;
        self.pool.with_conn(id, || self.open(app, id), f)
    }

    /// [`Self::with_base`] for reading only (the check of a token): a read connection unless the
    /// request holds the write one.
    pub fn with_base_read<T>(
        &self,
        app: &App,
        id: &str,
        f: impl FnOnce(&mut Connection) -> Result<T, Error>,
    ) -> Result<T, Error> {
        self.refuse_upgrading(id)?;
        self.pool.with_read(id, || self.open(app, id), f)
    }

    /// [`Self::with_base`] on the write connection (through the queue unless the request holds
    /// it).
    pub fn with_base_write<T>(
        &self,
        app: &App,
        id: &str,
        f: impl FnOnce(&mut Connection) -> Result<T, Error>,
    ) -> Result<T, Error> {
        self.refuse_upgrading(id)?;
        self.pool.with_write(id, || self.open(app, id), f)
    }

    /// 1009 `UPGRADING` for a database that is awaiting its migrations after start or being
    /// upgraded (`crate::upgrade`): the call does not open it on its own thread.
    pub fn refuse_upgrading(&self, id: &str) -> Result<(), Error> {
        if self.upgrades.refuses(id) {
            return Err(crate::upgrade::Upgrades::refusal());
        }
        Ok(())
    }

    /// [`Self::with_base_write`] for the work after start (`crate::upgrade`: the migrations of a
    /// database that awaits them and the re-closing of its months), without the
    /// [`Self::refuse_upgrading`] rejection.
    pub fn with_base_background<T>(
        &self,
        app: &App,
        id: &str,
        f: impl FnOnce(&mut Connection) -> Result<T, Error>,
    ) -> Result<T, Error> {
        self.pool.with_write(id, || self.open(app, id), f)
    }

    /// The pool is shut (the server stops): the work after the start ends.
    pub fn pool_is_shut(&self) -> bool {
        self.pool.is_shut_down()
    }

    /// [`Self::with_base`] on the write connection with the database closed around it: its requests
    /// wait, and every connection is closed afterwards (`infobase.reset` rebuilds the database).
    pub fn with_base_exclusive<T>(
        &self,
        app: &App,
        id: &str,
        f: impl FnOnce(&mut Connection) -> Result<T, Error>,
    ) -> Result<T, Error> {
        self.pool.with_exclusive(id, || self.open(app, id), f)
    }

    /// Remembers the shared handle of these services (once, when the state is built).
    pub fn share(self: &Arc<Self>) {
        // Sharing the same services a second time changes nothing.
        if self.me.set(Arc::downgrade(self)).is_err() {
            tracing::debug!("службам уже дано спільний доступ");
        }
    }

    /// A service write to database `id` (`last_seen_at`, the use of an agent token): written
    /// immediately if the write connection is free, otherwise buffered for a queue job to write
    /// later, through the database's queue once past the staleness bound
    /// (`crate::jobs::ServiceWrites`).
    pub fn service_write(&self, id: &str, write: ServiceWrite) {
        if !self.service_writes.note(id, write) {
            return;
        }
        match self.service_writes.flush_if_free(&self.pool, id) {
            crate::jobs::service_writes::Flush::Written
            | crate::jobs::service_writes::Flush::Empty => {}
            crate::jobs::service_writes::Flush::Skipped
            | crate::jobs::service_writes::Flush::Stale => {
                self.jobs
                    .submit_after(FlushWrites::new(self, id), FLUSH_PAUSE);
            }
        }
    }

    /// Opens database `id` for the pool: while the pool serves it, every write to its file that may
    /// end a token must be in a pool lease (`crate::pool::BasePool::require_scope`,
    /// `crate::auth::life`).
    fn open(&self, app: &App, id: &str) -> Result<Connection, Error> {
        let conn = self.open_file(app, id)?;
        self.pool.require_scope(&conn);
        Ok(conn)
    }

    fn open_file(&self, app: &App, id: &str) -> Result<Connection, Error> {
        match &self.directory {
            // The single database is pinned in the pool and never closed for idleness. The pool
            // closes it only if its file was replaced outside the server (a manual restore), and
            // reopens it from the same path the way start does (including migrations of an older
            // file) rather than rejecting it forever. A missing file is not recreated (`App::open`
            // would make an empty database).
            Directory::Single => match (&self.single_file, id == SINGLE_BASE) {
                (Some(path), true) if path.is_file() => {
                    let conn = app.open(path)?;
                    tracing::info!("файл бази замінено: базу відкрито знову");
                    Ok(conn)
                }
                (Some(path), true) => Err(Error::business(format!(
                    "Файл бази {} зник. Поверніть його на місце (або відновіть з резервної копії) і повторіть дію",
                    path.display()
                ))),
                _ => Err(Error::not_found(
                    "infobase",
                    id,
                    format!("Базу «{id}» не знайдено"),
                )),
            },
            Directory::Catalog(dir) => dir.open_base(app, id),
        }
    }

    /// The name of database `id` for the client.
    pub fn base_name(&self, id: &str) -> String {
        match &self.directory {
            Directory::Catalog(dir) => match dir.entry(id) {
                Ok(e) => e.name,
                // saturate: a database removed meanwhile has no name to report
                Err(_) => String::new(),
            },
            Directory::Single => "База".to_string(),
        }
    }

    /// How the server listens.
    pub fn server(&self) -> ServerInfo {
        self.server
            .read()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }

    /// Changes how the server listens (start-up).
    pub fn update_server(&self, f: impl FnOnce(&mut ServerInfo)) {
        f(&mut self.server.write().unwrap_or_else(|p| p.into_inner()));
    }

    pub fn bug_reports(&self) -> Option<Arc<crate::bug_report::Reporter>> {
        self.bug_reports
            .read()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }

    pub fn set_bug_reports(&self, reporter: Arc<crate::bug_report::Reporter>) {
        *self.bug_reports.write().unwrap_or_else(|p| p.into_inner()) = Some(reporter);
    }

    /// This server's new version check; `None` if the build has none.
    pub fn updates(&self) -> Option<Arc<crate::update_check::Updates>> {
        self.updates
            .read()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }

    pub fn set_updates(&self, updates: Arc<crate::update_check::Updates>) {
        *self.updates.write().unwrap_or_else(|p| p.into_inner()) = Some(updates);
    }

    /// The methods of the composition's extensions (`crate::extension`).
    pub fn extension_methods(&self) -> &[&'static crate::usecases::Method] {
        // saturate: before the start sets them the server has no methods of extensions
        self.extension_methods.get().map_or(&[], Vec::as_slice)
    }

    /// Sets the methods of the composition's extensions; once, before the first request.
    pub fn set_extension_methods(&self, methods: Vec<&'static crate::usecases::Method>) {
        if self.extension_methods.set(methods).is_err() {
            tracing::warn!("методи розширень сервера вже задано");
        }
    }

    /// The extensions started on this server (`crate::extension`), in the order of the
    /// composition.
    pub fn extensions(&self) -> &[crate::extension::Started] {
        // saturate: before the start sets them the server has no started extensions
        self.extensions.get().map_or(&[], Vec::as_slice)
    }

    /// The extensions started on this server; once, before the first request.
    pub fn set_extensions(&self, started: Vec<crate::extension::Started>) {
        if self.extensions.set(started).is_err() {
            tracing::warn!("розширення сервера вже запущено");
        }
    }

    /// The started extension whose hooks are a `T`, through which an extension's use cases read
    /// their own state; `None` if it is not started on this server.
    pub fn extension<T: std::any::Any>(&self) -> Option<&T> {
        self.extensions()
            .iter()
            .find_map(|e| e.hooks.as_any().downcast_ref::<T>())
    }
}

/// `d` in whole milliseconds (the clock of key rereading).
fn millis(d: std::time::Duration) -> u64 {
    // saturate: past `u64` milliseconds (584 million years of process time) the time stays at the
    // maximum
    u64::try_from(d.as_millis()).unwrap_or(u64::MAX)
}

/// The server ends with its services: every database is closed (with a checkpoint) before the drop
/// returns, even if the sweeper or a daily copy still holds the pool for a moment. The files are
/// then free for whoever comes next (a test reading them, a command copying them, another server on
/// the same directory).
impl Drop for Services {
    fn drop(&mut self) {
        // No more jobs start; the pool closes the databases (a running step of a long job finishes,
        // and its next one finds the pool shut), then we wait for the workers.
        self.jobs.halt();
        self.pool.shutdown();
        self.jobs.join();
    }
}

impl Services {
    /// The server as a service job holds it ([`crate::jobs::Server`]), for a use case that queues
    /// the steps of a database task (`infobase.demo.extend`). `None` before the services are shared
    /// or the application is attached (a tool that drives the steps itself).
    pub fn job_server(&self) -> Option<crate::jobs::Server> {
        let me = self.me.get()?.upgrade()?;
        let app = self.pool.attached_app()?;
        Some(crate::jobs::Server::new(app, &me))
    }
}

/// The pause before a buffered service write is tried again.
const FLUSH_PAUSE: std::time::Duration = std::time::Duration::from_secs(1);

/// The job that writes a database's buffered service writes ([`Services::service_write`]): «if
/// free» every second, and through the database's queue once past the staleness bound.
struct FlushWrites {
    services: std::sync::Weak<Services>,
    id: String,
}

impl FlushWrites {
    fn new(services: &Services, id: &str) -> FlushWrites {
        FlushWrites {
            // saturate: before the services are set up a flush of writes has no services to flush
            services: services.me.get().cloned().unwrap_or_default(),
            id: id.to_string(),
        }
    }
}

impl ServiceJob for FlushWrites {
    fn kind(&self) -> JobKind {
        JobKind::FlushServiceWrites
    }
    fn base(&self) -> Option<String> {
        Some(self.id.clone())
    }
    fn run(&mut self, _env: &JobEnv<'_>) -> Progress {
        use crate::jobs::service_writes::Flush;
        let Some(sv) = self.services.upgrade() else {
            return Progress::Done;
        };
        let flushed = match sv.service_writes.flush_if_free(&sv.pool, &self.id) {
            Flush::Stale => sv.service_writes.flush_by_lease(&sv.pool, &self.id),
            done @ (Flush::Empty | Flush::Written | Flush::Skipped) => Ok(done),
        };
        match flushed {
            Ok(Flush::Skipped) => Progress::Again(FLUSH_PAUSE),
            Ok(Flush::Empty | Flush::Written | Flush::Stale) => Progress::Done,
            Err(e) => {
                tracing::warn!(base = %self.id, "службові записи не виконано: {e}");
                Progress::Again(FLUSH_PAUSE)
            }
        }
    }
}
