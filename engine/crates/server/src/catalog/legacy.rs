//! The table names of a catalog from before the convention `<tier>_<owner>_<entity>`. A catalog
//! keeps the registry of databases, the administrator password and the server journal, so it is not
//! created anew like a database of a new epoch: opening it renames the tables of an older program
//! in place ([`convert`]), under the exclusive lock, before the migrations. The names here are the
//! old ones on purpose.

use rusqlite::Connection;
use store::table::Table;

use super::schema;

/// The old names of the catalog tables, except its ledger (which is now the guard).
const OLDER_TABLES: &[&str] = &[
    "bases",
    "bug_reports",
    "daily_backups",
    "server_admin",
    "server_failures",
    "server_journal",
];

/// Each catalog table's old name and its current declaration.
const TABLES: &[(&str, Table)] = &[
    (store::LEGACY_LEDGER, schema::MIGRATIONS_TABLE),
    (OLDER_TABLES[0], schema::BASES),
    (OLDER_TABLES[1], schema::BUG_REPORTS),
    (OLDER_TABLES[2], schema::DAILY_BACKUPS),
    (OLDER_TABLES[3], schema::ADMINS),
    (OLDER_TABLES[4], schema::AUTH_FAILURES),
    (OLDER_TABLES[5], schema::JOURNAL),
];

/// The triggers of the journal under their old names: dropped, the migration
/// `catalog_002_journal_guards` creates them under the names of the convention.
const TRIGGERS: &[&str] = &["server_journal_no_update", "server_journal_no_delete"];

/// Whether the catalog belongs to an older program: it has its ledger under the old name and no
/// ledger of this program. A catalog of this program keeps `_migrations` too, as the guard for
/// older versions ([`schema::GUARD`]), so the old name alone says nothing.
fn is_legacy(conn: &Connection) -> store::Result<bool> {
    Ok(store::old_table_exists(conn, store::LEGACY_LEDGER)?
        && !store::table_exists(conn, schema::MIGRATIONS_TABLE)?)
}

/// The tables under the old names that sit beside the tables of this program (except the ledger,
/// which is the guard): a program older than the guard took the catalog for a new one and created
/// its own.
fn beside(conn: &Connection) -> store::Result<Vec<&'static str>> {
    let mut out = Vec::new();
    for old in OLDER_TABLES {
        if store::old_table_exists(conn, old)? {
            out.push(*old);
        }
    }
    Ok(out)
}

