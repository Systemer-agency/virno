//! The guard triggers of a database. The static invariants of the data (a journal is only appended
//! to, a user is not deleted, a posted document is not deleted, a stored file does not change) are
//! triggers **generated** from the `mutability` of the [`store::table!`] declarations
//! (`Table::guard_triggers`: one template per kind, only `RAISE`, no logic). Nobody writes a
//! trigger by hand: `build` rejects a module's DDL with `CREATE TRIGGER` (D03), and this module is
//! the only place that sets them.
//!
//! * **A fresh database** gets them after its base schema ([`set`], called from the opening).
//! * **Around the DDL of a migration** ([`around_ddl`]): the triggers of the tables that the
//!   migration changes are dropped before its DDL and set again from the current declarations after
//!   it, because SQLite rewrites triggers on `RENAME COLUMN`, refuses `DROP COLUMN` of a column
//!   that a trigger names, and loses them in a 12-step table rebuild.
//! * **«Схема = оголошення»** ([`mismatches`]): the triggers in `sqlite_master` are exactly the
//!   generated ones: none missing, none changed, none extra (a hand-written one, a temporary one in
//!   `sqlite_temp_master`). The schema test and the integrity rule `engine.schema_guards_match`
//!   read it, so it detects a `DROP TRIGGER` made through `sqlite3`.
//!
//! `PRAGMA recursive_triggers=ON` on every connection of the program (`store::profile`) makes
//! `INSERT OR REPLACE` of an existing row hit the `no_delete` guard.

use rusqlite::Connection;
use store::table::{Table, Trigger};

use crate::platform::write_guard::platform_write;

/// The generated guard triggers of `tables`, by name.
pub fn expected(tables: &[Table]) -> Vec<Trigger> {
    // And the triggers of the text search of a table (`store::table::TextSearch`): generated too.
    let mut out: Vec<Trigger> = tables.iter().flat_map(Table::triggers).collect();
    // byte order: the database triggers are compared with those the schema gives.
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

/// A difference between the triggers of a database and the generated ones.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Mismatch {
    /// A generated trigger that the database lacks (dropped through `sqlite3`, or an old schema).
    Missing { name: String },
    /// A trigger with a generated name but different text.
    Changed { name: String },
    /// A trigger no declaration generates: hand-written, of an older program, temporary.
    Extra { name: String, table: String },
}

impl Mismatch {
    /// The message for the integrity rule and the test.
    pub fn message(&self) -> String {
        match self {
            Mismatch::Missing { name } => {
                format!("Захисного тригера «{name}» немає в базі: його видалено поза програмою")
            }
            Mismatch::Changed { name } => {
                format!("Захисний тригер «{name}» змінено поза програмою")
            }
            Mismatch::Extra { name, table } => format!(
                "Тригер «{name}» таблиці «{table}» не оголошено: тригери будує лише програма"
            ),
        }
    }
}

/// The text of a trigger with its spacing normalized, its literals as they are.
fn normal(sql: &str) -> String {
    store::schema::normalize(sql)
}

/// The triggers in a schema: `(name, table, sql)` from the schema catalog (the dialect layer,
/// [`store::triggers`]).
fn held(conn: &Connection) -> rusqlite::Result<Vec<(String, String, String)>> {
    store::triggers(conn)
}

/// Every difference between the database's triggers and those `tables` generate. `tables` is the
/// whole set of the application's declared tables, so any other trigger is extra.
pub fn mismatches(conn: &Connection, tables: &[Table]) -> rusqlite::Result<Vec<Mismatch>> {
    let expected = expected(tables);
    let held = held(conn)?;
    let mut out = Vec::new();
    for t in &expected {
        match held.iter().find(|(name, _, _)| *name == t.name) {
            None => out.push(Mismatch::Missing {
                name: t.name.clone(),
            }),
            Some((_, _, sql)) if normal(sql) != normal(&t.sql) => out.push(Mismatch::Changed {
                name: t.name.clone(),
            }),
            Some(_) => {}
        }
    }
    for (name, table, _) in &held {
        if !expected.iter().any(|t| t.name == *name) {
            out.push(Mismatch::Extra {
                name: name.clone(),
                table: table.clone(),
            });
        }
    }
    Ok(out)
}

/// Sets each generated trigger of `tables` that the database does not have as generated: creates a
/// missing one and replaces one with different text. Returns the number set.
pub fn set(conn: &Connection, tables: &[Table]) -> rusqlite::Result<usize> {
    let held = held(conn)?;
    let mut n = 0;
    for t in expected(tables) {
        let current = held.iter().find(|(name, _, _)| *name == t.name);
        if current.is_some_and(|(_, _, sql)| normal(sql) == normal(&t.sql)) {
            continue;
        }
        platform_write(|| {
            if current.is_some() {
                store::drop_trigger(conn, &t.name)?;
            }
            conn.execute_batch(&t.sql)
        })?;
        n += 1;
    }
    Ok(n)
}

/// Whether the database has any trigger. A database of the program always has its guards: one
/// without a trigger is a file taken in from outside, whose triggers were dropped
/// ([`store::drop_triggers_and_views`]), and the opening sets the schema again
/// (`App::restore_schema`).
pub fn any(conn: &Connection) -> rusqlite::Result<bool> {
    store::has_triggers(conn)
}

/// What [`drop_other`] dropped, by name.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Dropped {
    /// No declaration has a trigger of this name.
    pub extra: Vec<String>,
    /// A guard whose text is not the one of this build: of an earlier version, or changed outside
    /// the program.
    pub changed: Vec<String>,
}

