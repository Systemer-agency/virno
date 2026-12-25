//! SQLite storage layer.
//!
//! * [`open`] / [`open_in_memory`] create a configured [`Connection`]: WAL journal (for file
//!   databases), `foreign_keys=ON`, `synchronous=NORMAL`, a busy timeout, a cache of
//!   [`STATEMENT_CACHE`] prepared statements, and query plans that do not depend on the bound
//!   values (the query planner stability guarantee: a cached statement is not prepared again on
//!   every run with new bindings). [`open_with`] takes [`OpenOptions`]: the desktop mode of
//!   `ledgerd` opens the user's databases with `synchronous=FULL`, so a committed transaction
//!   survives a power loss.
//! * [`Migration`] + [`migrate`]: every crate exposes a list of migrations; the engine passes them
//!   in module registration order. Applied ids are tracked in the `sys_core_migrations` table, so
//!   running the same list again is a no-op. The pending migrations run in one transaction under
//!   the exclusive write lock ([`with_exclusive`]): a second connection or process that opens the
//!   same old database waits, sees them applied and does nothing. [`with_immediate`] takes the
//!   write lock for any other writing transaction.
//! * [`is_busy`] recognizes an SQLite error caused by a held lock (`SQLITE_BUSY` and its extended
//!   codes).
//! * A database with a migration this binary does not know was created by a newer version:
//!   [`migrate`] rejects it with [`Error::NewerSchema`] before touching anything, so an older
//!   binary never writes into a newer schema. [`pending_migrations`] and [`unknown_migrations`] let
//!   a caller back the file up before the first new migration. The only exception is an over-ledger
//!   module that this build lacks but the database has already used ([`migrate_in`] with `kept`;
//!   the owner is read from the migration id, [`migration_owner`]): the database opens, and the
//!   module's tables stay untouched.
//! * [`FORMAT_EPOCH`] is the format of the stored data (codes, enum values). A change that
//!   migrations do not convert raises the epoch: a database of an older epoch is rejected with
//!   [`Error::OldFormat`] before anything is written, and the user creates a new one. What each
//!   epoch changed: enum values in UPPER_SNAKE (epoch 2); API v2 method names in the change journal
//!   (epoch 3); agent users and the actor kind in the journal (epoch 4); explanations of
//!   calculations (epoch 7); codes in module namespaces, the base schema and versioned norms (epoch
//!   8); table names by the convention `<tier>_<owner>_<entity>` (epoch 9). A database of a newer
//!   epoch is likewise rejected, with [`Error::NewerFormat`].
//! * [`backup_into`] writes a consistent copy of a live database with `VACUUM INTO`.
//! * [`perf`]: timing spans and an SQL profile, off unless `OBLIK_PERF=1`.
#![forbid(unsafe_code)]
#![deny(clippy::fn_params_excessive_bools, clippy::struct_excessive_bools)]
#![deny(clippy::float_arithmetic)]
#![cfg_attr(
    test,
    allow(
        clippy::as_conversions,
        clippy::wildcard_enum_match_arm,
        clippy::string_slice,
        clippy::let_underscore_must_use,
        reason = "the `#[cfg(test)]` modules: the rules guard the production code, which \
                  the build without `test` checks; clippy.toml exempts unwrap/expect/panic there"
    )
)]

use std::path::Path;
use std::time::Duration;

pub mod codes;
pub mod keys;
mod legacy;
pub mod perf;
pub mod profile;
pub mod schema;
pub mod table;

pub use profile::{
    is_query_only, lift_query_only, set_cache_size, set_foreign_keys, set_query_only,
    set_synchronous_off,
};

pub use rusqlite;
pub use rusqlite::Connection;

/// Storage errors.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("Помилка бази даних: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("Помилка міграції «{id}»: {source}")]
    Migration {
        id: String,
        #[source]
        source: rusqlite::Error,
    },
    #[error("Дубльований ідентифікатор міграції «{0}»")]
    DuplicateMigration(String),
    /// A migration changed the schema of a table that its [`Touches`] does not name. The migration
    /// framework rejects it: the guards of that table were not removed around its DDL, and the
    /// revision of the build does not record that the table changed.
    #[error(
        "Міграція «{id}» змінила схему таблиць, яких не оголошено в її Touches: {}",
        .tables.join(", ")
    )]
    UndeclaredSchemaChange { id: String, tables: Vec<String> },
    /// The database has migrations this binary does not know: it was created or upgraded by a
    /// newer version of the program.
    #[error(
        "Базу створено новішою версією програми (невідомі зміни схеми: {}). Відкрийте її новішою версією або відновіть резервну копію",
        .unknown.join(", ")
    )]
    NewerSchema { unknown: Vec<String> },
    /// The database keeps its data in the format of an older epoch ([`FORMAT_EPOCH`]): this
    /// version cannot read it, and no migration converts it.
    #[error(
        "Базу створено попередньою версією програми (формат даних {epoch}, ця версія працює з форматом {current}). Створіть нову базу: екран входу → «Керування базами…» → «Створити базу…». Стара база лишається у файлі без змін",
        current = FORMAT_EPOCH
    )]
    OldFormat { epoch: i64 },
    /// The database stores its data in the format of a newer epoch than this build
    /// ([`FORMAT_EPOCH`]): a newer version of the program created it. It is rejected before
    /// anything is written, regardless of its migrations (from epoch 8 on, a build does not rely on
    /// an unknown migration id to stop at a newer database).
    #[error(
        "Базу створено новішою версією програми (формат {epoch}, ця версія працює з форматом {current}). Відкрийте її новішою версією chekchek або відновіть резервну копію. База лишається у файлі без змін",
        current = FORMAT_EPOCH
    )]
    NewerFormat { epoch: i64 },
    /// The database was upgraded by a newer release of the program than this build, so it is
    /// rejected: nothing runs on it (no migration, no seeder, no trigger rewrite). This way an
    /// older build never runs its older revision of the norms over the norms of a newer one. The
    /// way back is the `before-upgrade` copy.
    #[error(
        "Базу оновлено новішою версією програми ({base}, ця версія — {build}). Відкрийте її версією {base} або новішою, або відновіть копію «перед оновленням». База лишається у файлі без змін"
    )]
    NewerRelease { base: String, build: String },
    /// The database is of this format epoch, but its tables differ from those that its applied
    /// migrations create in this build: an earlier test build of the epoch made it, before the
    /// format of the epoch was frozen (there are no migrations within an epoch until the freeze, so
    /// the database is not upgraded). It is rejected before anything is written; the difference
    /// itself goes to the server log, not to the user (`engine::App::schema_drift`).
    #[error(
        "Базу створено попередньою тестовою версією програми, і формат її даних ця версія не відкриває. Дані в базі не змінено. Створіть нову базу (екран входу → «Керування базами…» → «Створити базу…») або відкрийте цю базу версією програми, якою її створено"
    )]
    EarlierTestBuild,
    /// A trigger or a view of a file taken in from outside that could not be dropped
    /// ([`drop_triggers_and_views`]).
    #[error("У файлі бази є сторонній об'єкт «{0}», який не вдалося прибрати: файл не прийнято")]
    ForeignCode(String),
    /// A row of the schema catalog that this program (and SQLite itself) never writes
    /// ([`check_catalog`]): the file is damaged or was changed outside the program.
    #[error(
        "Файл бази пошкоджено або змінено поза програмою: опис її таблиць містить запис «{0}», якого програма не створює. Базу з цього файлу не відкрито. Візьміть іншу резервну копію"
    )]
    DamagedCatalog(String),
    /// A table or an index of a file taken in from outside is not the one this build declares
    /// (`engine::App::init`). What differs goes to the server log, not to the user.
    #[error(
        "Таблиці бази не такі, як їх створює програма: файл пошкоджено або змінено поза програмою. Базу не відкрито, дані в ній не змінено. Візьміть іншу резервну копію"
    )]
    AlteredSchema,
    /// `VACUUM INTO` cannot overwrite an existing file, so the user must give the copy another name
    /// (a user error, 1006 in the engine, not an internal failure).
    #[error("Резервна копія з такою назвою вже є ({0}): змініть назву")]
    BackupExists(String),
    #[error("Помилка введення-виведення: {0}")]
    Io(#[from] std::io::Error),
    /// The owner of the schema of a service database rejects it and gives the user the reason
    /// (`server::catalog::legacy`: the catalog keeps tables that an older program wrote under the
    /// old names alongside its own).
    #[error("{0}")]
    Refused(String),
}

pub type Result<T> = std::result::Result<T, Error>;

/// The epoch of the stored data format, kept in `PRAGMA user_version`.
///
/// * Epoch 2 (0.4.0): enum values are UPPER_SNAKE (`POSTED`, `SALE`).
/// * Epoch 3 (0.5.0, architecture v2): the movement journal with its hash chain
///   (`led_core_journal`) and the monthly totals (`drv_core_gl_totals`, `drv_core_reg_totals`)
///   cover every row of the books from the first one, and the change journal stores the method
///   names of API v2 (`pri_core_audit_operations.method`, e.g. `closing.month.close`).
/// * Epoch 4 (0.8.0): users of the kind `AGENT`, and the actor kind and `requestId` of every
///   operation in the journal (`pri_core_audit_operations.actor_kind`, `request_id`, covered by its
///   hash chain); the function account of an expense written on class 8
///   (`led_core_gl_entries.origin_*`, the cost accounting scheme of the policy); VAT liabilities
///   booked on 641 by the document of the first event, with 643 keeping only the VAT of advances
///   (`engine::vat::liability`), so the 643 / 641 balances of an older database would not follow
///   the new scheme; the codes of the enumeration dimensions `tax_depreciation.operation`,
///   `payroll_taxes.tax` and `finance_debt.part` in `UPPER_SNAKE`; and the dimension `order` of
///   `payroll.planned`.
/// * Epoch 5 (0.10.0): the data seeded once per database (the classifiers of countries (ПК КС) and
///   services (КЗЕП) and the account 89 / 899 of the chart) are not in an older database, so its
///   non-resident cards, the form 9-ЗЕЗ and the class 8 closing through 899 would not work (by
///   design: a new database, no migration).
/// * Epoch 6 (after 0.10.0): the bytes of an attached file live in their own table
///   `pri_core_attachment_contents`, not in a column of `pri_core_attachments` (listing files read
///   every file through the overflow pages of SQLite); a 0.10.0 database has the old schema (by
///   design: a new database, no migration).
/// * Epoch 7: the explanations of calculations are stored with the versions of the documents
///   (`led_core_doc_explanation_sets`, `led_core_doc_explanations`, `led_core_explanation_bodies`,
///   `led_core_gl_entries.explain_subject`): in a database of epoch 7 every version that a
///   calculation rule explains has its set, so a print form reads the stored calculation and has no
///   fallback that computes it again.
/// * Epoch 8 (the namespaces of the modules): the codes of objects, rules, calculators, closing
///   steps and norms live in the namespaces of their modules (`trade.sales_invoice`,
///   `hr.vacation`); one base schema per owner (`<owner>_e8_001`) replaces the chain of migrations,
///   so the builds 0.11.0–0.14.0 reject a database of epoch 8 by its unknown migration ids; the
///   norms of the legislation are versions in `pri_core_norm_versions` (a layer of the program and
///   a layer of the accountant, with the basis and the date of its check) instead of the rows of
///   `reg_params`; the fingerprint of a closed month includes the norms it used; the policy keys of
///   the modules are in their namespaces.
/// * Epoch 9: opened by the table naming convention `<tier>_<owner>_<entity>` (every table, index
///   and trigger renamed, the migrations ledger is `sys_core_migrations`; a database of epoch 8
///   keeps the ledger under the old names ([`LEGACY_LEDGER`]) and is recognized by it). Other
///   changes to the stored form join it until the format of epoch 9 is frozen.
///
/// Databases of epoch 0–8 are rejected (`OldFormat`), and so is a database of a newer epoch
/// (`NewerFormat`): nothing is written to either.
pub const FORMAT_EPOCH: i64 = 9;

