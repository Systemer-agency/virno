//! `Directory`: where the databases of the server are.
//!
//! * [`Directory::Single`]: `ledgerd serve --db`, the single database `local`, kept open by the
//!   pool; no catalog and no server actions.
//! * [`Directory::Catalog`]: a data directory with its catalog ([`CatalogDirectory`] over
//!   `crate::catalog`): `ledgerd app`, `ledgerd serve --data-dir` and their tests. The SaaS will
//!   later put its own directory behind the same calls.
//!
//! The registry is not kept in memory: every read reads the catalog table `pri_server_bases`, and
//! every change reads it, changes it and writes what changed in one transaction under the catalog's
//! write lock. So the processes of one data directory never lose each other's changes (otherwise a
//! database just created by one would vanish when another wrote `lastOpenedAt` of a login). The
//! lock is a leaf: no code takes the mutex of a database while holding it, and nothing long
//! (seeding a demo database, copying a file) runs under it.
//!
//! **The identity of a database is stored in the database**: its id, name and template are written
//! into its `sys_core_base_meta` when it is created, renamed, copied, reset or restored, and
//! checked at every opening ([`CatalogDirectory::open_base`]). A database of an older version, or
//! one whose catalog was built from its file, gets them then. A database that reports another id (a
//! directory copied by hand) gets the id from the catalog and a new generation.
//!
//! The user's databases are opened with `synchronous=FULL`: every committed RPC call is on disk
//! before the response is sent.
//!
//! **Opening policy** ([`OpenPolicy`]). `MigrateOnOpen` (the default, every profile) brings an
//! older database up to this build when it is opened: under the database's write lock
//! (`BEGIN EXCLUSIVE`) it checks again whether the database is current, makes the `before-upgrade`
//! copy (on a second connection: a read, which the lock lets through in WAL) and applies the
//! migrations and the seeders. So two simultaneous openings (two processes) upgrade and copy once.
//! `RequireCurrent` (`ledgerd serve --data-dir --migrations external`) never changes a database:
//! one that is not current (a migration or a seeder of this build not applied) gets 1009
//! `UPGRADING` until `ledgerd migrate` ([`migrate`]) upgrades it.
//!
//! **Daily copy**: a job of the process queue, spread over the day (`crate::jobs::maintenance`),
//! not the first call of a day; the clock of the copies is here ([`CatalogDirectory::now`]).

use std::collections::HashSet;
use std::path::Path;
use std::sync::{Arc, Mutex, RwLock};

use chrono::NaiveDateTime;
use engine::error::BusyKind;
use engine::{App, Error};
use rusqlite::Connection;

use crate::backups::{self, Reason};
use crate::catalog::Catalog;
use crate::paths::Layout;
use crate::pool::close;
use crate::registry::{BaseEntry, Registry, now_rfc3339};

/// Where the databases are.
pub enum Directory {
    /// `ledgerd serve --db`: one database, `local` in tokens.
    Single,
    /// The catalog of a data directory.
    Catalog(CatalogDirectory),
}

impl Directory {
    /// The database directory, or the error of a server without one.
    pub fn bases(&self) -> Result<&CatalogDirectory, Error> {
        match self {
            Directory::Catalog(c) => Ok(c),
            Directory::Single => Err(Error::business("Реєстр баз доступний лише в режимі app")),
        }
    }
}

/// What to do with a database of an older build when it is opened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenPolicy {
    /// Apply the migrations and the seeders of this build on opening; `backup`: first copy the
    /// database (`before-upgrade-<version>`).
    MigrateOnOpen { backup: bool },
    /// Open only a current database; an older one gets 1009 `UPGRADING` (`--migrations external`:
    /// `ledgerd migrate` upgrades the databases).
    RequireCurrent,
}

impl Default for OpenPolicy {
    fn default() -> Self {
        OpenPolicy::MigrateOnOpen { backup: true }
    }
}

impl OpenPolicy {
    /// `--migrations on-open|external`.
    pub fn parse(text: &str) -> Option<OpenPolicy> {
        match text.trim().to_ascii_lowercase().as_str() {
            "on-open" => Some(OpenPolicy::default()),
            "external" => Some(OpenPolicy::RequireCurrent),
            _ => None,
        }
    }
}

type Clock = Arc<dyn Fn() -> NaiveDateTime + Send + Sync>;