/// Drops the triggers on `tables` that are not exactly what the declarations generate: such a
/// trigger would run its SQL inside the writes of the program. It comes before the first write of
/// an upgrade; [`set`] then makes the guards of this build. The triggers on other tables (of a
/// module this build lacks) stay.
pub fn drop_other(conn: &Connection, tables: &[Table]) -> rusqlite::Result<Dropped> {
    let expected = expected(tables);
    let mut dropped = Dropped::default();
    for (name, table, sql) in held(conn)? {
        // SQLite takes a name in any case of its letters. The index of a text search writes its
        // own tables, which no declaration names.
        let ours = tables.iter().any(|t| t.name().eq_ignore_ascii_case(&table))
            || store::table::TextSearch::is_object(&table.to_ascii_lowercase());
        let declared = expected.iter().find(|t| t.name == name);
        if !ours || declared.is_some_and(|t| normal(&t.sql) == normal(&sql)) {
            continue;
        }
        platform_write(|| store::drop_trigger(conn, &name))?;
        match declared {
            Some(_) => dropped.changed.push(name),
            None => dropped.extra.push(name),
        }
    }
    Ok(dropped)
}

/// Drops every trigger of `tables` (the generated ones and any other on them).
pub fn drop(conn: &Connection, tables: &[Table]) -> rusqlite::Result<()> {
    let names: Vec<&str> = tables.iter().map(Table::name).collect();
    for (name, table, _) in held(conn)? {
        if names.contains(&table.as_str()) {
            platform_write(|| store::drop_trigger(conn, &name))?;
        }
    }
    Ok(())
}

/// Runs the DDL `f` of a migration over `tables` between dropping their triggers and setting
/// them again from the current declarations. The DML of a migration runs after
/// it, with the triggers.
pub fn around_ddl<R>(
    conn: &Connection,
    tables: &[Table],
    f: impl FnOnce(&Connection) -> rusqlite::Result<R>,
) -> rusqlite::Result<R> {
    drop(conn, tables)?;
    let r = f(conn)?;
    set(conn, tables)?;
    Ok(r)
}

#[cfg(test)]
mod tests {
    use super::*;

    const JOURNAL: Table = store::table! {
        tier: Ledger, owner: core, entity: probe_journal,
        columns: { id: Integer [pk], text: Text },
        mutability: [AppendOnly],
        refusal: "Журнал не змінюється",
        writer: Ledger,
    };
    const FREE: Table = store::table! {
        tier: Primary, owner: core, entity: probe_free,
        columns: { id: Integer [pk] },
        writer: Settings,
    };

    /// A guard is the same whatever its spacing, and another one when a literal of it differs or
    /// when a space in it is not one of SQLite.
    #[test]
    fn the_spacing_of_a_guard_is_not_its_text() {
        let of = |then: &str| format!("CREATE TRIGGER g BEFORE DELETE ON t BEGIN {then}; END");
        let guard = of("SELECT RAISE(ABORT, 'a b')");
        assert_eq!(
            normal(&of("SELECT\n  RAISE(ABORT,  'a b')")),
            normal(&guard)
        );
        assert_ne!(normal(&of("SELECT RAISE(ABORT, 'a  b')")), normal(&guard));
        assert_ne!(
            normal(&of("SELECT\u{a0}RAISE(ABORT, 'a b')")),
            normal(&guard)
        );
    }

    fn base() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        for t in [JOURNAL, FREE] {
            for sql in t.ddl() {
                conn.execute_batch(&sql).unwrap();
            }
        }
        conn
    }

    #[test]
    fn the_frame_sets_drops_and_compares_the_guards() {
        let conn = base();
        let all = [JOURNAL, FREE];
        assert_eq!(mismatches(&conn, &all).unwrap().len(), 2, "both missing");
        assert_eq!(set(&conn, &all).unwrap(), 2);
        assert_eq!(set(&conn, &all).unwrap(), 0, "set twice — nothing to do");
        assert!(mismatches(&conn, &all).unwrap().is_empty());
        conn.execute_batch("DROP TRIGGER led_core_probe_journal__trg_no_update")
            .unwrap();
        conn.execute_batch(
            "CREATE TRIGGER pri_core_probe_free__trg_x BEFORE DELETE ON pri_core_probe_free \
             BEGIN SELECT 1; END",
        )
        .unwrap();
        conn.execute_batch(
            "CREATE TEMP TRIGGER sneaky AFTER INSERT ON pri_core_probe_free BEGIN SELECT 1; END",
        )
        .unwrap();
        let found = mismatches(&conn, &all).unwrap();
        assert_eq!(
            found,
            vec![
                Mismatch::Missing {
                    name: "led_core_probe_journal__trg_no_update".into()
                },
                Mismatch::Extra {
                    name: "pri_core_probe_free__trg_x".into(),
                    table: "pri_core_probe_free".into()
                },
                Mismatch::Extra {
                    name: "sneaky".into(),
                    table: "pri_core_probe_free".into()
                },
            ]
        );
        // A migration over the journal: its triggers are off for the DDL and back after it.
        around_ddl(&conn, &[JOURNAL], |c| {
            c.execute_batch("ALTER TABLE led_core_probe_journal RENAME COLUMN text TO body")?;
            c.execute_batch("ALTER TABLE led_core_probe_journal RENAME COLUMN body TO text")?;
            Ok(())
        })
        .unwrap();
        let held: Vec<String> = held(&conn)
            .unwrap()
            .into_iter()
            .filter(|(_, t, _)| t == "led_core_probe_journal")
            .map(|(n, _, _)| n)
            .collect();
        assert_eq!(
            held,
            [
                "led_core_probe_journal__trg_no_delete",
                "led_core_probe_journal__trg_no_update"
            ]
        );
    }
}