/// The format epoch of a database (`0` for a database created before epochs existed).
pub fn format_epoch(conn: &Connection) -> Result<i64> {
    Ok(conn.query_row("PRAGMA user_version", [], |r| r.get(0))?)
}

/// Rejects a database that has data ([`applied_migrations`] is not empty) in the format of an older
/// epoch ([`Error::OldFormat`]), and a database of a newer epoch ([`Error::NewerFormat`]). Only
/// reads. A newer epoch is rejected regardless of its migrations: a later epoch need not bring a
/// new migration id, and without this a build would run its seeders over a database of a newer
/// format.
pub fn check_format(conn: &Connection) -> Result<()> {
    let epoch = format_epoch(conn)?;
    if epoch > FORMAT_EPOCH {
        return Err(Error::NewerFormat { epoch });
    }
    if epoch < FORMAT_EPOCH && !applied_migrations(conn)?.is_empty() {
        return Err(Error::OldFormat { epoch });
    }
    Ok(())
}

/// A schema migration. `id` must be globally unique (prefix it with the crate name, e.g.
/// `"vat_e9_001"`); `sql` may contain several statements.
///
/// **No DDL is written by hand.** The base schema of an owner ([`Migration::base`]) is the DDL of
/// its tables **in the snapshot of the release** ([`schema::Snapshot`]), so a fresh database is the
/// snapshot plus every migration after it, the same path an updated old database takes. A simple
/// change after the release ([`Migration::generated`]) is DDL generated from how the declarations
/// differ from the schema before it ([`schema::changes`]), and its text is kept. A migration
/// written by hand ([`Migration::changing`]) converts data. After them the test «схема =
/// оголошення» compares the database with the declarations. The guard triggers are set by the
/// database opening routine, not by a migration (`engine::platform::storage::guards`). `touches` is
/// what it changes ([`Touches`]): the migration framework removes the guards of those tables around
/// its DDL and, after a change of inputs, clears the verdicts and the marks with a floor, and the
/// framework's test rejects a migration that changed a table it did not name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Migration {
    pub id: &'static str,
    pub sql: &'static str,
    /// Where the migration's DDL comes from; it runs before `sql`.
    pub ddl: Ddl,
    pub touches: Touches,
}

/// Where the DDL of a migration comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ddl {
    /// None: the migration is its `sql`.
    Sql,
    /// The base schema of an owner: the tables `tables` with their indexes, as the release snapshot
    /// `snapshot` (the text of [`schema::Snapshot`]) holds them. A table missing from the snapshot
    /// is not created here: it is newer than the release and comes with a later migration.
    Snapshot {
        snapshot: &'static str,
        tables: &'static [table::Table],
    },
    /// A simple change, generated from how the declarations of the tables of `touches` differ from
    /// the schema before it ([`schema::changes`]). Its text is kept under its id in `file` (the
    /// text of the file at `path`, relative to `ce/`), written once by the test of the schema
    /// (`SCHEMA_UPDATE=1`).
    Generated {
        file: &'static str,
        path: &'static str,
    },
}

/// What a migration changes. It is part of the revision of a build (its text is hashed with the id
/// and the SQL).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Touches {
    /// The base schema of an owner (`<owner>_e9_001`): creates its tables, indexes and guards in a
    /// new database; an existing database never runs it again.
    Base,
    /// DDL and indexes on these tables only (`ALTER`, `CREATE INDEX`, a rebuild of a table): their
    /// generated guards are removed before and set again after, in the same transaction.
    Schema(&'static [table::Table]),
    /// DDL over `schema`, then DML over the rows of the input tables `inputs` (the tiers `pri` and
    /// `led`). Afterwards the verdicts and the change marks are cleared with a floor, so nothing
    /// judged before the migration counts as current.
    Inputs {
        schema: &'static [table::Table],
        inputs: &'static [table::Table],
    },
}

impl Touches {
    /// The tables whose DDL the migration changes (the framework removes their guards around it);
    /// `None` for the base schema of the owner, in a new database.
    pub const fn schema(&self) -> Option<&'static [table::Table]> {
        match self {
            Touches::Base => None,
            Touches::Schema(t) | Touches::Inputs { schema: t, .. } => Some(t),
        }
    }

    /// The input tables whose rows the migration rewrites.
    pub const fn inputs(&self) -> &'static [table::Table] {
        match self {
            Touches::Inputs { inputs, .. } => inputs,
            Touches::Base | Touches::Schema(_) => &[],
        }
    }

    /// The canonical text of the declaration, for the revision of a build.
    pub fn canonical(&self) -> String {
        let names = |t: &[table::Table]| t.iter().map(|t| t.name()).collect::<Vec<_>>().join(",");
        match self {
            Touches::Base => "base".to_string(),
            Touches::Schema(t) => format!("schema[{}]", names(t)),
            Touches::Inputs { schema, inputs } => {
                format!("inputs[{}][{}]", names(schema), names(inputs))
            }
        }
    }
}

impl Migration {
    /// A migration that consists of its `sql` alone ([`Touches::Base`]): the guard against older
    /// versions, the rows of a database, a test probe.
    pub const fn new(id: &'static str, sql: &'static str) -> Self {
        Migration {
            id,
            sql,
            ddl: Ddl::Sql,
            touches: Touches::Base,
        }
    }

    /// A hand-written migration that changes what `touches` names: a data conversion (a rename that
    /// carries the values over, a split of a column), never a simple change, which is
    /// [`Migration::generated`].
    pub const fn changing(id: &'static str, sql: &'static str, touches: Touches) -> Self {
        Migration {
            id,
            sql,
            ddl: Ddl::Sql,
            touches,
        }
    }

    /// The base schema of an owner: the tables `tables` as the release snapshot `snapshot` holds
    /// them ([`Ddl::Snapshot`]), then `sql` (the rows every database needs).
    pub const fn base(
        id: &'static str,
        snapshot: &'static str,
        tables: &'static [table::Table],
        sql: &'static str,
    ) -> Self {
        Migration {
            id,
            sql,
            ddl: Ddl::Snapshot { snapshot, tables },
            touches: Touches::Base,
        }
    }

    /// A simple change of the tables `tables`, generated from their declarations
    /// ([`Ddl::Generated`]): a new table, a column, an index. `file` is the text of the epoch's
    /// file of generated migrations (`include_str!`); `path` is the same file relative to `ce/`.
    pub const fn generated(
        id: &'static str,
        file: &'static str,
        path: &'static str,
        tables: &'static [table::Table],
    ) -> Self {
        assert!(
            !tables.is_empty(),
            "Migration::generated: names the tables it brings to their declarations"
        );
        Migration {
            id,
            sql: "",
            ddl: Ddl::Generated { file, path },
            touches: Touches::Schema(tables),
        }
    }

    /// The migration's DDL: from the snapshot, from the generated text, or none.
    pub fn ddl_text(&self) -> Vec<String> {
        match self.ddl {
            Ddl::Sql => Vec::new(),
            Ddl::Snapshot { snapshot, tables } => {
                let snapshot = schema::Snapshot::parse(snapshot);
                tables
                    .iter()
                    .filter_map(|t| {
                        snapshot
                            .ddl_of(t.name())
                            .map(|ddl| in_declared_order(t, ddl))
                    })
                    .flatten()
                    .collect()
            }
            Ddl::Generated { file, .. } => match schema::generated_text(file, self.id) {
                Some(text) => vec![text.trim_end_matches(';').to_string()],
                None => vec![format!(
                    // sql-text: the id of a migration from the code, in the text of its error (a
                    // quoted literal), not a value of a request
                    "SELECT RAISE(ABORT, 'міграцію {} не згенеровано: SCHEMA_UPDATE=1 cargo test \
                     -p edition-community --test product -- schema::')",
                    self.id
                )],
            },
        }
    }

    /// The SQL the migration runs: its DDL ([`Migration::ddl_text`]), then its own `sql`.
    // sql-text: the SQL of a migration of the code (its generated DDL and its own text)
    pub fn sql_text(&self) -> std::borrow::Cow<'static, str> {
        if matches!(self.ddl, Ddl::Sql) {
            return std::borrow::Cow::Borrowed(self.sql);
        }
        let mut out: Vec<String> = self
            .ddl_text()
            .into_iter()
            .map(|s| format!("{s};"))
            .collect();
        if !self.sql.trim().is_empty() {
            out.push(self.sql.to_string());
        }
        std::borrow::Cow::Owned(out.join("\n"))
    }
}

/// `PRAGMA synchronous` of a file database (WAL journal).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Synchronous {
    /// WAL is synced at checkpoints: a power loss may lose the last transactions, never corrupts
    /// the database. Fast; the default for development databases and tests.
    #[default]
    Normal,
    /// Every commit is synced to disk before it returns, so committed data survives a power loss or
    /// a laptop switched off with the power button. Used for the user's databases.
    Full,
}

/// How [`open_with`] configures a file database.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct OpenOptions {
    pub synchronous: Synchronous,
}

impl OpenOptions {
    /// `synchronous=FULL`: the options of the user's databases.
    pub const fn durable() -> Self {
        OpenOptions {
            synchronous: Synchronous::Full,
        }
    }
}

/// The capacity of a connection's cache of prepared statements.
pub const STATEMENT_CACHE: usize = 512;

