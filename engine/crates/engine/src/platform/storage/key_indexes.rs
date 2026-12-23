//! The search key indexes of documents and cards. Every `#[field(key)]` on a header field of the
//! modules is a partial index of `pri_core_documents` generated from the metadata
//! ([`store::keys::DocHeaderKey`], [`crate::App::doc_header_keys`]), and every one on a data field
//! of a catalog is a partial index of `pri_core_catalog_items` ([`store::keys::CardFieldKey`],
//! [`crate::App::card_field_keys`]). SQLite updates them in the same statement that writes the row,
//! so the key is visible inside the write transaction with no code, on every write path.
//!
//! They are part of the schema, not derived data (`derived clear` does not touch them), and the
//! opening routine is the only place that sets them, as with the guard triggers
//! ([`super::guards`]). After the migrations of every opening ([`set`]) it creates a missing index,
//! rebuilds one with different text (the types of a key changed) and drops one that no key declares
//! any more (from an older program). A key added by a new version of the program is an index built
//! on the first opening, so the database format does not change. «Схема = оголошення»
//! ([`mismatches`]): the `__ix_k_*` indexes of documents and cards are exactly these and the keys
//! of the `table!` declarations.

use rusqlite::Connection;

use crate::app::App;
use crate::platform::storage::{Table, tables};
use crate::platform::write_guard::platform_write;

/// The tables with the indexes of the keys and the prefixes of their names.
const KEYED: [(&Table, &str); 2] = [
    (&tables::DOCUMENTS, "pri_core_documents__ix_k_"),
    (&tables::CATALOG_ITEMS, "pri_core_catalog_items__ix_k_"),
];

/// The generated key indexes of `app` on `table` as `(name, DDL)`, sorted by name.
pub fn expected_of(app: &App, table: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = if table == store::keys::DOCUMENTS_TABLE {
        app.doc_header_keys()
            .iter()
            .map(|k| (k.index_name(), k.ddl()))
            .collect()
    } else if table == store::keys::CARDS_TABLE {
        app.card_field_keys()
            .iter()
            .map(|k| (k.index_name(), k.ddl()))
            .collect()
    } else {
        Vec::new()
    };
    out.sort();
    out
}

/// The generated key indexes of `app` (documents and cards) as `(name, DDL)`.
pub fn expected(app: &App) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = KEYED
        .iter()
        .flat_map(|(t, _)| expected_of(app, t.name()))
        .collect();
    out.sort();
    out
}

/// The names of the `__ix_k_*` indexes that the `table!` declarations hold (the unique key of a
/// cash order number, the ЄДРПОУ and РНОКПП codes of the cards). The program must not drop them.
pub fn declared() -> Vec<String> {
    KEYED
        .iter()
        .flat_map(|(t, prefix)| {
            t.indexes()
                .iter()
                .map(|ix| t.index(ix.what()))
                .filter(move |n| n.starts_with(prefix))
        })
        .collect()
}

/// The `__ix_k_*` key indexes the database has, as `(name, sql)`.
fn held(conn: &Connection) -> rusqlite::Result<Vec<(String, String)>> {
    let declared = declared();
    let mut out = Vec::new();
    for (t, prefix) in KEYED {
        out.extend(
            store::keys::held_indexes(conn, t.name(), prefix)?
                .into_iter()
                .filter(|(n, _)| !declared.contains(n)),
        );
    }
    Ok(out)
}

fn normal(sql: &str) -> String {
    store::schema::normalize(&sql.replace("IF NOT EXISTS ", ""))
}

/// A difference between the key indexes of a database and the generated ones.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Mismatch {
    /// A key with no index in the database (dropped through `sqlite3`).
    Missing { name: String },
    /// A key index with different text.
    Changed { name: String },
    /// A key index that no declaration has.
    Extra { name: String },
}

impl Mismatch {
    /// The message for the integrity rule and the test.
    pub fn message(&self) -> String {
        match self {
            Mismatch::Missing { name } => {
                format!("Індексу ключа «{name}» немає в базі: його видалено поза програмою")
            }
            Mismatch::Changed { name } => format!("Індекс ключа «{name}» змінено поза програмою"),
            Mismatch::Extra { name } => {
                format!("Індекс «{name}» не оголошено: індекси ключів будує лише програма")
            }
        }
    }
}

/// The differences between the key indexes of `conn` and those of `app`.
pub fn mismatches(conn: &Connection, app: &App) -> rusqlite::Result<Vec<Mismatch>> {
    let expected = expected(app);
    let held = held(conn)?;
    let mut out = Vec::new();
    for (name, ddl) in &expected {
        match held.iter().find(|(n, _)| n == name) {
            None => out.push(Mismatch::Missing { name: name.clone() }),
            Some((_, sql)) if normal(sql) != normal(ddl) => {
                out.push(Mismatch::Changed { name: name.clone() })
            }
            Some(_) => {}
        }
    }
    for (name, _) in &held {
        if !expected.iter().any(|(n, _)| n == name) {
            out.push(Mismatch::Extra { name: name.clone() });
        }
    }
    Ok(out)
}

/// Brings the key indexes of `conn` in line with `app`: creates a missing one, rebuilds one with
/// different text and drops one that no key declares. Returns the number changed.
pub fn set(conn: &Connection, app: &App) -> rusqlite::Result<usize> {
    let expected = expected(app);
    let held = held(conn)?;
    let mut n = 0;
    for (name, ddl) in &expected {
        let rebuild = match held.iter().find(|(h, _)| h == name) {
            None => false,
            Some((_, sql)) if normal(sql) == normal(ddl) => continue,
            Some(_) => true,
        };
        platform_write(|| {
            if rebuild {
                conn.execute_batch(&format!("DROP INDEX {name}"))?;
            }
            conn.execute_batch(ddl)
        })?;
        n += 1;
    }
    for (name, _) in &held {
        if !expected.iter().any(|(e, _)| e == name) {
            platform_write(|| conn.execute_batch(&format!("DROP INDEX {name}")))?;
            n += 1;
        }
    }
    Ok(n)
}
