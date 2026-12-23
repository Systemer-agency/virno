//! The catalog tables and their migrations. The catalog has its own ledger `sys_server_migrations`
//! (`store::migrate_service`) and no format epoch of the databases: it keeps no accounting data,
//! and a raised epoch must not make it unreadable. Every table is a [`store::table!`] declaration
//! that generates its DDL and guard triggers; a migration of the catalog is never folded (a catalog
//! outlives epochs). The tables follow the convention `<tier>_<owner>_<entity>`; a catalog of an
//! older program has them renamed when it is opened ([`super::legacy`]).

use store::Migration;

use super::admin::SetVia;
use super::bug_reports::BugReportStatus;
use super::daily::BackupStatus;
use super::journal::{Outcome, Via};

/// The migrations of the catalog, in order.
pub const MIGRATIONS: &[Migration] = &[
    Migration::base(INIT, SNAPSHOT, INIT_TABLES, ""),
    Migration::new(JOURNAL_GUARDS, ""),
    Migration::new(GUARD_ID, GUARD_OF_OLDER_VERSIONS),
    Migration::generated(JOBS_ID, GENERATED, GENERATED_PATH, &[JOBS]),
];

/// The snapshot of the first schema of the catalog ([`INIT`], `store::schema::Snapshot`): the
/// tables of [`INIT_TABLES`] as the released catalog has them (under the current names, which
/// [`super::legacy`] gives an older catalog). A fresh catalog takes them from here, not from the
/// current declarations, so it follows the same path as an older one. A later change is a
/// migration, generated if it is simple ([`GENERATED`]). The snapshot is frozen with the format of
/// epoch 9, by the same line (`engine::platform::schema::freeze`); until then it follows the
/// declarations of [`INIT_TABLES`] (`SCHEMA_UPDATE=1`).
pub const SNAPSHOT: &str = include_str!("catalog.txt");

/// The texts of the generated migrations of the catalog (`store::Migration::generated`).
pub const GENERATED: &str = include_str!("catalog.generated.sql");

/// [`GENERATED`] as a path relative to `ce/`.
pub const GENERATED_PATH: &str = "engine/crates/server/src/catalog/catalog.generated.sql";

/// Brings a catalog up to this program: the old names of the tables renamed
/// ([`super::legacy::convert`]), then the migrations.
pub fn migrate(conn: &mut rusqlite::Connection) -> store::Result<Vec<&'static str>> {
    super::legacy::convert(conn)?;
    let applied = store::migrate_service(conn, MIGRATIONS_TABLE, MIGRATIONS)?;
    // The guard triggers of the catalog, generated from the declarations. Several processes open
    // one catalog (the daily copy, `ledgerd` beside the CLI), so the catalog is read and a missing
    // guard is set under one write lock; otherwise two processes both find a guard missing and the
    // second fails to set it («already exists»). A process that finds the lock taken gets «busy»,
    // and `Catalog::open_file` tries again.
    store::with_immediate(conn, |c| {
        engine::platform::storage::guards::set(c, TABLES).map_err(store::Error::from)
    })?;
    Ok(applied)
}

