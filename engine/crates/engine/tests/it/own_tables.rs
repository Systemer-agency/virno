//! A module's own tables are read-only through [`PostingReads::own_tables`]. `query_only` guards
//! them only during a posting, while a `ReadCtx` and a `WriteCtx` are `PostingReads` too, so a
//! posting helper called from a use case could write through them. A statement that changes data is
//! rejected before it runs, whatever context the reads come from.

use engine::PostingReads;
use engine::testing::TestApp;

/// A database with a module-like table `pri_test_notes` holding one row.
fn app() -> TestApp {
    let t = TestApp::new();
    engine::testing::unguarded(|| {
        t.conn.execute_batch(
            "CREATE TABLE pri_test_notes (id INTEGER PRIMARY KEY, text TEXT NOT NULL);
             INSERT INTO pri_test_notes (text) VALUES ('first');",
        )
    })
    .unwrap();
    t
}

/// Runs `sql` through the own tables of `r`, as a posting helper would; returns the error as text.
fn through_own_tables(r: &dyn PostingReads, sql: &str) -> Result<bool, String> {
    r.own_tables()
        .prepare_cached(sql)
        .map_err(|e| e.to_string())
        .and_then(|mut s| s.exists([]).map_err(|e| e.to_string()))
}

fn notes(t: &TestApp) -> Vec<String> {
    let mut s = t
        .conn
        .prepare("SELECT text FROM pri_test_notes ORDER BY id")
        .unwrap();
    s.query_map([], |r| r.get(0))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap()
}

#[test]
fn a_helper_called_from_a_use_case_cannot_write_through_the_own_tables() {
    let mut t = app();
    let tried = t.write(|ctx| {
        Ok([
            "DELETE FROM pri_test_notes",
            "UPDATE pri_test_notes SET text = 'changed'",
            "INSERT INTO pri_test_notes (text) VALUES ('added')",
        ]
        .map(|sql| (sql, through_own_tables(&*ctx, sql))))
    });
    for (sql, result) in tried {
        assert!(
            result.is_err(),
            "{sql}: the statement ran through own_tables(): {result:?}"
        );
    }
    assert_eq!(notes(&t), ["first"], "the own tables were changed");
}

#[test]
fn the_own_tables_are_read_as_before() {
    let t = app();
    let found = t.read(|ctx| {
        let r: &dyn PostingReads = ctx;
        let text: String = r
            .own_tables()
            .prepare_cached("SELECT text FROM pri_test_notes WHERE id = ?1")?
            .query_row([1], |row| row.get(0))?;
        let all: Vec<String> = r
            .own_tables()
            .prepare_cached("SELECT text FROM pri_test_notes ORDER BY id")?
            .query_map([], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        Ok((
            text,
            all,
            through_own_tables(r, "SELECT 1 FROM pri_test_notes"),
        ))
    });
    assert_eq!(
        found,
        ("first".to_string(), vec!["first".to_string()], Ok(true))
    );
}

#[test]
fn a_statement_that_changes_the_connection_is_refused_as_internal() {
    let t = app();
    let user_version = |t: &TestApp| -> i64 {
        t.conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap()
    };
    let before = user_version(&t);
    let refused = t.read(|ctx| {
        let r: &dyn PostingReads = ctx;
        Ok([
            "DELETE FROM pri_test_notes",
            // These are «read-only» for SQLite, but each changes the connection: a posting's
            // `query_only`, the database header, a savepoint, another database.
            "PRAGMA query_only = 0",
            "PRAGMA user_version = 99",
            "SAVEPOINT own_tables",
            "ATTACH DATABASE ':memory:' AS other",
        ]
        .map(|sql| (sql, r.own_tables().prepare_cached(sql).err())))
    });
    for (sql, e) in refused {
        assert!(
            matches!(&e, Some(engine::Error::Internal(m)) if m.contains(sql)),
            "{sql}: {e:?}"
        );
    }
    assert_eq!(user_version(&t), before);
    assert_eq!(notes(&t), ["first"]);
}
