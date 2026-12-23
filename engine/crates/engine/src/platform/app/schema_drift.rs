//! Compares a database's tables with the tables its applied migrations create in this build
//! ([`App::schema_drift`]). Until the epoch 9 format is frozen (`platform::schema::freeze` is
//! `None`), a base migration takes its tables from the snapshot regenerated from the declarations,
//! so a table change goes into the same migration id. A database made by an earlier test build of
//! the epoch therefore has ids this build knows and that build's tables (0.22.0 databases: no
//! `sys_core_modules`, no `author` in the books). The rule «no migrations inside the epoch until
//! the freeze» leaves such a database as it is: it is rejected before anything is written
//! (`store::Error::EarlierTestBuild`), and the difference goes to the server journal. After the
//! freeze a release changes a table only by a new migration, so the same difference means a build
//! between releases whose migration was edited before release, or a database changed outside the
//! program, and it is rejected the same way.
//!
//! The expected tables are found by running the applied migrations that this build knows, in its
//! order, in an in-memory database (the path a database of this build took) and reading them back
//! (`store::schema::Snapshot`), once per set of applied migrations. Compared are the declared
//! tables that a migration creates, without derived tables (opening recreates every derived table
//! from its declaration, `storage::tiers::recreate`) and without indexes and triggers (opening sets
//! the guards and key indexes itself).

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

use rusqlite::Connection;
use store::Migration;
use store::schema::Snapshot;

use super::App;
use crate::error::Result;

/// The tables the applied migrations create, keyed by their ids in build order: computed once per
/// set (opening a database that is not current asks several times).
#[derive(Debug, Default)]
pub(crate) struct ExpectedSchemas(Mutex<HashMap<Vec<&'static str>, Arc<Snapshot>>>);

impl App {
    /// How the database's tables differ from those its applied migrations create in this build
    /// (`Snapshot::difference`, the database first). `None` if the tables are the same, the
    /// database is new, or the expected tables could not be computed (opening goes on and reports
    /// its own failure). Read-only.
    pub fn schema_drift(&self, conn: &Connection) -> Result<Option<String>> {
        let applied: HashSet<String> = store::applied_migrations(conn)?.into_iter().collect();
        let known: Vec<Migration> = self
            .migrations
            .iter()
            .filter(|m| applied.contains(m.id))
            .copied()
            .collect();
        if known.is_empty() {
            return Ok(None);
        }
        let expected = match self.expected_schema(&known) {
            Ok(s) => s,
            Err(e) => {
                tracing::warn!("очікувані таблиці бази не обчислено, базу не звірено: {e}");
                return Ok(None);
            }
        };
        let derived: HashSet<&str> = self
            .tables_of(crate::platform::storage::Tier::Derived)
            .map(|t| t.name())
            .collect();
        // A declared table the opening makes itself (the ledger of the seeders) is not expected.
        let names: Vec<&str> = self
            .tables
            .iter()
            .map(|d| d.table.name())
            .filter(|n| !derived.contains(n))
            .filter(|n| expected.get(store::schema::Kind::Table, n).is_some())
            .collect();
        let held = Snapshot::of(conn)?.tables_named(&names);
        let diff = held.difference(&expected.tables_named(&names));
        Ok((!diff.is_empty()).then_some(diff))
    }

    /// The schema that `known` creates in a new in-memory database.
    fn expected_schema(&self, known: &[Migration]) -> Result<Arc<Snapshot>> {
        let key: Vec<&'static str> = known.iter().map(|m| m.id).collect();
        let mut cache = self
            .expected_schemas
            .0
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        if let Some(s) = cache.get(&key) {
            return Ok(Arc::clone(s));
        }
        let mut scratch = store::open_in_memory()?;
        // A migration that converts data may call the helpers of SQL.
        store::profile::install_functions(&scratch, crate::catalog::SQL_FUNCTIONS)?;
        store::migrate(&mut scratch, known)?;
        let snapshot = Arc::new(Snapshot::of(&scratch)?);
        cache.insert(key, Arc::clone(&snapshot));
        Ok(snapshot)
    }
}

#[cfg(test)]
mod tests {
    use crate::platform::app::App;
    use crate::platform::write_guard::platform_write;

    /// The engine with its in-memory database.
    fn opened() -> (std::sync::Arc<App>, rusqlite::Connection) {
        let t = crate::testing::TestApp::new();
        (t.app, t.conn)
    }

    /// A database this build made has the tables its migrations create: there is no difference, and
    /// opening it again (another build, a forgotten revision) is not rejected.
    #[test]
    fn a_base_of_this_build_has_no_difference() {
        let (app, conn) = opened();
        assert_eq!(app.schema_drift(&conn).expect("read"), None);
        crate::platform::base_meta::forget_revision(&conn).expect("forget");
        assert!(!app.is_current(&conn).expect("not refused"));
    }

    /// A table from the migrations that the database lacks, or a column not in the migrations'
    /// table: the difference names them, and the database is rejected before anything is written
    /// (`store::Error::EarlierTestBuild`, whose user-facing text omits the difference).
    #[test]
    fn a_base_of_an_earlier_build_is_told_by_its_tables() {
        let (app, conn) = opened();
        platform_write(|| {
            conn.execute_batch(
                "DROP TABLE sys_core_modules;
                 ALTER TABLE pri_core_users ADD COLUMN gone_later TEXT;",
            )
        })
        .expect("an earlier schema");
        let diff = app
            .schema_drift(&conn)
            .expect("read")
            .expect("a difference");
        assert!(diff.contains("+ table sys_core_modules"), "{diff}");
        assert!(diff.contains("~ table pri_core_users"), "{diff}");
        assert!(diff.contains("- gone_later TEXT"), "{diff}");
        crate::platform::base_meta::forget_revision(&conn).expect("forget");
        let refused = app.is_current(&conn).expect_err("refused");
        assert_eq!(refused.code(), 1006);
        let text = refused.to_string();
        assert_eq!(text, store::Error::EarlierTestBuild.to_string());
        assert!(!text.contains("sys_core"), "{text}");
    }

    /// Every opening recreates a derived table from its declaration, so its shape in the database
    /// is not compared.
    #[test]
    fn a_derived_table_is_not_compared() {
        let (app, conn) = opened();
        let derived = app
            .tables_of(crate::platform::storage::Tier::Derived)
            .find(|t| t.has_columns())
            .expect("a derived table")
            .name();
        platform_write(|| {
            conn.execute_batch(&format!("ALTER TABLE {derived} ADD COLUMN older TEXT"))
        })
        .expect("alter");
        assert_eq!(app.schema_drift(&conn).expect("read"), None);
    }
}