/// The databases of a data directory and its catalog.
pub struct CatalogDirectory {
    layout: Layout,
    catalog: Arc<Catalog>,
    /// Migration ids of this build, in order (taken from a freshly initialized database).
    known: Vec<String>,
    policy: Mutex<OpenPolicy>,
    clock: RwLock<Clock>,
}

impl CatalogDirectory {
    /// Opens the catalog of a data directory (`Catalog::open` creates the directories and the
    /// catalog, moves the `bases.json` of an older version into it, and builds it from the database
    /// files when there is none); the maintenance removes trash older than 30 days (`crate::jobs`).
    /// The migrations the build knows are read once from an initialized in-memory database, which
    /// is then closed: calls without a database need none (`engine::artifacts`).
    pub fn load(app: &App, layout: Layout) -> Result<CatalogDirectory, Error> {
        layout
            .create()
            .map_err(|e| io_error("створення теки даних", &e))?;
        let catalog = Arc::new(Catalog::open(&layout)?);
        let known = store::applied_migrations(&app.open_in_memory()?)?;
        Ok(CatalogDirectory {
            layout,
            catalog,
            known,
            policy: Mutex::new(OpenPolicy::default()),
            clock: RwLock::new(Arc::new(|| crate::clock::local_now().naive_local())),
        })
    }

    pub fn layout(&self) -> &Layout {
        &self.layout
    }

    /// The catalog of the data directory.
    pub fn catalog(&self) -> &Arc<Catalog> {
        &self.catalog
    }

    /// The registry as it currently is in the catalog.
    pub fn registry(&self) -> Result<Registry, Error> {
        self.catalog.registry()
    }

    /// Runs `f` on the registry under the write lock of the catalog without saving anything, for a
    /// decision that must not race with a change (an id reserved by its directory, a name check).
    pub fn with_registry<T>(
        &self,
        f: impl FnOnce(&Registry) -> Result<T, Error>,
    ) -> Result<T, Error> {
        self.catalog.with_registry(f)
    }

    /// Loads the registry, changes it with `f` and writes what changed, in one catalog transaction;
    /// nothing is saved when `f` fails.
    pub fn update<T>(&self, f: impl FnOnce(&mut Registry) -> Result<T, Error>) -> Result<T, Error> {
        self.catalog.update_registry(f)
    }

    /// [`Self::update`] that also writes `event` into the server journal in the same transaction:
    /// the registry change and the journal row are saved together or not at all.
    pub fn update_recording<T>(
        &self,
        event: &crate::catalog::journal::Event,
        f: impl FnOnce(&mut Registry) -> Result<T, Error>,
    ) -> Result<T, Error> {
        self.catalog.write(|conn| {
            let before = crate::catalog::bases::load(conn)?;
            let mut after = before.clone();
            let out = f(&mut after)?;
            crate::catalog::bases::save_changes(conn, &before, &after)?;
            crate::catalog::journal::record(conn, event)?;
            Ok(out)
        })
    }

    /// Writes an event into the journal of the server (`crate::catalog::journal`).
    pub fn record(&self, event: &crate::catalog::journal::Event) {
        self.catalog.record(event);
    }

    /// The registry entry of database `id` (1004 when there is none).
    pub fn entry(&self, id: &str) -> Result<BaseEntry, Error> {
        self.catalog.base(id)?.ok_or_else(|| Error::NotFound {
            entity: "infobase".into(),
            id: id.into(),
            message: format!("Базу «{id}» не знайдено в реєстрі баз"),
        })
    }

    /// Records a login to database `id` (or its creation): `lastOpenedAt` of `infobase.list`.
    pub fn touch_opened(&self, id: &str) {
        if let Err(e) = self.catalog.touch_opened(id, &now_rfc3339()) {
            tracing::warn!(base = id, "час відкриття бази не записано: {e}");
        }
    }

