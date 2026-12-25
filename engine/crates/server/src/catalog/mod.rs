//! The catalog: the service database of a data directory. SQLite: `catalog.db` next to `bases/`;
//! PostgreSQL: the database `oblik_catalog` (not yet). Only `server` reads and writes it; the
//! engine and the modules do not know about it.
//!
//! | Table | What | Module |
//! |---|---|---|
//! | `pri_server_bases` | the registry of databases | [`bases`], `crate::directory::CatalogDirectory` |
//! | `pri_server_bug_reports` | the delivery state of the bug report outbox | [`bug_reports`] |
//! | `sys_server_daily_backups` | one daily copy mark per database per day, shared by all processes | [`daily`] |
//! | `pri_server_admins`, `sys_server_auth_failures` | the server administrator password (its hash) and the limit on password attempts | [`admin`], `crate::server_admin` |
//! | `sys_server_journal` | the journal of server actions | [`journal`] |
//! | `sys_server_migrations` | the catalog migrations (`store::migrate_service`) | [`schema`] |
//!
//! **Nothing needed to open a database is here**: the truth about a database is in the database
//! itself (its users, roles, journal and identity, `engine::platform::base_meta::stored_identity`).
//! A data directory that lost everything but its database files gets its catalog back from them
//! ([`rebuild`] at the start, [`adopt`] for copies kept elsewhere).
//!
//! Every change is one short transaction under the write lock of the catalog (`BEGIN IMMEDIATE`):
//! the processes of one data directory never lose each other's changes, and no lock file is needed.
//! Within a process there is **a writer and a reader**: writes go one after another on the write
//! connection, reads on a separate connection in WAL, so a read (a call looking up its database by
//! id: [`bases::load_one`]) never waits behind a write. Neither lock is held while a database is
//! locked or a file is copied. The daily copy of the catalog is a job in the process queue
//! (`crate::jobs::maintenance`).

pub mod admin;
pub mod adopt;
pub mod bases;
pub mod bug_reports;
pub mod daily;
pub mod jobs;
pub mod journal;
mod legacy;
pub mod rebuild;
pub mod schema;
pub mod transfer;

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use engine::Error;
use rusqlite::Connection;

use crate::paths::Layout;
use crate::registry::Registry;

/// The catalog file in a data directory.
pub const CATALOG_FILE: &str = "catalog.db";

/// How long [`Catalog::open_file`] repeats an opening that found the file busy.
pub const OPEN_PATIENCE: std::time::Duration = std::time::Duration::from_secs(10);

/// Whether an error of opening the catalog is a lock that was not free.
fn is_busy(e: &store::Error) -> bool {
    match e {
        store::Error::Sqlite(e) | store::Error::Migration { source: e, .. } => store::is_busy(e),
        store::Error::DuplicateMigration(_)
        | store::Error::UndeclaredSchemaChange { .. }
        | store::Error::NewerSchema { .. }
        | store::Error::OldFormat { .. }
        | store::Error::NewerFormat { .. }
        | store::Error::NewerRelease { .. }
        | store::Error::EarlierTestBuild
        | store::Error::ForeignCode(_)
        | store::Error::DamagedCatalog(_)
        | store::Error::AlteredSchema
        | store::Error::BackupExists(_)
        | store::Error::Refused(_)
        | store::Error::Io(_) => false,
    }
}

/// The catalog of a data directory.
pub struct Catalog {
    conn: Mutex<Connection>,
    /// The read connection (`query_only`). `None` for a catalog in memory, which reads on the write
    /// connection.
    reader: Option<Mutex<Connection>>,
    path: PathBuf,
}

impl std::fmt::Debug for Catalog {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Catalog")
            .field("path", &self.path)
            .finish_non_exhaustive()
    }
}

impl Catalog {
    /// Opens the catalog of a data directory, creating it if needed. It applies the migrations,
    /// moves in the registry of an older version (`bases.json`) and the delivery state of its
    /// outbox ([`transfer`]), and builds a catalog without databases from the database files next
    /// to it ([`rebuild`]). What was done goes to the log and to the server journal.
    pub fn open(layout: &Layout) -> Result<Catalog, Error> {
        let catalog = Catalog::open_file(&layout.catalog_file())?;
        if let Some(note) = transfer::bases_json(&catalog, layout)? {
            tracing::warn!("{note}");
        }
        if let Some(note) = transfer::bug_reports(&catalog, &layout.bug_reports_dir())? {
            tracing::info!("{note}");
        }
        if let Some(note) = rebuild::from_files(&catalog, layout)? {
            tracing::warn!("{note}");
        }
        Ok(catalog)
    }