/// Renames the tables to the names this program uses, under the exclusive lock; a catalog of this
/// program is left as it is, without the lock. Idempotent: a process that waited for the lock sees
/// the names converted and does nothing.
///
/// * A catalog of an older program: its tables are renamed and its old journal triggers dropped;
///   the guard migration then creates `_migrations` again.
/// * A catalog of this program with the tables of an older program beside them (an older version
///   opened it before the guard): empty tables are dropped and the ledger keeps only the guard. If
///   they hold rows, the catalog is refused with the reason ([`store::Error::Refused`]): the rows
///   of the older program are not merged by guesswork.
pub fn convert(conn: &mut Connection) -> store::Result<()> {
    if !is_legacy(conn)? && beside(conn)?.is_empty() {
        return Ok(());
    }
    store::with_exclusive(conn, |conn| {
        if is_legacy(conn)? {
            for (old, table) in TABLES {
                if store::old_table_exists(conn, old)? {
                    conn.execute_batch(&format!(
                        "ALTER TABLE \"{old}\" RENAME TO {}",
                        table.name()
                    ))?;
                }
            }
            for trigger in TRIGGERS {
                conn.execute_batch(&format!("DROP TRIGGER IF EXISTS \"{trigger}\""))?;
            }
            return Ok(());
        }
        if beside(conn)?.is_empty() {
            return Ok(());
        }
        let mut filled = Vec::new();
        for older in OLDER_TABLES {
            if !store::old_table_exists(conn, older)? {
                continue;
            }
            let n: i64 = conn.query_row(&format!("SELECT count(*) FROM \"{older}\""), [], |r| {
                r.get(0)
            })?;
            if n > 0 {
                filled.push(format!("{older} ({n})"));
            }
        }
        if !filled.is_empty() {
            return Err(store::Error::Refused(format!(
                "Службову базу теки даних відкривала старіша версія chekchek і записала в неї свої таблиці: {}. Ця версія не зливає їх навмання. Відкрийте теку тією версією, яка її оновлювала, або перейменуйте файл каталогу (catalog.db): програма збере каталог з файлів баз заново",
                filled.join(", ")
            )));
        }
        for older in OLDER_TABLES {
            conn.execute_batch(&format!("DROP TABLE IF EXISTS \"{older}\""))?;
        }
        for trigger in TRIGGERS {
            conn.execute_batch(&format!("DROP TRIGGER IF EXISTS \"{trigger}\""))?;
        }
        // The older program's ledger inside the guard: only the guard's row stays.
        conn.execute(
            &format!("DELETE FROM \"{}\" WHERE id <> ?1", store::LEGACY_LEDGER),
            [schema::GUARD_ID],
        )?;
        conn.execute(
            &format!(
                "INSERT INTO \"{}\"(id) VALUES (?1) ON CONFLICT (id) DO NOTHING",
                store::LEGACY_LEDGER
            ),
            [schema::GUARD_ID],
        )?;
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The schema an older program created (the catalog of 0.21–0.22), with a row in each table
    /// that matters.
    const OLD: &str = r"
        CREATE TABLE _migrations (id TEXT PRIMARY KEY, applied_at TEXT NOT NULL DEFAULT 'x');
        INSERT INTO _migrations(id) VALUES ('catalog_001_init');
        CREATE TABLE bases (seq INTEGER PRIMARY KEY, id TEXT NOT NULL UNIQUE, name TEXT NOT NULL,
            name_key TEXT NOT NULL UNIQUE, location TEXT NOT NULL, template TEXT NOT NULL,
            template_year INTEGER, created_at TEXT NOT NULL, last_opened_at TEXT,
            app_version_created TEXT NOT NULL DEFAULT '', schema_version TEXT, seeding TEXT);
        INSERT INTO bases(id, name, name_key, location, template, created_at)
            VALUES ('b1', 'Перша', 'перша', 'bases/b1', 'EMPTY', 't');
        CREATE TABLE bug_reports (id TEXT PRIMARY KEY, status TEXT NOT NULL, attempts INTEGER NOT NULL DEFAULT 0,
            last_attempt TEXT, last_error TEXT, screenshot_url TEXT, context_url TEXT,
            issue_number INTEGER, issue_url TEXT, sent_at TEXT);
        CREATE TABLE daily_backups (base_id TEXT NOT NULL, day TEXT NOT NULL, status TEXT NOT NULL,
            at TEXT NOT NULL, file TEXT, error TEXT, PRIMARY KEY (base_id, day));
        CREATE TABLE server_admin (id INTEGER PRIMARY KEY CHECK (id = 1), password_hash TEXT NOT NULL,
            set_at TEXT NOT NULL, set_via TEXT NOT NULL, set_from TEXT);
        CREATE TABLE server_failures (peer TEXT PRIMARY KEY, failures INTEGER NOT NULL,
            first_at TEXT NOT NULL, last_at TEXT NOT NULL);
        CREATE TABLE server_journal (id INTEGER PRIMARY KEY, at TEXT NOT NULL, action TEXT NOT NULL,
            outcome TEXT NOT NULL, via TEXT NOT NULL, peer TEXT, base_id TEXT, base_name TEXT,
            session_base TEXT, user_id TEXT, user_name TEXT, details TEXT);
        INSERT INTO server_journal(at, action, outcome, via) VALUES ('t', 'X', 'DONE', 'START');
        CREATE TRIGGER server_journal_no_update BEFORE UPDATE ON server_journal
        BEGIN SELECT RAISE(ABORT, 'журнал серверних дій не змінюється'); END;
        CREATE TRIGGER server_journal_no_delete BEFORE DELETE ON server_journal
        BEGIN SELECT RAISE(ABORT, 'журнал серверних дій не змінюється'); END;
    ";

    fn objects(conn: &Connection) -> Vec<String> {
        let mut stmt = conn
            .prepare(
                "SELECT type || ' ' || name FROM sqlite_master WHERE name NOT LIKE 'sqlite_%' \
                 AND type IN ('table', 'trigger') ORDER BY 1",
            )
            .unwrap();
        stmt.query_map([], |r| r.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap()
    }

    /// A catalog of an older program keeps its rows under the new names, its journal stays
    /// append-only, and a fresh catalog has exactly the same tables and triggers.
    #[test]
    fn an_older_catalog_keeps_its_rows_under_the_new_names() {
        let mut old = store::open_in_memory().unwrap();
        old.execute_batch(OLD).unwrap();
        schema::migrate(&mut old).unwrap();
        let mut fresh = store::open_in_memory().unwrap();
        schema::migrate(&mut fresh).unwrap();
        assert_eq!(objects(&old), objects(&fresh));
        for o in objects(&fresh) {
            let name = o.split_once(' ').unwrap().1;
            assert!(
                Table::parse(name).is_some()
                    || name == store::table::GUARD_NAME
                    || store::table::object_table(name, store::table::Object::Trigger).is_some(),
                "{name}"
            );
        }
        let name: String = old
            .query_row(
                "SELECT name FROM pri_server_bases WHERE id = 'b1'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(name, "Перша");
        assert!(
            old.execute("DELETE FROM sys_server_journal", [])
                .unwrap_err()
                .to_string()
                .contains("журнал серверних дій не змінюється")
        );
        // The second opening does nothing.
        schema::migrate(&mut old).unwrap();
        assert_eq!(objects(&old), objects(&fresh));
    }

    /// What an older program creates in a catalog it takes for a new one: its `INIT` under the
    /// old names (and its ledger with `catalog_001_init`), all empty.
    const OLDER_BESIDE: &str = r"
        CREATE TABLE IF NOT EXISTS _migrations (id TEXT PRIMARY KEY, applied_at TEXT NOT NULL DEFAULT 'x');
        INSERT INTO _migrations(id) VALUES ('catalog_001_init');
        CREATE TABLE bases (seq INTEGER PRIMARY KEY, id TEXT NOT NULL UNIQUE, name TEXT NOT NULL);
        CREATE TABLE bug_reports (id TEXT PRIMARY KEY);
        CREATE TABLE daily_backups (base_id TEXT NOT NULL, day TEXT NOT NULL);
        CREATE TABLE server_admin (id INTEGER PRIMARY KEY);
        CREATE TABLE server_failures (peer TEXT PRIMARY KEY);
        CREATE TABLE server_journal (id INTEGER PRIMARY KEY, at TEXT);
        CREATE TRIGGER server_journal_no_delete BEFORE DELETE ON server_journal
        BEGIN SELECT RAISE(ABORT, 'x'); END;
    ";

    /// A catalog of this program that an older version opened (before the guard) and wrote its
    /// empty tables into opens again: they are dropped and the guard stays.
    #[test]
    fn the_empty_tables_of_an_older_program_beside_are_dropped() {
        let mut old = store::open_in_memory().unwrap();
        old.execute_batch(OLD).unwrap();
        schema::migrate(&mut old).unwrap();
        // Without the guard: an older program that took the catalog for a new one.
        old.execute_batch("DROP TABLE _migrations").unwrap();
        old.execute_batch(OLDER_BESIDE).unwrap();
        schema::migrate(&mut old).unwrap();
        let mut fresh = store::open_in_memory().unwrap();
        schema::migrate(&mut fresh).unwrap();
        assert_eq!(objects(&old), objects(&fresh));
        let ids: Vec<String> = old
            .prepare("SELECT id FROM _migrations")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert_eq!(ids, [schema::GUARD_ID]);
        // The rows of this program stay.
        let n: i64 = old
            .query_row("SELECT count(*) FROM pri_server_bases", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 1);
    }

    /// The same with rows an older program wrote: refused with the reason, nothing changed.
    #[test]
    fn the_tables_of_an_older_program_with_rows_are_refused_with_the_reason() {
        let mut old = store::open_in_memory().unwrap();
        schema::migrate(&mut old).unwrap();
        old.execute_batch("DROP TABLE _migrations").unwrap();
        old.execute_batch(OLDER_BESIDE).unwrap();
        old.execute_batch("INSERT INTO bases(id, name) VALUES ('b2', 'Друга')")
            .unwrap();
        let before = objects(&old);
        let err = schema::migrate(&mut old).unwrap_err();
        assert!(matches!(err, store::Error::Refused(_)), "{err:?}");
        let text = err.to_string();
        assert!(
            text.contains("старіша версія") && text.contains("bases (1)"),
            "{text}"
        );
        assert_eq!(objects(&old), before);
    }
}