    /// The opening policy of this directory.
    pub fn policy(&self) -> OpenPolicy {
        *self.policy.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Changes the opening policy (start-up: `--migrations`).
    pub fn set_policy(&self, policy: OpenPolicy) {
        *self.policy.lock().unwrap_or_else(|p| p.into_inner()) = policy;
    }

    /// Opens an existing database according to the opening policy. It rejects a database of a newer
    /// program version or of an old format; [`OpenPolicy::MigrateOnOpen`] brings an older one up to
    /// this build ([`open_upgraded`]), and [`OpenPolicy::RequireCurrent`] rejects it with 1009
    /// `UPGRADING` until `ledgerd migrate` upgrades it. Writes the identity of the database into it
    /// if it is not there yet ([`sync_identity`]) and records the schema version in the catalog.
    pub fn open_base(&self, app: &App, id: &str) -> Result<Connection, Error> {
        let entry = self.entry(id)?;
        let conn = self.open_file(app, &entry, &self.layout.resolve(&entry.file))?;
        let last = store::applied_migrations(&conn)?.pop();
        if last != entry.schema_version {
            let r = self.update(|r| {
                if let Some(e) = r.get_mut(id) {
                    e.schema_version.clone_from(&last);
                }
                Ok(())
            });
            if let Err(e) = r {
                tracing::warn!(base = id, "версію схеми бази не записано в каталог: {e}");
            }
        }
        self.mark_reclosing(app, id, &entry, &conn);
        tracing::info!(base = id, "базу відкрито");
        Ok(conn)
    }

    /// [`Self::open_base`] of the file `path`, which the catalog does not know yet: a copy being
    /// prepared to become the file of the database `entry` (`infobase.restore`).
    pub(crate) fn open_file(
        &self,
        app: &App,
        entry: &BaseEntry,
        path: &Path,
    ) -> Result<Connection, Error> {
        let mut conn = match self.policy() {
            OpenPolicy::MigrateOnOpen { backup } => {
                let backup = backup.then_some((&self.layout, entry.id.as_str()));
                open_upgraded(app, path, &entry.name, backup)?.0
            }
            OpenPolicy::RequireCurrent => open_current(app, path, &entry.name)?,
        };
        if let Err(e) = sync_identity(&mut conn, entry) {
            close(conn);
            return Err(e);
        }
        Ok(conn)
    }

    /// When a program upgrade has made the closed months of a demo database with volume «потребує
    /// перезакриття», marks the database «не дозаповнено» in the database list (a release corrected
    /// a past value of a norm they used: the built-in consumer price index read by the payroll
    /// indexation, or changed the steps of the closing). «Дозаповнити демо-дані» then closes those
    /// months again (`demo.extend`, `engine::demo::RECLOSING`) and goes on to yesterday; otherwise
    /// the next month of such a database could not be closed. This reads a few rows per closed
    /// month; a database without a volume seeding, or one already not complete, is not read.
    fn mark_reclosing(&self, app: &App, id: &str, entry: &BaseEntry, conn: &Connection) {
        if !entry.seeding.as_ref().is_some_and(|s| s.complete) {
            return;
        }
        match engine::closing::any_month_changed_by_the_program(&engine::ReadCtx::new(app, conn)) {
            Ok(false) => {}
            Ok(true) => {
                let r = self.update(|r| {
                    if let Some(s) = r.get_mut(id).and_then(|e| e.seeding.as_mut()) {
                        s.complete = false;
                    }
                    Ok(())
                });
                match r {
                    Ok(()) => tracing::info!(
                        base = id,
                        "закриті місяці демо-бази потребують перезакриття після оновлення: «Дозаповнити демо-дані» перезакриє їх"
                    ),
                    Err(e) => {
                        tracing::warn!(
                            base = id,
                            "стан заповнення бази не записано в каталог: {e}"
                        );
                    }
                }
            }
            Err(e) => tracing::warn!(base = id, "закриті місяці демо-бази не перевірено: {e}"),
        }
    }

    /// Whether database `id` is of an older build of the same format (migrations or seeders of this
    /// build are not applied). It looks into the file on a separate connection, milliseconds per
    /// database, and writes nothing (`crate::upgrade`, before the server answers). A database that
    /// cannot be read, or is of another format epoch or of a newer build, gives `false`: opening it
    /// rejects it with the reason.
    pub fn needs_upgrade(&self, app: &App, id: &str) -> bool {
        let Ok(entry) = self.entry(id) else {
            return false;
        };
        let path = self.layout.resolve(&entry.file);
        if !path.is_file() {
            return false;
        }
        let Ok(conn) = store::open_with(&path, store::OpenOptions::durable()) else {
            return false;
        };
        let current = app.is_current(&conn);
        // No checkpoint: this connection wrote nothing.
        drop(conn);
        matches!(current, Ok(false))
    }

    /// A connection to the file of database `id` while the pool keeps it closed (restore, delete),
    /// **without** migrating it: a database about to be replaced or deleted is not upgraded (and
    /// backed up before the upgrade) for that. The flag is `true` if the database is of this
    /// version and the connection is prepared for the engine (its journal can be written); `false`
    /// means an older (or newer) database, where only plain SQL on its tables works.
    pub fn open_closed(&self, app: &App, id: &str) -> Result<(Connection, bool), Error> {
        let entry = self.entry(id)?;
        let mut conn = store::open_with(
            self.layout.resolve(&entry.file),
            store::OpenOptions::durable(),
        )?;
        let applied = store::applied_migrations(&conn)?;
        let applied: HashSet<&str> = applied.iter().map(String::as_str).collect();
        let known: HashSet<&str> = self.known.iter().map(String::as_str).collect();
        let current = applied == known && store::check_format(&conn).is_ok();
        if current {
            app.prepare_connection(&mut conn)?;
        }
        Ok((conn, current))
    }

    /// Creates and initializes the database file of a new database `id` (not yet registered).
    pub fn create_file(&self, app: &App, id: &str) -> Result<Connection, Error> {
        let dir = self.layout.base_dir(id);
        std::fs::create_dir_all(&dir).map_err(|e| io_error("створення теки бази", &e))?;
        let mut conn = store::open_with(self.layout.base_file(id), store::OpenOptions::durable())?;
        app.prepare_connection(&mut conn)?;
        app.init(&mut conn)?;
        Ok(conn)
    }

    /// The last applied migration of a connection.
    pub fn schema_version(conn: &Connection) -> Option<String> {
        store::applied_migrations(conn).ok()?.pop()
    }

    /// The clock of the copies (local time of the machine, as in the names of the copies).
    pub fn now(&self) -> NaiveDateTime {
        (self.clock.read().unwrap_or_else(|p| p.into_inner()))()
    }

    /// Replaces the clock of the copies (for tests of a database open for more than a day).
    pub fn set_clock(&self, clock: impl Fn() -> NaiveDateTime + Send + Sync + 'static) {
        *self.clock.write().unwrap_or_else(|p| p.into_inner()) = Arc::new(clock);
    }

    /// Size of the database file and its WAL.
    pub fn size_bytes(&self, entry: &BaseEntry) -> u64 {
        backups::base_size(&self.layout.resolve(&entry.file))
    }

    /// The file of database `id` (1004 when there is none).
    pub fn file_of(&self, id: &str) -> Result<std::path::PathBuf, Error> {
        Ok(self.layout.resolve(&self.entry(id)?.file))
    }
}

/// Writes the identity of `entry` into the database (`sys_core_base_meta`) when the database says
/// otherwise: a database of an older version, or one whose catalog was built from its file, gets
/// its id, name and template at its first opening. A database that held another id is a copy of
/// another database (a directory copied by hand): it also gets a new generation, so the clients of
/// the other one start over. Called on a database that the opening has brought up to this build (it
/// has `sys_core_base_meta`).
pub fn sync_identity(conn: &mut Connection, entry: &BaseEntry) -> Result<(), Error> {
    use engine::platform::base_meta;
    let stored = base_meta::stored_identity(conn)?;
    let same = stored.id.as_deref() == Some(entry.id.as_str())
        && stored.name.as_deref() == Some(entry.name.as_str())
        && stored.template.as_deref() == Some(entry.template.as_str());
    if same {
        return Ok(());
    }
    store::with_immediate(conn, |conn| {
        base_meta::set_identity(
            conn,
            &base_meta::Identity {
                id: &entry.id,
                name: &entry.name,
                template: &entry.template,
            },
        )?;
        if stored.id.as_deref().is_some_and(|other| other != entry.id) {
            let generation = base_meta::renew_generation(conn)?;
            tracing::info!(base = %entry.id, %generation, "база мала інший ідентифікатор: нове покоління");
        }
        Ok::<_, Error>(())
    })
}
/// What [`open_upgraded`] did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Upgrade {
    /// The database was already current.
    Current,
    /// The migrations and seeders of this build were applied; the copy made before, if any.
    Upgraded { backup: Option<String> },
}