    /// The catalog of a data directory when it has one (a service command that must not make
    /// it: `ledgerd bug-report`).
    pub fn open_existing(layout: &Layout) -> Result<Option<Catalog>, Error> {
        let path = layout.catalog_file();
        if !path.is_file() {
            return Ok(None);
        }
        Catalog::open_file(&path).map(Some)
    }

    /// Opens (or creates) a catalog file and applies its migrations. Two processes that create one
    /// new catalog at once (a server and a `ledgerd` command) may find its file mid-way to WAL,
    /// where SQLite answers `SQLITE_BUSY` without waiting. The opening is then repeated for up to
    /// [`OPEN_PATIENCE`].
    pub fn open_file(path: &Path) -> Result<Catalog, Error> {
        let started = std::time::Instant::now();
        loop {
            match Catalog::try_open_file(path) {
                Err(e) if is_busy(&e) && started.elapsed() < OPEN_PATIENCE => {
                    std::thread::sleep(std::time::Duration::from_millis(20));
                }
                Err(store::Error::NewerSchema { unknown }) => {
                    return Err(Error::business(format!(
                        "Службову базу {CATALOG_FILE} створено новішою версією програми (невідомі зміни: {}). Запустіть новішу версію chekchek або перейменуйте {CATALOG_FILE}: програма збере каталог з файлів баз заново",
                        unknown.join(", ")
                    )));
                }
                Err(store::Error::Refused(why)) => return Err(Error::business(why)),
                other => return other.map_err(Error::from),
            }
        }
    }

    /// A catalog in memory with empty tables. It holds the counts of server administrator password
    /// attempts in `ledgerd serve --db`, which has no data directory (`crate::server_admin`).
    pub fn in_memory() -> Result<Catalog, Error> {
        let mut conn = store::open_in_memory()?;
        schema::migrate(&mut conn)?;
        Ok(Catalog {
            conn: Mutex::new(conn),
            reader: None,
            path: PathBuf::new(),
        })
    }

    fn try_open_file(path: &Path) -> Result<Catalog, store::Error> {
        let mut conn = store::open_with(path, store::OpenOptions::durable())?;
        if let Err(e) = schema::migrate(&mut conn) {
            crate::pool::close(conn);
            return Err(e);
        }
        let reader = match store::open_with(path, store::OpenOptions::durable())
            .and_then(|r| store::set_query_only(&r).map(|()| r))
        {
            Ok(r) => r,
            Err(e) => {
                crate::pool::close(conn);
                return Err(e);
            }
        };
        Ok(Catalog {
            conn: Mutex::new(conn),
            reader: Some(Mutex::new(reader)),
            path: path.to_path_buf(),
        })
    }