/// The size of the memory map of a database file, in bytes (`PRAGMA mmap_size`): 1 GiB. A larger
/// database reads its remaining pages the ordinary way. This is address space, not memory.
pub const MMAP_SIZE: i64 = 1 << 30;

/// Opens (creating if necessary) a database file as the writer with the default options
/// (`synchronous=NORMAL`): [`profile::open`] with [`profile::Profile::Writer`].
pub fn open(path: impl AsRef<Path>) -> Result<Connection> {
    open_with(path, OpenOptions::default())
}

/// Opens (creating if necessary) a database file as the writer with `options`
/// ([`profile::Profile::Writer`]).
pub fn open_with(path: impl AsRef<Path>, options: OpenOptions) -> Result<Connection> {
    profile::open(path, profile::Profile::Writer(options))
}

/// Current `PRAGMA synchronous` of a connection: 0 OFF, 1 NORMAL, 2 FULL, 3 EXTRA.
pub fn synchronous_level(conn: &Connection) -> Result<i64> {
    Ok(conn.query_row("PRAGMA synchronous", [], |r| r.get(0))?)
}

/// Moves the whole WAL into the database file and truncates it (`wal_checkpoint(TRUNCATE)`):
/// called before a connection is closed, so the database is one self-contained file. A no-op
/// for databases that are not in WAL mode.
pub fn checkpoint(conn: &Connection) -> Result<()> {
    // The pragma returns a row (busy, log, checkpointed).
    let _: (i64, i64, i64) = conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| {
        Ok((r.get(0)?, r.get(1)?, r.get(2)?))
    })?;
    Ok(())
}

/// How long a statement waits for a database lock held by another connection.
pub const BUSY_TIMEOUT: Duration = Duration::from_secs(10);

/// How long a `RESTART` or `TRUNCATE` checkpoint waits for the readers to leave the WAL: a
/// checkpoint runs on the write connection, and a writer must not wait behind it.
pub const CHECKPOINT_PATIENCE: Duration = Duration::from_millis(100);

/// How hard a checkpoint of the WAL is ([`wal_checkpoint`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckpointMode {
    /// `PASSIVE`: as much as the readers allow, waiting for nobody.
    Passive,
    /// `RESTART`: the WAL is moved into the file and the next writer starts it from the beginning.
    Restart,
    /// `TRUNCATE`: like `RESTART`, and the WAL file is truncated to zero length.
    Truncate,
}

/// What a checkpoint did: whether it was blocked by a reader or a writer, the frames of the WAL
/// and the frames moved into the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WalCheckpoint {
    pub busy: bool,
    pub log: i64,
    pub moved: i64,
}

/// `PRAGMA wal_checkpoint(<mode>)` on an open database (used to checkpoint a database that has been
/// idle for a while, and after a copy, `server::jobs::maintenance`). `RESTART` and `TRUNCATE` wait
/// for the readers at most [`CHECKPOINT_PATIENCE`] (then return `busy`, with the WAL moved as far
/// as possible), so the write connection is not held any longer.
pub fn wal_checkpoint(conn: &Connection, mode: CheckpointMode) -> Result<WalCheckpoint> {
    let sql = match mode {
        CheckpointMode::Passive => "PRAGMA wal_checkpoint(PASSIVE)",
        CheckpointMode::Restart => "PRAGMA wal_checkpoint(RESTART)",
        CheckpointMode::Truncate => "PRAGMA wal_checkpoint(TRUNCATE)",
    };
    let patient = mode != CheckpointMode::Passive;
    if patient {
        profile::set_busy_timeout(conn, CHECKPOINT_PATIENCE)?;
    }
    let done = conn.query_row(sql, [], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, i64>(1)?,
            r.get::<_, i64>(2)?,
        ))
    });
    if patient {
        profile::set_busy_timeout(conn, BUSY_TIMEOUT)?;
    }
    let (busy, log, moved) = done?;
    Ok(WalCheckpoint {
        busy: busy != 0,
        log,
        moved,
    })
}

/// Writes a consistent copy of the database of `conn` to `target` with `VACUUM INTO` (writers need
/// not stop; the copy is compact and has no WAL). The copy is written next to `target` under a
/// temporary name and renamed when complete, so a failed copy never looks like a backup. `target`
/// must not exist. Must be called outside a transaction.
pub fn backup_into(conn: &Connection, target: &Path) -> Result<()> {
    if target.exists() {
        return Err(Error::BackupExists(target.display().to_string()));
    }
    let mut partial = target.as_os_str().to_owned();
    partial.push(".partial");
    let partial = std::path::PathBuf::from(partial);
    // A partial file left by an earlier failed copy: `VACUUM INTO` cannot overwrite it, so if it
    // cannot be removed, that is the error to report.
    remove_partial(&partial)?;
    let text = partial.to_string_lossy().into_owned();
    if let Err(e) = conn.execute("VACUUM INTO ?1", [&text]) {
        discard_partial(&partial);
        return Err(e.into());
    }
    std::fs::rename(&partial, target).map_err(|e| {
        discard_partial(&partial);
        Error::Io(e)
    })?;
    Ok(())
}

/// Removes the partial file of a backup; there being none is not an error.
fn remove_partial(partial: &Path) -> std::io::Result<()> {
    match std::fs::remove_file(partial) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        Ok(()) | Err(_) => Ok(()),
    }
}

/// Removes the partial file of a failed backup. The error reported is the failure of the copy: a
/// partial file that cannot be removed now never looks like a backup (its name ends with
/// `.partial`), and the next backup removes it or reports why it cannot ([`remove_partial`]).
#[expect(
    clippy::let_underscore_must_use,
    reason = "the error of the copy is the one reported; the next backup handles the file"
)]
fn discard_partial(partial: &Path) {
    let _ = remove_partial(partial);
}

// ---- the dialect of SQLite ------------------------------------------------------------------
//
// Everything that SQLite expresses in its own way (the schema catalog `sqlite_master`, pragmas, the
// id of an inserted row, copying a database with `VACUUM INTO`) lives here, so that the code above
// the storage layer stays in standard SQL and a second dialect (PostgreSQL) adds one implementation
// of these functions (`cargo xtask check-deps sqlite-dialect`).

/// The condition of a row of the schema catalog that is a trigger, or of a kind nobody knows: a
/// query for triggers must not miss one ([`check_catalog`]).
macro_rules! trigger_row {
    () => {
        "coalesce(type NOT IN ('table', 'index', 'view'), 1)"
    };
}

/// The condition of a row of the schema catalog that SQLite does not write ([`PLAIN_CATALOG`]).
macro_rules! strange_row {
    () => {
        "NOT coalesce(
            typeof(name) = 'text' AND typeof(tbl_name) = 'text'
            AND instr(CAST(name AS BLOB), x'00') = 0
            AND instr(CAST(tbl_name AS BLOB), x'00') = 0
            AND (sql IS NULL OR (typeof(sql) = 'text' AND instr(CAST(sql AS BLOB), x'00') = 0))
            AND CASE type
                WHEN 'table' THEN tbl_name = name
                    AND (substr(sql, 1, 13) = 'CREATE TABLE '
                         OR substr(sql, 1, 21) = 'CREATE VIRTUAL TABLE ')
                    AND (lower(substr(name, 1, 7)) <> 'sqlite_'
                         OR name IN ('sqlite_sequence', 'sqlite_stat1', 'sqlite_stat2',
                                     'sqlite_stat3', 'sqlite_stat4'))
                WHEN 'index' THEN
                    tbl_name IN (SELECT t.name FROM sqlite_master t WHERE t.type = 'table')
                    AND CASE WHEN sql IS NULL THEN substr(name, 1, 17) = 'sqlite_autoindex_'
                        ELSE lower(substr(name, 1, 7)) <> 'sqlite_'
                             AND (substr(sql, 1, 13) = 'CREATE INDEX '
                                  OR substr(sql, 1, 20) = 'CREATE UNIQUE INDEX ')
                        END
                WHEN 'trigger' THEN substr(sql, 1, 15) = 'CREATE TRIGGER '
                WHEN 'view' THEN tbl_name = name AND substr(sql, 1, 12) = 'CREATE VIEW '
                ELSE 0
            END, 0)"
    };
}

/// Whether the schema has the declared table (a database of an older version may lack it). It takes
/// a [`table::Table`], never a name as text: a name outside the declarations would silently answer
/// `false`. For the names of an older program, see [`legacy::old_table_exists`].
pub fn table_exists(conn: &Connection, table: table::Table) -> Result<bool> {
    schema_object_exists(conn, "table", table.name())
}

/// Whether the schema has the index `name`.
pub fn index_exists(conn: &Connection, name: &str) -> Result<bool> {
    schema_object_exists(conn, "index", name)
}

/// Whether the schema has the trigger `name`.
pub fn trigger_exists(conn: &Connection, name: &str) -> Result<bool> {
    schema_object_exists(conn, "trigger", name)
}

fn schema_object_exists(conn: &Connection, kind: &str, name: &str) -> Result<bool> {
    Ok(conn
        .prepare_cached("SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = ?1 AND name = ?2)")?
        .query_row([kind, name], |r| r.get(0))?)
}

/// The expression «every row of the schema catalog is one that SQLite writes», for a statement that
/// reads it with something else.
///
/// The rest of the program selects the objects of a schema by the kind, the name and the table
/// written in the catalog. SQLite is more lenient when it loads a schema (the case of the letters,
/// for one), so an edited or damaged row could be in force and yet be missed by such a query. SQL
/// itself never leaves such a row: the kind is one of four words, the text begins as SQLite writes
/// it, the names are plain text, an index names its table as the table names itself, and
/// `sqlite_…` is only what SQLite keeps for itself.
pub const PLAIN_CATALOG: &str = concat!(
    "NOT EXISTS(SELECT 1 FROM sqlite_master WHERE ",
    strange_row!(),
    ")"
);

/// Refuses a database file whose schema catalog has a row that SQLite does not write
/// ([`PLAIN_CATALOG`]). Read-only; it comes before anything else is asked of the schema.
pub fn check_catalog(conn: &Connection) -> Result<()> {
    use rusqlite::OptionalExtension as _;
    // The name may be anything, even bytes that are not a text.
    let strange: Option<Option<Vec<u8>>> = conn
        .prepare_cached(concat!(
            "SELECT CAST(name AS BLOB) FROM sqlite_master WHERE ",
            strange_row!(),
            " LIMIT 1"
        ))?
        .query_row([], |r| r.get(0))
        .optional()?;
    match strange {
        None => Ok(()),
        Some(name) => {
            // saturate: a row without a name is shown with an empty one
            let name = name.unwrap_or_default();
            Err(Error::DamagedCatalog(shown(&String::from_utf8_lossy(
                &name,
            ))))
        }
    }
}