/// Opens a database file and rejects one of a newer program version or of an old format, with an
/// explanation for the user (`name` is the database name).
fn open_checked(app: &App, path: &Path, name: &str) -> Result<Connection, Error> {
    if !path.is_file() {
        return Err(Error::business(format!(
            "Файл бази «{name}» не знайдено ({}). Відновіть базу з резервної копії або видаліть її зі списку",
            // saturate: a path without a file name shows an empty name in the message
            path.file_name().unwrap_or_default().to_string_lossy()
        )));
    }
    let mut conn = store::open_with(path, store::OpenOptions::durable())?;
    // Check the epoch first: a database of an older epoch has migrations this build does not know,
    // and it is told «створіть нову базу», not «створено новішою версією»; a database of a newer
    // epoch is rejected by its epoch regardless of its migrations.
    if let Err(e @ (store::Error::OldFormat { .. } | store::Error::NewerFormat { .. })) =
        store::check_format(&conn)
    {
        close(conn);
        return Err(Error::business(format!("«{name}»: {e}")));
    }
    // The migrations this build does not know, apart from those of an over-ledger module it lacks,
    // which the database keeps (`engine::platform::modules_seen`): a newer schema.
    let unknown = engine::platform::modules_seen::opening(&conn, app)?.newer;
    if !unknown.is_empty() {
        close(conn);
        return Err(Error::business(format!(
            "Базу «{name}» створено новішою версією програми (невідомі зміни схеми: {}). Відкрийте її новішою версією chekchek або відновіть резервну копію",
            unknown.join(", ")
        )));
    }
    if let Err(e) = app.prepare_connection(&mut conn) {
        close(conn);
        return Err(e);
    }
    Ok(conn)
}