    /// The catalog file.
    pub fn path(&self) -> &Path {
        &self.path
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Connection> {
        self.conn.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Runs `f` on the read connection of the catalog, outside a transaction: for one read
    /// statement (several reads in one snapshot go through [`Self::with_registry`]).
    pub fn read<T>(&self, f: impl FnOnce(&Connection) -> Result<T, Error>) -> Result<T, Error> {
        match &self.reader {
            Some(r) => f(&r.lock().unwrap_or_else(|p| p.into_inner())),
            None => f(&self.lock()),
        }
    }

    /// Database `id` from the registry (one row), or `None` if there is no such database.
    pub fn base(&self, id: &str) -> Result<Option<crate::registry::BaseEntry>, Error> {
        self.read(|c| bases::load_one(c, id))
    }

    /// Sets `lastOpenedAt` of database `id`: one row in one short transaction.
    pub fn touch_opened(&self, id: &str, at: &str) -> Result<(), Error> {
        self.write(|c| bases::touch_opened(c, id, at))
    }

    /// Runs `f` in one transaction under the write lock of the catalog: committed if it succeeds,
    /// nothing is kept if it fails. Another process waits for the lock (`busy_timeout`).
    pub fn write<T>(
        &self,
        f: impl FnOnce(&mut Connection) -> Result<T, Error>,
    ) -> Result<T, Error> {
        store::with_immediate(&mut self.lock(), f)
    }

    /// The current registry of databases.
    pub fn registry(&self) -> Result<Registry, Error> {
        self.read(bases::load)
    }

    /// Loads the registry, changes it with `f` and writes what changed, in one transaction.
    pub fn update_registry<T>(
        &self,
        f: impl FnOnce(&mut Registry) -> Result<T, Error>,
    ) -> Result<T, Error> {
        self.write(|conn| {
            let before = bases::load(conn)?;
            let mut after = before.clone();
            let out = f(&mut after)?;
            bases::save_changes(conn, &before, &after)?;
            Ok(out)
        })
    }

    /// Runs `f` on the registry under the write lock and writes nothing: for a decision that must
    /// not race with a change (an id reserved by its directory, a name checked).
    pub fn with_registry<T>(
        &self,
        f: impl FnOnce(&Registry) -> Result<T, Error>,
    ) -> Result<T, Error> {
        self.write(|conn| f(&bases::load(conn)?))
    }

    /// Writes an event into the server journal. The action it describes has already happened: if
    /// the journal cannot be written, this is logged and the action stands.
    pub fn record(&self, event: &journal::Event) {
        if let Err(e) = self.write(|conn| journal::record(conn, event)) {
            tracing::warn!(
                action = event.action.code(),
                "журнал серверних дій не записано: {e}"
            );
        }
    }
}

impl Drop for Catalog {
    fn drop(&mut self) {
        // The WAL into the file: a catalog copied with the data directory is one file.
        let conn = self.conn.get_mut().unwrap_or_else(|p| p.into_inner());
        if let Err(e) = store::checkpoint(conn) {
            tracing::debug!("контрольна точка каталогу не зроблена: {e}");
        }
    }
}

/// Drops the triggers and the views of a database file the server did not write itself
/// ([`store::drop_triggers_and_views`]), before the first row is written into it. The guards of the
/// program are set again when the database is opened (`App::init`).
pub fn drop_foreign_code(conn: &mut Connection) -> Result<(), Error> {
    store::drop_triggers_and_views(conn)?;
    Ok(())
}

/// Ends every open session of a database that came from a copy (`ledgerd bases adopt`, a catalog
/// built from the files): a copy with the same id would accept tokens issued before the server was
/// lost. A session is not data of the database: the user logs in again, as after
/// `infobase.restore`. Returns how many ended.
pub fn end_sessions_of_copy(conn: &mut Connection) -> Result<usize, Error> {
    // Through the writer of the sessions; a copy no process serves yet has no memory of its live
    // tokens to clear (`crate::auth::life`).
    let (n, _) =
        crate::auth::life::LiveTokens::default().write(conn, |tx| tx.end_all("BASE_ADOPTED"))?;
    if n > 0 {
        engine::platform::presence::remove_ended(conn)?;
    }
    Ok(n)
}

/// Ends every open session of a database made from another database of this server
/// (`infobase.copy`) and revokes the agent tokens it brought along: a token given to a user or an
/// agent for one database opens only that database and is withdrawn in the copy.
pub(crate) fn end_access_of_copy(
    conn: &mut Connection,
    by: &engine::kernel::Id,
) -> Result<(), Error> {
    crate::auth::life::LiveTokens::default().write(conn, |tx| {
        tx.end_all("BASE_COPIED")?;
        engine::users::revoke_agent_tokens_except(tx.conn(), &std::collections::BTreeSet::new(), by)
            .map(drop)
    })?;
    engine::platform::presence::remove_ended(conn)?;
    Ok(())
}

/// What a database file says about itself, read without changing it: its identity
/// (`engine::platform::base_meta`) and the last applied migration. `None` means the file is not a
/// database of this program (no `sys_core_migrations`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Inspected {
    pub identity: engine::platform::base_meta::StoredIdentity,
    pub schema_version: Option<String>,
}

/// Reads [`Inspected`] of a database file on a read-only connection. A file of the program whose
/// schema catalog is damaged is an error ([`store::check_catalog`]): a copy made by SQLite would
/// lose the damaged rows silently.
pub fn inspect(path: &Path) -> Result<Option<Inspected>, Error> {
    let conn = store::profile::open(
        path,
        store::profile::Profile::Inspect(std::time::Duration::from_secs(5)),
    )?;
    let read = (|| -> Result<Option<Inspected>, Error> {
        let applied = store::applied_migrations(&conn)?;
        let Some(last) = applied.last().cloned() else {
            return Ok(None);
        };
        store::check_catalog(&conn)?;
        let has_meta = store::table_exists(&conn, engine::storage::tables::BASE_META)?;
        let identity = if has_meta {
            engine::platform::base_meta::stored_identity(&conn)?
        } else {
            engine::platform::base_meta::StoredIdentity::default()
        };
        Ok(Some(Inspected {
            identity,
            schema_version: Some(last),
        }))
    })();
    if let Err((_, e)) = conn.close() {
        tracing::debug!("з'єднання читання бази не закрито: {e}");
    }
    read
}