/// A name from a damaged file, fit for a message: short and without control characters.
fn shown(name: &str) -> String {
    name.chars().filter(|c| !c.is_control()).take(60).collect()
}

/// The triggers in the schema, as `(name, table, text)` ordered by name: those of `main`, then
/// those of `temp` (where no trigger is allowed). A trigger always has its text in the catalog
/// (only the automatic indexes have none). A row of an unknown kind counts as a trigger.
pub fn triggers(conn: &Connection) -> rusqlite::Result<Vec<(String, String, String)>> {
    let mut out = Vec::new();
    for sql in [
        concat!(
            "SELECT name, tbl_name, sql FROM sqlite_master WHERE ",
            trigger_row!(),
            " ORDER BY name"
        ),
        concat!(
            "SELECT name, tbl_name, sql FROM sqlite_temp_master WHERE ",
            trigger_row!(),
            " ORDER BY name"
        ),
    ] {
        let mut stmt = conn.prepare(sql)?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        for row in rows {
            out.push(row?);
        }
    }
    Ok(out)
}

/// The expression «the schema of the database file has a trigger», for a statement that reads it
/// with something else.
pub const HAS_TRIGGERS: &str = concat!(
    "EXISTS(SELECT 1 FROM sqlite_master WHERE ",
    trigger_row!(),
    ")"
);

/// Whether the schema of the database file has any trigger ([`HAS_TRIGGERS`]).
pub fn has_triggers(conn: &Connection) -> rusqlite::Result<bool> {
    // sql-text: a const of this module
    conn.prepare_cached(&format!("SELECT {HAS_TRIGGERS}"))?
        .query_row([], |r| r.get(0))
}

/// Drops the trigger `name` if the schema has it. The name comes from the schema catalog
/// ([`triggers`]) or from the declarations in the code and is quoted the SQL way (a `"` doubled).
pub fn drop_trigger(conn: &Connection, name: &str) -> rusqlite::Result<()> {
    conn.execute_batch(&format!(
        // sql-text: a trigger name from the schema catalog or the declarations, quoted with a
        // doubled «"»
        "DROP TRIGGER IF EXISTS \"{}\"",
        name.replace('"', "\"\"")
    ))
}

/// Drops the index `name` of the schema catalog, quoted as in [`drop_trigger`].
pub fn drop_index(conn: &Connection, name: &str) -> rusqlite::Result<()> {
    conn.execute_batch(&format!(
        // sql-text: an index name from the schema catalog, quoted with a doubled «"»
        "DROP INDEX IF EXISTS \"{}\"",
        name.replace('"', "\"\"")
    ))
}

/// Drops every trigger and every view of a database file that the program takes in from outside,
/// in one transaction: a trigger runs its SQL inside the first write of the server, and a view can
/// answer in the name of a table. It runs before anything is written into the file, on a connection
/// of the bare file; the engine sets its own triggers again when it opens the database. Returns how
/// many were dropped, or an error if one is left or the schema catalog has a row nobody can judge
/// ([`check_catalog`]).
pub fn drop_triggers_and_views(conn: &mut Connection) -> Result<usize> {
    let tx = conn.transaction()?;
    check_catalog(&tx)?;
    let held = |tx: &Connection| -> rusqlite::Result<Vec<(String, String)>> {
        tx.prepare("SELECT type, name FROM sqlite_master WHERE type IN ('trigger', 'view')")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect()
    };
    let found = held(&tx)?;
    for (kind, name) in &found {
        if kind == "view" {
            tx.execute_batch(&format!(
                // sql-text: a view name from the schema catalog, quoted with a doubled «"»
                "DROP VIEW IF EXISTS \"{}\"",
                name.replace('"', "\"\"")
            ))?;
        } else {
            drop_trigger(&tx, name)?;
        }
    }
    if let Some((_, name)) = held(&tx)?.first() {
        return Err(Error::ForeignCode(name.clone()));
    }
    tx.commit()?;
    Ok(found.len())
}

/// The size of the database file in bytes (page count × page size).
pub fn database_bytes(conn: &Connection) -> rusqlite::Result<i64> {
    conn.prepare_cached("SELECT page_count * page_size FROM pragma_page_count, pragma_page_size")?
        .query_row([], |r| r.get(0))
}

/// The number of objects of the schema: a read that makes a fresh connection load the schema.
pub fn schema_object_count(conn: &Connection) -> Result<i64> {
    Ok(conn.query_row("SELECT count(*) FROM sqlite_master", [], |r| r.get(0))?)
}

/// Whether the connection checks foreign keys.
pub fn foreign_keys(conn: &Connection) -> Result<bool> {
    Ok(conn.query_row("PRAGMA foreign_keys", [], |r| r.get(0))?)
}

/// The number of rows that break a foreign key (`foreign_key_check`).
pub fn foreign_key_violations(conn: &Connection) -> Result<i64> {
    Ok(conn
        .prepare_cached("SELECT COUNT(*) FROM pragma_foreign_key_check")?
        .query_row([], |r| r.get(0))?)
}

/// The id (`rowid`) of the row the last `INSERT` of the connection inserted.
pub fn last_insert_id(conn: &Connection) -> i64 {
    conn.last_insert_rowid()
}

/// Writes a consistent copy of the database of `conn` to the new file `target` (`VACUUM INTO`)
/// directly: no temporary name and no check that the file is free ([`backup_into`] does both).
pub fn copy_into(conn: &Connection, target: &Path) -> Result<()> {
    conn.execute("VACUUM INTO ?1", [target.to_string_lossy().as_ref()])?;
    Ok(())
}

/// Opens a private in-memory database (tests, previews): [`profile::open_in_memory`].
pub fn open_in_memory() -> Result<Connection> {
    profile::open_in_memory()
}

/// Whether an SQLite error means that the database lock was not free: `SQLITE_BUSY`, when another
/// connection or process holds the write lock longer than `busy_timeout`, including extended codes
/// such as `SQLITE_BUSY_SNAPSHOT` (a read transaction that tried to write after another connection
/// committed). The statement did nothing, so it can be repeated. `SQLITE_LOCKED` does not count:
/// without a shared cache it is a conflict within one connection (a table dropped while a statement
/// reads it), a defect that repeating does not fix.
pub fn is_busy(e: &rusqlite::Error) -> bool {
    e.sqlite_error_code() == Some(rusqlite::ErrorCode::DatabaseBusy)
}

/// If `conn` is in autocommit mode, runs `f` under the database write lock taken by
/// `BEGIN IMMEDIATE`: commits when `f` succeeds and rolls back when it fails or panics. Inside an
/// open transaction (an atomic `system.reset`) `f` runs in that transaction, which already holds
/// the lock. Another connection or process waits for the lock up to `busy_timeout` and then gets
/// `SQLITE_BUSY` ([`is_busy`]); in WAL mode readers are not blocked.
///
/// A transaction that takes the lock first and reads afterwards never fails on the upgrade from
/// reading to writing. A deferred one that has read and then writes after another connection
/// committed gets `SQLITE_BUSY_SNAPSHOT` immediately, and `busy_timeout` does not help it.
pub fn with_immediate<T, E>(
    conn: &mut Connection,
    f: impl FnOnce(&mut Connection) -> std::result::Result<T, E>,
) -> std::result::Result<T, E>
where
    E: From<rusqlite::Error>,
{
    with_lock(conn, "BEGIN IMMEDIATE", f)
}

/// [`with_immediate`] with `BEGIN EXCLUSIVE`, for the migrations and the seeders of a database. In
/// WAL mode the two take the same lock; `EXCLUSIVE` says what it is for.
pub fn with_exclusive<T, E>(
    conn: &mut Connection,
    f: impl FnOnce(&mut Connection) -> std::result::Result<T, E>,
) -> std::result::Result<T, E>
where
    E: From<rusqlite::Error>,
{
    with_lock(conn, "BEGIN EXCLUSIVE", f)
}

fn with_lock<T, E>(
    conn: &mut Connection,
    begin: &str,
    f: impl FnOnce(&mut Connection) -> std::result::Result<T, E>,
) -> std::result::Result<T, E>
where
    E: From<rusqlite::Error>,
{
    if !conn.is_autocommit() {
        return f(conn);
    }
    conn.execute_batch(begin)?;
    // A transaction left open is worse than any error: every later call on the connection would run
    // inside it and never be committed. So if ROLLBACK fails, its error is returned instead of the
    // one that caused the rollback.
    let rollback = |conn: &Connection| -> rusqlite::Result<()> {
        if conn.is_autocommit() {
            Ok(())
        } else {
            conn.execute_batch("ROLLBACK")
        }
    };
    // A panic must not leave the transaction open either.
    let result = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(conn))) {
        Ok(r) => r,
        Err(panic) => {
            #[expect(
                clippy::let_underscore_must_use,
                reason = "the panic is resumed: it is the failure reported"
            )]
            let _ = rollback(conn);
            std::panic::resume_unwind(panic);
        }
    };
    match &result {
        Ok(_) => {
            if let Err(e) = conn.execute_batch("COMMIT") {
                // A failed COMMIT (a full disk) may leave the transaction open, so nothing of it is
                // kept.
                rollback(conn)?;
                return Err(e.into());
            }
        }
        Err(_) => rollback(conn)?,
    }
    result
}

/// Applies, in the given order, the migrations not yet recorded in `sys_core_migrations`. Returns
/// the ids applied by this call.
///
/// The check of what is applied and the migrations themselves run under one exclusive lock
/// ([`with_exclusive`]), so two connections or processes that open the same old database at the
/// same time do not both apply a migration: the second waits for the lock, sees the migrations
/// recorded and does nothing. A database that is already current takes no lock. All pending
/// migrations run in one transaction, so a failing one leaves the database as it was.
pub fn migrate(conn: &mut Connection, migrations: &[Migration]) -> Result<Vec<&'static str>> {
    migrate_in(conn, migrations, &|_, _, run| run(), &[])
}

/// How [`migrate_in`] runs the SQL of one migration: `scope(conn, migration, run)` calls `run`. The
/// application runs a migration as the module that registered it, under the guard of its tables,
/// and takes the guard triggers of the tables of its [`Touches`] off around it. `conn` is the
/// connection `run` writes through, inside the savepoint of the migration.
pub type MigrationScope<'s> = &'s dyn Fn(
    &Connection,
    &Migration,
    &mut dyn FnMut() -> rusqlite::Result<()>,
) -> rusqlite::Result<()>;