/// Adds the database name to a rejection found by [`App::is_current`] (1006: brought up to date by
/// a newer release, or made by an earlier test build of this epoch, `App::schema_drift`), as the
/// rejections of [`open_checked`] do; any other error is returned unchanged.
fn named(name: &str, e: Error) -> Error {
    if let Error::Business(m) = &e {
        return Error::business(format!("«{name}»: {m}"));
    }
    e
}

/// Opens a database and brings it up to this build. When it is not current, it takes the database's
/// write lock (`BEGIN EXCLUSIVE`), checks again under the lock, makes the `before-upgrade` copy on
/// a second connection (`backup`: the layout and the id of the database; an empty new database is
/// never copied), then applies the migrations and the seeders. A lock not taken within
/// `busy_timeout` (another process is upgrading the database) gives 1009 `UPGRADING`; any other
/// failure leaves the database as it was.
pub fn open_upgraded(
    app: &App,
    path: &Path,
    name: &str,
    backup: Option<(&Layout, &str)>,
) -> Result<(Connection, Upgrade), Error> {
    let mut conn = open_checked(app, path, name)?;
    let current = match app.is_current(&conn) {
        Ok(c) => c,
        Err(e) => {
            close(conn);
            return Err(named(name, e));
        }
    };
    if current {
        if let Err(e) = app.init(&mut conn) {
            close(conn);
            return Err(named(name, e));
        }
        return Ok((conn, Upgrade::Current));
    }
    // `Ok(Err(_))`: the copy failed and the database is left as it was (the empty transaction
    // commits)
    let upgraded = store::with_exclusive(
        &mut conn,
        |conn| -> Result<Result<Upgrade, Error>, Error> {
            // Another connection or process may have upgraded it while this one waited.
            if app.is_current(conn)? {
                app.init(conn)?;
                return Ok(Ok(Upgrade::Current));
            }
            let mut made = None;
            if let Some((layout, id)) = backup
                && !store::applied_migrations(conn)?.is_empty()
            {
                // The copy before the upgrade holds the state that this lock keeps unchanged (in
                // WAL the lock does not block a read on another connection). It is made on a
                // separate copy connection (the profile `Copy`), with the free space check.
                let copy = backups::create(
                    path,
                    layout,
                    id,
                    &Reason::BeforeUpgrade(env!("CARGO_PKG_VERSION").into()),
                );
                match copy {
                    Ok(file) => made = Some(file),
                    Err(e) => {
                        return Ok(Err(Error::business(format!(
                            "Перед оновленням схеми бази «{name}» не вдалося створити резервну копію ({e}); базу не відкрито"
                        ))));
                    }
                }
            }
            app.init(conn)?;
            Ok(Ok(Upgrade::Upgraded { backup: made }))
        },
    );
    match upgraded {
        Ok(Ok(u)) => Ok((conn, u)),
        Ok(Err(copy_failed)) => {
            close(conn);
            Err(copy_failed)
        }
        Err(e) => {
            close(conn);
            #[expect(
                clippy::wildcard_enum_match_arm,
                reason = "a busy base is repeated by the client; every other failure of the upgrade, of a kind added later too, is the same refusal to open"
            )]
            let refusal = match e.while_upgrading() {
                // Another process is upgrading the database: the client repeats the call.
                busy @ Error::Busy { .. } => busy,
                e => Error::business(format!(
                    "Базу «{name}» не вдалося оновити до схеми цієї версії ({e}). База лишилася без змін; відкрийте її версією, якою її створено, або відновіть резервну копію"
                )),
            };
            Err(refusal)
        }
    }
}