/// The catalog tables, owned by `server`; the catalog has its own migrations ledger
/// ([`MIGRATIONS_TABLE`]).
pub const TABLES: &[store::table::Table] = &[
    MIGRATIONS_TABLE,
    GUARD,
    BASES,
    BUG_REPORTS,
    DAILY_BACKUPS,
    ADMINS,
    AUTH_FAILURES,
    JOURNAL,
    JOBS,
];
/// The applied migrations of the catalog.
pub const MIGRATIONS_TABLE: store::table::Table = store::table! {
    tier: System, owner: server, entity: migrations,
    columns: {
        id: Text [pk],
        applied_at: Text [default_expr("strftime('%Y-%m-%dT%H:%M:%fZ','now')")],
    },
};
/// The guard for older versions. An older program reads `_migrations` as the ledger of the catalog,
/// finds the migration [`GUARD_ID`] it does not know and refuses the catalog («створено новішою
/// версією програми») before writing anything. Without the guard it would take the catalog for a
/// new one and create its own tables beside ours.
pub const GUARD: store::table::Table = store::table! { guard_of_older_versions, owner: server };
/// The migration that creates [`GUARD`], and the id of its one row.
pub const GUARD_ID: &str = "catalog_003_guard_of_older_versions";
/// The registry of databases: who they are and where their files are. `name_key` is the name used
/// in comparisons (`crate::registry::name_key`): two databases never share a name.
pub const BASES: store::table::Table = store::table! {
    tier: Primary, owner: server, entity: bases,
    columns: {
        seq: Integer [pk],
        id: Text [unique],
        name: Text,
        name_key: Text [unique],
        location: Text,
        template: Text,
        template_year: Integer [null],
        created_at: Text,
        last_opened_at: Text [null],
        app_version_created: Text [default("")],
        schema_version: Text [null],
        seeding: Text [null],
    },
};
/// The delivery state of the bug report outbox (`crate::bug_report`); the report itself stays in
/// `bug-reports/<id>/` until it is delivered.
pub const BUG_REPORTS: store::table::Table = store::table! {
    tier: Primary, owner: server, entity: bug_reports,
    columns: {
        id: Text [pk],
        status: Text [open_codes(BugReportStatus)],
        attempts: Integer [default(0)],
        last_attempt: Text [null],
        last_error: Text [null],
        screenshot_url: Text [null],
        context_url: Text [null],
        issue_number: Integer [null],
        issue_url: Text [null],
        sent_at: Text [null],
    },
};
/// One daily copy mark per day for a database (or the catalog, `_catalog`), shared by every process
/// of the data directory. Times are the machine's local time, as in the names of the copies.
pub const DAILY_BACKUPS: store::table::Table = store::table! {
    tier: System, owner: server, entity: daily_backups,
    columns: {
        base_id: Text,
        day: Text,
        status: Text [open_codes(BackupStatus)],
        at: Text,
        file: Text [null],
        error: Text [null],
    },
    primary_key: [base_id, day],
};
/// The password of the server administrator: the hash (argon2id, a PHC string with its
/// salt), when and how it was set. One row at most.
pub const ADMINS: store::table::Table = store::table! {
    tier: Primary, owner: server, entity: admins,
    columns: {
        id: Integer [pk check("id = 1")],
        password_hash: Text,
        set_at: Text,
        set_via: Text [open_codes(SetVia)],
        set_from: Text [null],
    },
};
/// Failed attempts to enter the server administrator password, by network, with one count for every
/// process.
pub const AUTH_FAILURES: store::table::Table = store::table! {
    tier: System, owner: server, entity: auth_failures,
    columns: {
        peer: Text [pk],
        failures: Integer,
        first_at: Text,
        last_at: Text,
    },
};
/// The journal of server actions (`crate::catalog::journal`): a server action has no database user,
/// so the journal of a database does not fit it. It never holds a password. It is append-only: its
/// guard triggers are generated from the mutability.
pub const JOURNAL: store::table::Table = store::table! {
    tier: System, owner: server, entity: journal,
    columns: {
        id: Integer [pk],
        at: Text,
        action: Text,
        outcome: Text [open_codes(Outcome)],
        via: Text [open_codes(Via)],
        peer: Text [null],
        base_id: Text [null],
        base_name: Text [null],
        session_base: Text [null],
        user_id: Text [null],
        user_name: Text [null],
        details: Text [null],
    },
    mutability: [AppendOnly],
    refusal: "журнал серверних дій не змінюється",
};
/// The databases with unfinished service tasks: **a hint**, the truth is `sys_core_jobs` of the
/// database (atomic with the step). A service write of the catalog writes it right after a step
/// commits; opening a database and starting the queue reconcile it with the database.
pub const JOBS: store::table::Table = store::table! {
    tier: System, owner: server, entity: jobs,
    columns: {
        base_id: Text,
        job_id: Text,
        state: Text,
    },
    primary_key: [base_id, job_id],
};

/// The tables of the first catalog migration ([`INIT`]).
pub const INIT_TABLES: &[store::table::Table] = &[
    BASES,
    BUG_REPORTS,
    DAILY_BACKUPS,
    ADMINS,
    AUTH_FAILURES,
    JOURNAL,
];

/// The id of the first catalog migration: the tables as the snapshot [`SNAPSHOT`] holds them.
pub const INIT: &str = "catalog_001_init";

/// An empty migration, kept by its id: a catalog that applied it (when it set the triggers of
/// [`JOURNAL`] by hand) must find it known. The guard triggers are generated from the declarations
/// and set by [`migrate`].
pub const JOURNAL_GUARDS: &str = "catalog_002_journal_guards";