/// [`migrate`] with the SQL of every migration run inside `scope`. `kept` lists applied migrations
/// that this build does not know and keeps as they are, without treating the schema as newer: those
/// of an over-ledger module that the database has seen and this build lacks (the application names
/// them, `engine::App::refuse_newer`). Nothing runs over them; any other unknown migration is
/// [`Error::NewerSchema`].
pub fn migrate_in(
    conn: &mut Connection,
    migrations: &[Migration],
    scope: MigrationScope<'_>,
    kept: &[String],
) -> Result<Vec<&'static str>> {
    migrate_with(conn, migrations, scope, Epoch::Base, kept)
}

/// [`migrate`] for a service database whose rows do not follow [`FORMAT_EPOCH`] (a server's catalog
/// of databases, `server::catalog`). It works the same way: one transaction under the exclusive
/// lock, and the same rejection of a database of a newer program ([`Error::NewerSchema`]). But
/// `PRAGMA user_version` is neither checked nor written, so raising the epoch of the databases does
/// not make the catalog unreadable.
///
/// `ledger` is the table of the applied migrations, which belongs to the service database itself
/// (`sys_server_migrations` for the catalog). A database with the ledger of an older program
/// ([`LEGACY_LEDGER`]) is converted by its owner beforehand (`server::catalog::legacy`).
pub fn migrate_service(
    conn: &mut Connection,
    ledger: table::Table,
    migrations: &[Migration],
) -> Result<Vec<&'static str>> {
    migrate_with(
        conn,
        migrations,
        &|_, _, run| run(),
        Epoch::Service(ledger),
        &[],
    )
}

pub use legacy::{LEGACY_LEDGER, old_table_exists};

/// The ledger of the migrations a database keeps: `ledger` itself, or else [`LEGACY_LEDGER`]
/// (an older program's), or none.
fn ledger_of(conn: &Connection, ledger: &'static str) -> Result<Option<&'static str>> {
    for name in [ledger, LEGACY_LEDGER] {
        if schema_object_exists(conn, "table", name)? {
            return Ok(Some(name));
        }
    }
    Ok(None)
}

/// The ids of the migrations a service database recorded in `ledger` (or in the legacy one),
/// in application order.
pub fn applied_service_migrations(conn: &Connection, ledger: table::Table) -> Result<Vec<String>> {
    applied_in(conn, ledger.name())
}

fn applied_in(conn: &Connection, ledger: &'static str) -> Result<Vec<String>> {
    match ledger_of(conn, ledger)? {
        Some(name) => ids_in(conn, name),
        None => Ok(Vec::new()),
    }
}

/// The ids of the migrations recorded in the ledger `name` (a declared name or the legacy one).
fn ids_in(conn: &Connection, name: &'static str) -> Result<Vec<String>> {
    let mut stmt = conn.prepare(&format!("SELECT id FROM \"{name}\" ORDER BY rowid"))?;
    let rows = stmt.query_map([], |r| r.get(0))?;
    Ok(rows.collect::<rusqlite::Result<Vec<String>>>()?)
}

/// Whether the migrations of a database follow [`FORMAT_EPOCH`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Epoch {
    /// An accounting database: an older epoch is rejected, and a new database gets the current one.
    Base,
    /// A service database with its ledger: `user_version` is not used.
    Service(table::Table),
}

impl Epoch {
    /// The table declaration of the ledger of applied migrations.
    fn ledger_table(self) -> table::Table {
        match self {
            Epoch::Base => table::tables::MIGRATIONS,
            Epoch::Service(t) => t,
        }
    }

    /// The name of the ledger of applied migrations.
    fn ledger(self) -> &'static str {
        match self {
            Epoch::Base => table::tables::MIGRATIONS.name(),
            Epoch::Service(t) => t.name(),
        }
    }
}

fn migrate_with(
    conn: &mut Connection,
    migrations: &[Migration],
    scope: MigrationScope<'_>,
    epoch: Epoch,
    kept: &[String],
) -> Result<Vec<&'static str>> {
    let mut seen = std::collections::HashSet::new();
    for m in migrations {
        if !seen.insert(m.id) {
            return Err(Error::DuplicateMigration(m.id.to_string()));
        }
    }
    // Without the lock: a current database (the usual opening) is not locked at all.
    if migrations_current(conn, migrations, epoch, kept)? {
        return Ok(Vec::new());
    }
    with_exclusive(conn, |conn| {
        migrate_locked(conn, migrations, scope, epoch, kept)
    })
}

/// Whether the database has applied exactly the known migrations (and, for an accounting database,
/// is of the current format epoch). A newer or older database is not current; [`migrate`] reports
/// why.
fn migrations_current(
    conn: &Connection,
    migrations: &[Migration],
    epoch: Epoch,
    kept: &[String],
) -> Result<bool> {
    let epoch_current = match epoch {
        Epoch::Base => format_epoch(conn)? == FORMAT_EPOCH,
        Epoch::Service(_) => true,
    };
    if !epoch_current || ledger_of(conn, epoch.ledger())? != Some(epoch.ledger()) {
        return Ok(false);
    }
    let applied: std::collections::HashSet<String> = applied_in(conn, epoch.ledger())?
        .into_iter()
        .filter(|id| !kept.contains(id))
        .collect();
    Ok(applied.len() == migrations.len() && migrations.iter().all(|m| applied.contains(m.id)))
}

/// The DDL of a table from the snapshot (its `CREATE TABLE`, then its indexes by name), with the
/// indexes in the order of its declaration. Without the statistics of `ANALYZE` SQLite chooses
/// between indexes of equal estimate by the order they were created in, so that order is part of
/// the query plans, and the declaration keeps it. With `pri_core_documents__ix_type` created before
/// `ix_org_date`, getting an organization's documents of some types up to a date reads every
/// document of the organization: +7–15 % of the SQL work of the demo databases. An index the
/// declaration does not name stays after the declared ones, in the order of the snapshot.
fn in_declared_order(table: &table::Table, mut ddl: Vec<String>) -> Vec<String> {
    let names: Vec<String> = table
        .shape()
        .indexes
        .iter()
        .map(|ix| format!(" {} ON ", table.index(ix.what)))
        .collect();
    if let Some(indexes) = ddl.get_mut(1..) {
        indexes.sort_by_key(|sql| {
            names
                .iter()
                .position(|n| sql.contains(n.as_str()))
                .unwrap_or(names.len())
        });
    }
    ddl
}

/// The tables and indexes of a database as `(table, kind, name, sql)`, sorted. Every object except
/// those of SQLite itself (`sqlite_autoindex_…`, `sqlite_sequence`) has its text.
fn schema_objects(conn: &Connection) -> rusqlite::Result<Vec<(String, String, String, String)>> {
    let mut stmt = conn.prepare(
        "SELECT tbl_name, type, name, sql FROM sqlite_master
          WHERE type NOT IN ('view', 'trigger') AND lower(substr(name, 1, 7)) <> 'sqlite_'
          ORDER BY tbl_name, type, name",
    )?;
    let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?;
    rows.collect()
}

/// The tables not named in `declared` whose DDL (of the table or of one of its indexes) differs
/// between `before` and `after`, sorted.
fn undeclared_changes(
    before: &[(String, String, String, String)],
    after: &[(String, String, String, String)],
    declared: &[table::Table],
) -> Vec<String> {
    let mut changed: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    let b: std::collections::HashSet<_> = before.iter().collect();
    let a: std::collections::HashSet<_> = after.iter().collect();
    for o in b.symmetric_difference(&a) {
        changed.insert(o.0.clone());
    }
    changed
        .into_iter()
        .filter(|t| !declared.iter().any(|d| d.name() == t))
        .collect()
}

/// [`migrate`] under the lock: every check is made again, against what the database holds now.
fn migrate_locked(
    conn: &mut Connection,
    migrations: &[Migration],
    scope: MigrationScope<'_>,
    epoch: Epoch,
    kept: &[String],
) -> Result<Vec<&'static str>> {
    let ledger_table = epoch.ledger_table();
    let ledger = ledger_table.name();
    // Check the epoch first: a database of an older epoch has migrations this build does not know
    // (the base schema of epoch 8 has new ids), and the user must see «створіть нову базу», not
    // «створено новішою версією».
    if epoch == Epoch::Base {
        check_format(conn)?;
    }
    let known: std::collections::HashSet<&str> = migrations.iter().map(|m| m.id).collect();
    let unknown: Vec<String> = applied_in(conn, ledger)?
        .into_iter()
        .filter(|id| !known.contains(id.as_str()) && !kept.contains(id))
        .collect();
    if !unknown.is_empty() {
        return Err(Error::NewerSchema { unknown });
    }
    // The ledger of the migrations is declared like any table: its DDL is generated.
    conn.execute_batch(&ledger_table.create_table(true))?;
    let mut applied = Vec::new();
    for m in migrations {
        let done: bool = conn.query_row(
            // sql-text: the ledger of the migrations is a declared table (its name from `table!`)
            &format!("SELECT EXISTS(SELECT 1 FROM {ledger} WHERE id = ?1)"),
            [m.id],
            |r| r.get(0),
        )?;
        if done {
            continue;
        }
        // A savepoint inside the transaction of the lock (or of an atomic `system.reset`).
        let tx = conn.savepoint()?;
        // The schema before it: a migration that declares what it changes (`Touches::Schema`,
        // `Touches::Inputs`) changes the DDL of those tables only (the test of the frame).
        let before = match m.touches.schema() {
            Some(_) => Some(schema_objects(&tx)?),
            None => None,
        };
        scope(&tx, m, &mut || tx.execute_batch(&m.sql_text())).map_err(|source| {
            Error::Migration {
                id: m.id.to_string(),
                source,
            }
        })?;
        if let (Some(before), Some(declared)) = (before, m.touches.schema()) {
            let tables = undeclared_changes(&before, &schema_objects(&tx)?, declared);
            if !tables.is_empty() {
                return Err(Error::UndeclaredSchemaChange {
                    id: m.id.to_string(),
                    tables,
                });
            }
        }
        // sql-text: the ledger of the migrations is a declared table (its name from `table!`)
        tx.execute(&format!("INSERT INTO {ledger}(id) VALUES (?1)"), [m.id])?;
        tx.commit()?;
        tracing::debug!(migration = m.id, "applied migration");
        applied.push(m.id);
    }
    if epoch == Epoch::Base && format_epoch(conn)? < FORMAT_EPOCH {
        // A new database (an old one was refused by `check_format` above).
        profile::set_user_version(conn, FORMAT_EPOCH)?;
    }
    Ok(applied)
}