/// Opens a database only when it is current ([`OpenPolicy::RequireCurrent`]), with every migration
/// and every seeder of this build applied. Otherwise returns 1009 `UPGRADING` and changes nothing.
fn open_current(app: &App, path: &Path, name: &str) -> Result<Connection, Error> {
    let mut conn = open_checked(app, path, name)?;
    let opened = match app.is_current(&conn) {
        Ok(true) => app.init(&mut conn).map_err(|e| named(name, e)),
        Ok(false) => {
            tracing::info!(
                base = name,
                "база не поточна для цієї версії; оновлює її ledgerd migrate (--migrations external)"
            );
            Err(Error::busy(BusyKind::Upgrading))
        }
        Err(e) => Err(named(name, e)),
    };
    match opened {
        Ok(_) => Ok(conn),
        Err(e) => {
            close(conn);
            Err(e)
        }
    }
}

/// Which databases `ledgerd migrate` upgrades.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MigrateWhich {
    All,
    One(String),
}

/// One line of the `ledgerd migrate` result.
#[derive(Debug)]
pub struct Migrated {
    pub id: String,
    pub name: String,
    pub outcome: Result<Upgrade, Error>,
}

/// `ledgerd migrate`: brings databases of a data directory up to this build (the migrations and the
/// seeders, after the `before-upgrade` copy, [`open_upgraded`]). It is safe while a server works on
/// the directory: the upgrade of a database takes its write lock, and the server opens the database
/// once it is current. The catalog is not written (the server records the schema version when it
/// opens the database); an unknown id is an error.
pub fn migrate(app: &App, layout: &Layout, which: &MigrateWhich) -> Result<Vec<Migrated>, Error> {
    let registry = Catalog::open(layout)?.registry()?;
    let entries: Vec<BaseEntry> = match which {
        MigrateWhich::All => registry.bases.clone(),
        MigrateWhich::One(id) => vec![registry.get(id).cloned().ok_or_else(|| {
            Error::not_found(
                "infobase",
                id,
                format!("Базу «{id}» не знайдено в реєстрі баз (див. ledgerd bases list)"),
            )
        })?],
    };
    Ok(entries
        .into_iter()
        .map(|e| {
            let path = layout.resolve(&e.file);
            let outcome =
                open_upgraded(app, &path, &e.name, Some((layout, &e.id))).map(|(conn, upgrade)| {
                    close(conn);
                    upgrade
                });
            Migrated {
                id: e.id,
                name: e.name,
                outcome,
            }
        })
        .collect())
}

/// An exclusive file lock between processes (`File::lock`: `flock` on Unix, `LockFileEx` on
/// Windows), released when dropped. The lock file itself holds nothing.
pub struct FileLock {
    file: Option<std::fs::File>,
}

impl FileLock {
    /// Waits for the lock of `path` (the file is created when missing).
    pub fn acquire(path: &Path) -> std::io::Result<FileLock> {
        let file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path)?;
        match file.lock() {
            Ok(()) => Ok(FileLock { file: Some(file) }),
            Err(e) => {
                // A file system without locks (some network shares): the mutexes of the process
                // still hold, but processes are not kept apart; warn once.
                static TOLD: std::sync::atomic::AtomicBool =
                    std::sync::atomic::AtomicBool::new(false);
                if !TOLD.swap(true, std::sync::atomic::Ordering::Relaxed) {
                    tracing::warn!(
                        "файлове блокування {} недоступне: {e}",
                        // saturate: a path without a file name logs an empty name
                        path.file_name().unwrap_or_default().to_string_lossy()
                    );
                }
                Ok(FileLock { file: None })
            }
        }
    }
}

impl Drop for FileLock {
    fn drop(&mut self) {
        // Closing the file releases the lock too: a failed unlock only waits for the close.
        if let Some(f) = self.file.take()
            && let Err(e) = f.unlock()
        {
            tracing::debug!("файлове блокування не знято до закриття файлу: {e}");
        }
    }
}

/// An I/O failure as an engine error with a Ukrainian explanation.
pub(crate) fn io_error(what: &str, e: &std::io::Error) -> Error {
    Error::internal(format!("{what}: {e}"))
}