/// The guard for older versions: a table shaped like the ledger of an older program, with the row
/// of this very migration (an id no older program knows). `IF NOT EXISTS`: a catalog of an earlier
/// build of epoch 9 that an older program opened already has its `_migrations`
/// ([`super::legacy::convert`] leaves only this row there). This table is outside the convention
/// and has no declaration of its columns: its SQL is that of the older programs, not ours.
const GUARD_OF_OLDER_VERSIONS: &str = r"
CREATE TABLE IF NOT EXISTS _migrations (
    id         TEXT PRIMARY KEY,
    applied_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ','now'))
);
INSERT INTO _migrations(id) VALUES ('catalog_003_guard_of_older_versions') ON CONFLICT (id) DO NOTHING;
";

/// The id of the migration that creates the table of service task hints ([`JOBS`]).
pub const JOBS_ID: &str = "catalog_004_jobs";

#[cfg(test)]
mod tests {
    use super::*;

    /// The tables of a fresh catalog are exactly [`TABLES`], each named `<tier>_server_<entity>`
    /// by its declaration, every index and trigger named after its table.
    #[test]
    fn the_tables_of_a_fresh_catalog_are_exactly_the_declared_ones_named_by_the_rule() {
        use std::collections::BTreeSet;
        use store::table::{Object, Table, object_table};
        let mut conn = store::open_in_memory().unwrap();
        migrate(&mut conn).unwrap();
        let mut stmt = conn
            .prepare(
                "SELECT type, name, tbl_name FROM sqlite_master WHERE name NOT LIKE 'sqlite_%'",
            )
            .unwrap();
        let objects: Vec<(String, String, String)> = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        let in_catalog: BTreeSet<&str> = objects
            .iter()
            .filter(|o| o.0 == "table")
            .map(|o| o.1.as_str())
            .collect();
        let declared: BTreeSet<&str> = TABLES.iter().map(Table::name).collect();
        assert_eq!(in_catalog, declared);
        for t in TABLES {
            assert_eq!(t.owner(), "server", "{}", t.name());
            if t.is_guard() {
                // The one declaration that breaks the naming rule: the guard for older versions.
                assert_eq!(t.name(), store::table::GUARD_NAME);
                continue;
            }
            assert_eq!(
                Table::parse(t.name()),
                Some((t.tier(), t.owner(), t.entity())),
                "{}",
                t.name()
            );
        }
        for (kind, name, table) in &objects {
            let object = match kind.as_str() {
                "index" => Object::Index,
                "trigger" => Object::Trigger,
                _ => continue,
            };
            assert_eq!(
                object_table(name, object).map(|(t, _)| t),
                Some(table.as_str()),
                "{kind} {name} on {table}"
            );
        }
    }

    /// An older program reads `_migrations` as its ledger: in a fresh catalog it holds only the
    /// guard migration, which no older program knows (it knew `catalog_001_init`).
    #[test]
    fn a_fresh_catalog_keeps_the_guard_for_older_versions() {
        let mut conn = store::open_in_memory().unwrap();
        migrate(&mut conn).unwrap();
        let ids: Vec<String> = conn
            .prepare("SELECT id FROM _migrations ORDER BY rowid")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert_eq!(ids, [GUARD_ID]);
        // opening again changes nothing
        migrate(&mut conn).unwrap();
        let n: i64 = conn
            .query_row("SELECT count(*) FROM _migrations", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 1);
    }

    #[test]
    fn the_journal_is_only_added_to() {
        let mut conn = store::open_in_memory().unwrap();
        migrate(&mut conn).unwrap();
        conn.execute(
            "INSERT INTO sys_server_journal(at, action, outcome, via) VALUES ('t', 'X', 'DONE', 'START')",
            [],
        )
        .unwrap();
        let update = conn
            .execute("UPDATE sys_server_journal SET action = 'Y'", [])
            .unwrap_err();
        assert!(update.to_string().contains("не змінюється"), "{update}");
        let delete = conn
            .execute("DELETE FROM sys_server_journal", [])
            .unwrap_err();
        assert!(delete.to_string().contains("не змінюється"), "{delete}");
    }

    /// Once the format of epoch 9 is frozen, `catalog.txt` is the text of that release.
    #[test]
    fn the_snapshot_of_the_catalog_is_the_text_the_freeze_pinned() {
        if let Some(f) = engine::platform::schema::freeze().expect("schema/e9.freeze") {
            assert_eq!(
                engine::platform::schema::sha256(SNAPSHOT),
                f.catalog,
                "catalog.txt: знімок заморожено релізом {} — зміна схеми каталогу після нього є \
                 міграцією (Migration::generated для простої зміни), а не правкою знімка",
                f.tag
            );
        }
    }
}