/// The ids of the migrations already applied to a database, in application order, from its ledger
/// `sys_core_migrations` or from the ledger of an older program ([`LEGACY_LEDGER`]: a database of
/// epoch 8 has data, so it is rejected as an older format, not taken for a new one).
pub fn applied_migrations(conn: &Connection) -> Result<Vec<String>> {
    applied_in(conn, table::tables::MIGRATIONS.name())
}

/// Migrations recorded in the database that are not in `known`, in application order: a
/// non-empty result means the database was created by a newer version of the program.
pub fn unknown_migrations(conn: &Connection, known: &[Migration]) -> Result<Vec<String>> {
    let known: std::collections::HashSet<&str> = known.iter().map(|m| m.id).collect();
    Ok(applied_migrations(conn)?
        .into_iter()
        .filter(|id| !known.contains(id.as_str()))
        .collect())
}

/// The owner of the migration `id`, from the naming rule `<owner>_e<epoch>_<NNN>[_<purpose>]`
/// (`vat_e9_001` → `vat`, `engine_e9_002` → `engine`, `report_builder_e9_001` → `report_builder`);
/// `None` if the id does not have that form (a migration of an older epoch or of a test). The build
/// enforces the rule for every migration of a module (D03 of the tables), because a database keeps
/// only the ids of its applied migrations, and the owner of one that this build does not know is
/// read from its id.
pub fn migration_owner(id: &str) -> Option<&str> {
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    // The last `_e<epoch>_<NNN>` of the id: the owner before it, a word of the purpose may follow
    // (`proftest_e9_003_rows`).
    let mut at = id.len();
    while let Some(i) = id.get(..at).and_then(|head| head.rfind("_e")) {
        let rest = id.get(i + 2..).unwrap_or_default();
        let mut parts = rest.splitn(3, '_');
        let epoch = parts.next().unwrap_or_default();
        let number = parts.next().unwrap_or_default();
        let purpose = parts.next();
        let purpose_ok = purpose.is_none_or(|p| {
            !p.is_empty()
                && p.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        });
        if i > 0 && digits(epoch) && digits(number) && purpose_ok {
            return id.get(..i);
        }
        at = i;
    }
    None
}

/// Ids of `known` that the database has not applied yet, in the given order (all of them for
/// a new database).
pub fn pending_migrations(conn: &Connection, known: &[Migration]) -> Result<Vec<&'static str>> {
    let applied: std::collections::HashSet<String> =
        applied_migrations(conn)?.into_iter().collect();
    Ok(known
        .iter()
        .map(|m| m.id)
        .filter(|id| !applied.contains(*id))
        .collect())
}

/// Drops every user table, index, view and trigger inside the caller's transaction or
/// savepoint. Foreign keys must be disabled by the caller (`PRAGMA foreign_keys` cannot change
/// inside a transaction), otherwise dropping a referenced table fails.
pub fn drop_objects(conn: &Connection) -> Result<()> {
    // Selected by the kind below: a row of another kind would stay.
    check_catalog(conn)?;
    // Virtual tables (a text search index, FTS5) first: dropping one also drops its shadow tables,
    // which cannot be dropped by their own names; a table without pages (`rootpage = 0`) is
    // virtual.
    let objects: Vec<(String, String)> = {
        let mut stmt = conn.prepare(
            "SELECT type, name FROM sqlite_master
             WHERE lower(substr(name, 1, 7)) <> 'sqlite_' AND type IN ('table','view','trigger')
             ORDER BY type = 'table' AND rootpage = 0 DESC",
        )?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        rows.collect::<rusqlite::Result<_>>()?
    };
    // The names come from the catalog of the schema (made by the migrations of the code); an
    // identifier is still quoted the SQL way, a `"` in it doubled.
    let quoted = |name: &str| name.replace('"', "\"\"");
    for (kind, name) in objects.iter().filter(|(k, _)| k != "table") {
        let kind = match kind.as_str() {
            "view" => "VIEW",
            _ => "TRIGGER",
        };
        // sql-text: names from the schema catalog (created by the migrations in the code), quoted
        // with a doubled «"»
        conn.execute_batch(&format!("DROP {kind} IF EXISTS \"{}\";", quoted(name)))?;
    }
    for (_, name) in objects.iter().filter(|(k, _)| k == "table") {
        // sql-text: names from the schema catalog (created by the migrations in the code), quoted
        // with a doubled «"»
        conn.execute_batch(&format!("DROP TABLE IF EXISTS \"{}\";", quoted(name)))?;
    }
    Ok(())
}

/// Drops every user table, index, view and trigger in one transaction.
/// Foreign keys are disabled for the duration of the call.
pub fn drop_all(conn: &mut Connection) -> Result<()> {
    profile::set_foreign_keys(conn, false)?;
    let result = (|| -> Result<()> {
        let tx = conn.transaction()?;
        drop_objects(&tx)?;
        tx.commit()?;
        Ok(())
    })();
    profile::set_foreign_keys(conn, true)?;
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::config::DbConfig;

    /// A checkpoint on the write connection while a read holds its snapshot of the WAL: `RESTART`
    /// gives up with `busy` after [`CHECKPOINT_PATIENCE`], `PASSIVE` waits for no one, and the
    /// connection keeps its own `busy_timeout` afterwards.
    #[test]
    fn a_checkpoint_does_not_wait_for_a_read() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("b.db");
        let writer = open(&path).unwrap();
        writer
            .execute_batch("CREATE TABLE t(x); INSERT INTO t VALUES (1);")
            .unwrap();
        let reader = open(&path).unwrap();
        reader.execute_batch("BEGIN").unwrap();
        let n: i64 = reader
            .query_row("SELECT count(*) FROM t", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 1);
        writer.execute("INSERT INTO t VALUES (2)", []).unwrap();
        let started = std::time::Instant::now();
        let restart = wal_checkpoint(&writer, CheckpointMode::Restart).unwrap();
        assert!(restart.busy, "{restart:?}");
        assert!(
            started.elapsed() < std::time::Duration::from_secs(2),
            "{:?}",
            started.elapsed()
        );
        let passive = wal_checkpoint(&writer, CheckpointMode::Passive).unwrap();
        assert!(!passive.busy, "{passive:?}");
        reader.execute_batch("COMMIT").unwrap();
        let done = wal_checkpoint(&writer, CheckpointMode::Truncate).unwrap();
        assert!(!done.busy && done.moved == done.log, "{done:?}");
    }

    const M1: Migration = Migration::new("t_001", "CREATE TABLE a(x INTEGER PRIMARY KEY);");
    const M2: Migration = Migration::new(
        "t_002",
        "CREATE TABLE b(y INTEGER REFERENCES a(x)); CREATE INDEX b_y ON b(y);",
    );

    #[test]
    fn in_memory_has_foreign_keys() {
        let conn = open_in_memory().unwrap();
        let fk: i64 = conn
            .query_row("PRAGMA foreign_keys", [], |r| r.get(0))
            .unwrap();
        assert_eq!(fk, 1);
    }

    /// A cached statement whose plan SQLite would derive from the bound values (a range on a
    /// parameter with `ORDER BY … DESC LIMIT`, a parameter that is a constant term) runs again
    /// without being prepared again, because the connection keeps the query planner stability
    /// guarantee. Without it every run with new bindings would prepare the statement again
    /// (`RePrepare` 1, 2, 3).
    #[test]
    fn a_cached_statement_is_not_prepared_again_for_new_bindings() {
        let conn = open_in_memory().unwrap();
        assert!(
            conn.db_config(DbConfig::SQLITE_DBCONFIG_ENABLE_QPSG)
                .unwrap()
        );
        conn.execute_batch(
            "CREATE TABLE p(code TEXT NOT NULL, valid_from TEXT NOT NULL, valid_to TEXT,
                            PRIMARY KEY (code, valid_from));
             INSERT INTO p VALUES ('x', '2026-01-01', NULL), ('y', '2025-01-01', '2026-12-31');",
        )
        .unwrap();
        for sql in [
            "SELECT valid_from FROM p WHERE code = ?1 AND valid_from <= ?2
               AND (valid_to IS NULL OR valid_to >= ?2) ORDER BY valid_from DESC LIMIT 1",
            "SELECT valid_from FROM p WHERE code = ?1 AND ?2 IS NOT NULL ORDER BY valid_from DESC",
        ] {
            let mut reprepared = Vec::new();
            for (code, date) in [
                ("x", "2026-02-01"),
                ("x", "2026-02-01"),
                ("y", "2026-03-01"),
                ("y", "2027-01-01"),
            ] {
                let mut stmt = conn.prepare_cached(sql).unwrap();
                let _ = stmt.query_row(rusqlite::params![code, date], |r| r.get::<_, String>(0));
                reprepared.push(stmt.get_status(rusqlite::StatementStatus::RePrepare));
            }
            assert_eq!(reprepared, [0, 0, 0, 0], "{sql}");
        }
    }

    #[test]
    fn file_database_uses_wal() {
        let dir = tempfile::tempdir().unwrap();
        let conn = open(dir.path().join("db.sqlite")).unwrap();
        let mode: String = conn
            .query_row("PRAGMA journal_mode", [], |r| r.get(0))
            .unwrap();
        assert_eq!(mode, "wal");
    }

    #[test]
    fn a_new_database_gets_the_current_format_epoch() {
        let mut conn = open_in_memory().unwrap();
        assert_eq!(format_epoch(&conn).unwrap(), 0);
        migrate(&mut conn, &[M1]).unwrap();
        assert_eq!(format_epoch(&conn).unwrap(), FORMAT_EPOCH);
        // A later migration keeps the epoch.
        migrate(&mut conn, &[M1, M2]).unwrap();
        assert_eq!(format_epoch(&conn).unwrap(), FORMAT_EPOCH);
    }

    #[test]
    fn a_database_of_an_older_format_epoch_is_refused_untouched() {
        let mut conn = open_in_memory().unwrap();
        migrate(&mut conn, &[M1]).unwrap();
        conn.execute_batch("PRAGMA user_version = 0").unwrap();
        let err = migrate(&mut conn, &[M1, M2]).unwrap_err();
        assert!(matches!(err, Error::OldFormat { epoch: 0 }), "{err:?}");
        assert!(err.to_string().contains("Створіть нову базу"), "{err}");
        // Nothing was applied, the epoch stays.
        assert_eq!(
            applied_migrations(&conn).unwrap(),
            vec!["t_001".to_string()]
        );
        assert_eq!(format_epoch(&conn).unwrap(), 0);
    }

    /// A database of an older epoch built with other migration ids (a database of epoch 7 opened by
    /// a build with the base schema of epoch 8, whose ids are new): the epoch is checked first, so
    /// the message asks for a new database and does not claim that a newer program made this one.
    #[test]
    fn an_older_epoch_with_unknown_migrations_is_an_old_format_not_a_newer_schema() {
        let mut conn = open_in_memory().unwrap();
        migrate(&mut conn, &[M1]).unwrap();
        conn.execute_batch(&format!("PRAGMA user_version = {}", FORMAT_EPOCH - 1))
            .unwrap();
        let other = Migration::new("t_e8_001", "CREATE TABLE z(x);");
        let err = migrate(&mut conn, &[other]).unwrap_err();
        assert!(matches!(err, Error::OldFormat { .. }), "{err:?}");
        assert!(err.to_string().contains("Створіть нову базу"), "{err}");
        assert_eq!(
            applied_migrations(&conn).unwrap(),
            vec!["t_001".to_string()]
        );
        assert_eq!(format_epoch(&conn).unwrap(), FORMAT_EPOCH - 1);
    }

    /// A database of a newer epoch than the build is rejected with «створено новішою версією
    /// програми (формат N)» even when it has no migration the build does not know (a later epoch
    /// need not bring a new migration id), and nothing is applied to it.
    #[test]
    fn a_database_of_a_newer_format_epoch_is_refused_untouched() {
        let mut conn = open_in_memory().unwrap();
        migrate(&mut conn, &[M1]).unwrap();
        let newer = FORMAT_EPOCH + 1;
        conn.execute_batch(&format!("PRAGMA user_version = {newer}"))
            .unwrap();
        let err = check_format(&conn).unwrap_err();
        assert!(
            matches!(err, Error::NewerFormat { epoch } if epoch == newer),
            "{err:?}"
        );
        let err = migrate(&mut conn, &[M1, M2]).unwrap_err();
        assert!(matches!(err, Error::NewerFormat { .. }), "{err:?}");
        let text = err.to_string();
        assert!(
            text.contains(&format!(
                "Базу створено новішою версією програми (формат {newer}"
            )),
            "{text}"
        );
        assert!(!text.contains("Створіть нову базу"), "{text}");
        // Nothing was applied, the epoch stays.
        assert_eq!(
            applied_migrations(&conn).unwrap(),
            vec!["t_001".to_string()]
        );
        assert_eq!(format_epoch(&conn).unwrap(), newer);
        // Even an empty file of a newer epoch: a build never writes its schema into it.
        let mut empty = open_in_memory().unwrap();
        empty
            .execute_batch(&format!("PRAGMA user_version = {newer}"))
            .unwrap();
        assert!(matches!(
            migrate(&mut empty, &[M1]),
            Err(Error::NewerFormat { .. })
        ));
        assert!(applied_migrations(&empty).unwrap().is_empty());
    }

    const PROBE_A: crate::table::Table = crate::table! {
        tier: Primary, owner: probe, entity: a,
        columns: { id: Integer [pk] },
    };

    /// A file with the text search, an index of each kind, a trigger, a view and the tables SQLite
    /// makes for itself.
    fn ordinary(path: &Path) -> Connection {
        let conn = Connection::open(path).unwrap();
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS a(id INTEGER PRIMARY KEY AUTOINCREMENT, x TEXT UNIQUE);
             CREATE TABLE log(what TEXT);
             CREATE INDEX a_x ON a(x);
             CREATE UNIQUE INDEX a_low ON a(lower(x));
             CREATE VIEW v AS SELECT x FROM a;
             CREATE VIRTUAL TABLE s USING fts5(x);
             CREATE TRIGGER t AFTER INSERT ON a BEGIN INSERT INTO log VALUES ('ran'); END;
             INSERT INTO a(x) VALUES ('one');
             DELETE FROM log;
             ANALYZE;
             ALTER TABLE a ADD COLUMN y;
             ALTER TABLE a RENAME TO b;",
        )
        .unwrap();
        conn
    }

    /// The catalog SQLite writes itself passes, whatever the schema has.
    #[test]
    fn an_ordinary_catalog_passes() {
        let dir = tempfile::tempdir().unwrap();
        let mut conn = ordinary(&dir.path().join("b.db"));
        check_catalog(&conn).unwrap();
        assert_eq!(triggers(&conn).unwrap().len(), 1);
        assert_eq!(drop_triggers_and_views(&mut conn).unwrap(), 2);
        assert!(!has_triggers(&conn).unwrap());
        check_catalog(&conn).unwrap();
        drop_objects(&conn).unwrap();
    }

    /// A row of the catalog that SQLite would load and a query by kind, name or table would miss:
    /// the file is refused before anything in it changes, and the row still counts as a trigger.
    #[test]
    fn a_catalog_with_a_row_nobody_can_judge_is_refused() {
        for change in [
            "type = 'TRIGGER' WHERE name = 't'",
            "type = X'74726967676572' WHERE name = 't'",
            "type = CAST(X'747269676765720078' AS TEXT) WHERE name = 't'",
            "type = 'table' WHERE name = 't'",
            "type = NULL WHERE name = 't'",
            "name = CAST(X'740078' AS TEXT) WHERE name = 't'",
            "sql = sql || char(0) || 'x' WHERE name = 't'",
            "type = 'INDEX' WHERE name = 'a_low'",
            "tbl_name = 'B' WHERE name = 'a_low'",
            "name = 'sqlite_low', sql = replace(sql, 'a_low', 'sqlite_low') WHERE name = 'a_low'",
            "type = 'Table' WHERE name = 'log'",
            "type = 'VIEW' WHERE name = 'v'",
        ] {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("b.db");
            let conn = ordinary(&path);
            conn.set_db_config(DbConfig::SQLITE_DBCONFIG_DEFENSIVE, false)
                .unwrap();
            conn.pragma_update(None, "writable_schema", true).unwrap();
            assert_eq!(
                conn.execute(&format!("UPDATE sqlite_master SET {change}"), [])
                    .unwrap(),
                1,
                "{change}"
            );
            drop(conn);

            let mut conn = Connection::open(&path).unwrap();
            // SQLite itself refuses some of these files.
            let Err(e) = drop_triggers_and_views(&mut conn) else {
                panic!("accepted: {change}");
            };
            assert!(
                matches!(e, Error::DamagedCatalog(_) | Error::Sqlite(_)),
                "{change}: {e}"
            );
            if matches!(e, Error::Sqlite(_)) {
                continue;
            }
            assert!(check_catalog(&conn).is_err(), "{change}");
            assert!(drop_objects(&conn).is_err(), "{change}");
            if !change.contains("type = 'table'") {
                assert!(has_triggers(&conn).unwrap(), "{change}");
            }
        }
    }

    /// The test of the migration framework: a migration that declares what it changes
    /// (`Touches::Schema`, `Touches::Inputs`) but changes the DDL of another table is rejected and
    /// nothing of it is kept; one within its declaration is applied.
    #[test]
    fn a_migration_that_changed_a_table_it_did_not_name_is_refused() {
        let mut conn = open_in_memory().unwrap();
        let base = Migration::new("probe_001", "CREATE TABLE pri_probe_b(x);");
        migrate(&mut conn, &[base]).unwrap();
        let wrong = Migration::changing(
            "probe_002",
            "CREATE TABLE pri_probe_a(id INTEGER PRIMARY KEY);
             CREATE INDEX pri_probe_b__ix_x ON pri_probe_b(x);",
            Touches::Schema(&[PROBE_A]),
        );
        let err = migrate(&mut conn, &[base, wrong]).unwrap_err();
        match &err {
            Error::UndeclaredSchemaChange { id, tables } => {
                assert_eq!(id, "probe_002");
                assert_eq!(tables, &vec!["pri_probe_b".to_string()]);
            }
            other => panic!("{other}"),
        }
        assert!(!table_exists(&conn, PROBE_A).unwrap(), "rolled back");
        let inputs = Migration::changing(
            "probe_002",
            "CREATE TABLE pri_probe_a(id INTEGER PRIMARY KEY); INSERT INTO pri_probe_b VALUES (1);",
            Touches::Inputs {
                schema: &[PROBE_A],
                inputs: &[],
            },
        );
        assert_eq!(
            migrate(&mut conn, &[base, inputs]).unwrap(),
            vec!["probe_002"]
        );
    }

    /// The ledger of the tests' service database.
    const LEDGER: crate::table::Table = crate::table! {
        tier: System, owner: probe, entity: migrations,
        columns: {
            id: Text [pk],
            applied_at: Text [default_expr("strftime('%Y-%m-%dT%H:%M:%fZ','now')")],
        },
    };

    /// A service database (a server's catalog) does not follow the epoch of the accounting
    /// databases: a raised epoch does not get it rejected, its `user_version` stays as it is, and
    /// its migrations are in its own ledger.
    #[test]
    fn a_service_database_ignores_the_format_epoch() {
        let mut conn = open_in_memory().unwrap();
        assert_eq!(
            migrate_service(&mut conn, LEDGER, &[M1]).unwrap(),
            vec!["t_001"]
        );
        assert_eq!(format_epoch(&conn).unwrap(), 0);
        assert_eq!(
            migrate_service(&mut conn, LEDGER, &[M1, M2]).unwrap(),
            vec!["t_002"]
        );
        assert_eq!(format_epoch(&conn).unwrap(), 0);
        // A newer one is still rejected.
        let err = migrate_service(&mut conn, LEDGER, &[M1]).unwrap_err();
        assert!(matches!(err, Error::NewerSchema { .. }), "{err:?}");
        assert!(table_exists(&conn, LEDGER).unwrap());
        assert!(!table_exists(&conn, crate::table::tables::MIGRATIONS).unwrap());
    }

    /// A database of epoch 8 keeps its migrations in the ledger under the old name
    /// ([`LEGACY_LEDGER`]): it is a database with data of an older format and is rejected as such,
    /// not taken for a new empty file that the migrations of epoch 9 would fill beside its old
    /// tables.
    #[test]
    fn a_base_of_epoch_8_is_recognized_by_its_old_ledger() {
        let mut old = open_in_memory().unwrap();
        old.execute_batch(&format!(
            "CREATE TABLE \"{LEGACY_LEDGER}\" (id TEXT PRIMARY KEY, applied_at TEXT);
             INSERT INTO \"{LEGACY_LEDGER}\"(id) VALUES ('engine_e8_001');
             PRAGMA user_version = 8;"
        ))
        .unwrap();
        assert_eq!(applied_migrations(&old).unwrap(), vec!["engine_e8_001"]);
        assert!(matches!(
            migrate(&mut old, &[M1]),
            Err(Error::OldFormat { epoch: 8 })
        ));
        assert!(!table_exists(&old, crate::table::tables::MIGRATIONS).unwrap());
    }

    #[test]
    fn migrations_apply_once_in_order() {
        let mut conn = open_in_memory().unwrap();
        assert_eq!(
            migrate(&mut conn, &[M1, M2]).unwrap(),
            vec!["t_001", "t_002"]
        );
        assert!(migrate(&mut conn, &[M1, M2]).unwrap().is_empty());
        assert_eq!(applied_migrations(&conn).unwrap(), vec!["t_001", "t_002"]);
        // Foreign key from b to a is enforced.
        assert!(conn.execute("INSERT INTO b(y) VALUES (5)", []).is_err());
    }

    #[test]
    fn failing_migration_is_rolled_back() {
        let mut conn = open_in_memory().unwrap();
        let bad = Migration::new("t_bad", "CREATE TABLE c(z); SELECT * FROM missing_table;");
        let err = migrate(&mut conn, &[M1, bad]).unwrap_err();
        assert!(matches!(err, Error::Migration { ref id, .. } if id == "t_bad"));
        // The pending migrations are one transaction: the database is left as it was.
        assert!(applied_migrations(&conn).unwrap().is_empty());
        assert_eq!(format_epoch(&conn).unwrap(), 0);
        assert!(conn.is_autocommit());
        migrate(&mut conn, &[M1]).unwrap();
        let err = migrate(&mut conn, &[M1, bad]).unwrap_err();
        assert!(matches!(err, Error::Migration { ref id, .. } if id == "t_bad"));
        assert_eq!(applied_migrations(&conn).unwrap(), vec!["t_001"]);
        let c_exists: bool = conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE name='c')",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(!c_exists);
    }

    #[test]
    fn duplicate_ids_are_rejected() {
        let mut conn = open_in_memory().unwrap();
        assert!(matches!(
            migrate(&mut conn, &[M1, M1]),
            Err(Error::DuplicateMigration(_))
        ));
    }

    #[test]
    fn durable_open_uses_full_synchronous() {
        let dir = tempfile::tempdir().unwrap();
        let normal = open(dir.path().join("a.db")).unwrap();
        assert_eq!(synchronous_level(&normal).unwrap(), 1);
        let full = open_with(dir.path().join("b.db"), OpenOptions::durable()).unwrap();
        assert_eq!(synchronous_level(&full).unwrap(), 2);
        checkpoint(&full).unwrap();
    }

    #[test]
    fn newer_schema_is_refused_before_any_change() {
        let mut conn = open_in_memory().unwrap();
        migrate(&mut conn, &[M1, M2]).unwrap();
        // An older binary knows only M1 and its own new M3.
        let m3 = Migration::new("t_003", "CREATE TABLE c(z);");
        let err = migrate(&mut conn, &[M1, m3]).unwrap_err();
        match &err {
            Error::NewerSchema { unknown } => assert_eq!(unknown, &vec!["t_002".to_string()]),
            other => panic!("{other:?}"),
        }
        assert!(err.to_string().contains("новішою версією"), "{err}");
        assert_eq!(applied_migrations(&conn).unwrap(), vec!["t_001", "t_002"]);
        assert_eq!(
            unknown_migrations(&conn, &[M1, M2]).unwrap(),
            Vec::<String>::new()
        );
    }

    /// A migration of an over-ledger module that this build lacks is kept and does not count as a
    /// newer schema: the database is brought up to the known migrations, the kept one stays
    /// recorded and nothing runs over it; any other unknown one is still rejected.
    #[test]
    fn a_kept_unknown_migration_is_not_a_newer_schema() {
        let mut conn = open_in_memory().unwrap();
        let module = Migration::new(
            "proj_e9_001",
            "CREATE TABLE pri_proj_x(v); INSERT INTO pri_proj_x VALUES (1);",
        );
        migrate(&mut conn, &[M1, module]).unwrap();
        let kept = vec!["proj_e9_001".to_string()];
        let run = |conn: &mut Connection, ms: &[Migration], kept: &[String]| {
            migrate_in(conn, ms, &|_, _, run| run(), kept)
        };
        assert_eq!(run(&mut conn, &[M1, M2], &kept).unwrap(), vec!["t_002"]);
        // current: nothing to apply, no lock taken
        assert!(run(&mut conn, &[M1, M2], &kept).unwrap().is_empty());
        assert_eq!(
            applied_migrations(&conn).unwrap(),
            vec!["t_001", "proj_e9_001", "t_002"]
        );
        let n: i64 = conn
            .query_row("SELECT count(*) FROM pri_proj_x", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 1);
        // Not kept, so it is a newer schema.
        assert!(matches!(
            run(&mut conn, &[M1, M2], &[]),
            Err(Error::NewerSchema { unknown }) if unknown == kept
        ));
        // The module is back: its migration is known again.
        assert!(run(&mut conn, &[M1, module, M2], &[]).unwrap().is_empty());
    }

    #[test]
    fn the_owner_of_a_migration_is_read_from_its_id() {
        assert_eq!(migration_owner("vat_e9_001"), Some("vat"));
        assert_eq!(migration_owner("engine_e9_002"), Some("engine"));
        assert_eq!(
            migration_owner("report_builder_e9_001"),
            Some("report_builder")
        );
        assert_eq!(migration_owner("engine_e10_017"), Some("engine"));
        assert_eq!(migration_owner("proftest_e9_003_rows"), Some("proftest"));
        assert_eq!(migration_owner("my_ex_e9_001"), Some("my_ex"));
        for id in [
            "t_001",
            "mb_001_notes",
            "_e9_001",
            "vat_e9_",
            "vat_ex_001",
            "vat_e9_00a",
            "vat_e9_001_",
            "vat_e9_001_Rows",
        ] {
            assert_eq!(migration_owner(id), None, "{id}");
        }
    }

    #[test]
    fn pending_migrations_are_listed_in_order() {
        let mut conn = open_in_memory().unwrap();
        assert_eq!(
            pending_migrations(&conn, &[M1, M2]).unwrap(),
            vec!["t_001", "t_002"]
        );
        migrate(&mut conn, &[M1]).unwrap();
        assert_eq!(pending_migrations(&conn, &[M1, M2]).unwrap(), vec!["t_002"]);
    }

    #[test]
    fn backup_is_a_consistent_copy() {
        let dir = tempfile::tempdir().unwrap();
        let mut conn = open(dir.path().join("live.db")).unwrap();
        migrate(&mut conn, &[M1]).unwrap();
        conn.execute("INSERT INTO a(x) VALUES (7)", []).unwrap();
        let target = dir.path().join("copy.db");
        backup_into(&conn, &target).unwrap();
        assert!(!dir.path().join("copy.db.partial").exists());
        let copy = open(&target).unwrap();
        let x: i64 = copy.query_row("SELECT x FROM a", [], |r| r.get(0)).unwrap();
        assert_eq!(x, 7);
        assert!(matches!(
            backup_into(&conn, &target),
            Err(Error::BackupExists(_))
        ));
    }

    #[test]
    fn drop_all_clears_schema() {
        let mut conn = open_in_memory().unwrap();
        migrate(&mut conn, &[M1, M2]).unwrap();
        conn.execute("INSERT INTO a(x) VALUES (1)", []).unwrap();
        conn.execute("INSERT INTO b(y) VALUES (1)", []).unwrap();
        drop_all(&mut conn).unwrap();
        assert!(applied_migrations(&conn).unwrap().is_empty());
        assert_eq!(migrate(&mut conn, &[M1, M2]).unwrap().len(), 2);
        let fk: i64 = conn
            .query_row("PRAGMA foreign_keys", [], |r| r.get(0))
            .unwrap();
        assert_eq!(fk, 1);
    }
    /// A slow migration: the table and some 200 000 rows.
    const SLOW: Migration = Migration::new(
        "t_slow",
        "CREATE TABLE slow(n INTEGER PRIMARY KEY);
         WITH RECURSIVE c(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM c WHERE n < 200000)
         INSERT INTO slow SELECT n FROM c;",
    );

    #[test]
    fn two_connections_opening_an_old_database_apply_a_migration_once() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("old.db");
        migrate(&mut open(&path).unwrap(), &[M1]).unwrap();
        let barrier = std::sync::Barrier::new(2);
        let results: Vec<Vec<&'static str>> = std::thread::scope(|s| {
            let runs: Vec<_> = (0..2)
                .map(|_| {
                    s.spawn(|| {
                        let mut conn = open(&path).unwrap();
                        // The second waits for the whole migration: not a 1009 on a slow machine.
                        conn.busy_timeout(std::time::Duration::from_secs(120))
                            .unwrap();
                        barrier.wait();
                        migrate(&mut conn, &[M1, SLOW, M2]).unwrap()
                    })
                })
                .collect();
            runs.into_iter().map(|r| r.join().unwrap()).collect()
        });
        // One connection applied both, the other waited for the lock and found nothing to do.
        let mut applied: Vec<usize> = results.iter().map(Vec::len).collect();
        applied.sort();
        assert_eq!(applied, vec![0, 2], "{results:?}");
        let conn = open(&path).unwrap();
        assert_eq!(
            applied_migrations(&conn).unwrap(),
            vec!["t_001", "t_slow", "t_002"]
        );
        let rows: i64 = conn
            .query_row("SELECT COUNT(*) FROM slow", [], |r| r.get(0))
            .unwrap();
        assert_eq!(rows, 200_000);
    }

    #[test]
    fn a_held_write_lock_is_reported_as_busy() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("held.db");
        migrate(&mut open(&path).unwrap(), &[M1]).unwrap();
        let holder = open(&path).unwrap();
        holder.execute_batch("BEGIN IMMEDIATE").unwrap();
        let mut other = open(&path).unwrap();
        // The default wait of a connection is 10 s; the test does not wait that long.
        let timeout: i64 = other
            .query_row("PRAGMA busy_timeout", [], |r| r.get(0))
            .unwrap();
        assert_eq!(timeout, 10_000);
        other
            .busy_timeout(std::time::Duration::from_millis(50))
            .unwrap();
        let err = migrate(&mut other, &[M1, M2]).unwrap_err();
        match &err {
            Error::Sqlite(e) => assert!(is_busy(e), "{e}"),
            other => panic!("{other:?}"),
        }
        assert!(other.is_autocommit());
        // A reader is not blocked by the writer in WAL mode.
        let n: i64 = other
            .query_row("SELECT COUNT(*) FROM a", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 0);
        holder.execute_batch("COMMIT").unwrap();
        assert_eq!(migrate(&mut other, &[M1, M2]).unwrap(), vec!["t_002"]);
        // A current database takes no lock at all.
        holder.execute_batch("BEGIN IMMEDIATE").unwrap();
        assert!(migrate(&mut other, &[M1, M2]).unwrap().is_empty());
        holder.execute_batch("ROLLBACK").unwrap();
    }
}
