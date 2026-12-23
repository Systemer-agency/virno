//! Only the write API of the platform writes the core tables (`engine::platform::write_guard`):
//! module code that writes them with raw SQL fails with a clear error, its own tables stay free,
//! and module code cannot reuse the statements of the write API.

use std::time::Instant;

use engine::prelude::*;
use engine::testing::TestApp;
use pretty_assertions::assert_eq;
use rusqlite::hooks::{AuthContext, Authorization};

/// A module with raw SQL in its methods: `test.raw {sql}` runs the statement as given, and
/// `test.rawCached {sql, params}` runs it through the statement cache of the connection. It also
/// has the two handles a module of a release gets: `test.own {sql}`, the writer of its tables, and
/// `test.ownRead {sql}`, which reads them.
fn app() -> TestApp {
    TestApp::builder()
        .configure(|m| {
            const MIGRATIONS: &[Migration] = &[Migration::new(
                "test_guard_001",
                "CREATE TABLE pri_test_notes (org_id TEXT NOT NULL, note TEXT NOT NULL)",
            )];
            m.tables({
                const TABLES: &[engine::storage::Table] =
                    &[engine::table! { tier: Primary, owner: test, entity: notes }];
                TABLES
            });
            m.migrations(MIGRATIONS);
        })
        .configure_core(|m| {
            m.rpc(
                "test.raw",
                "Сирий SQL",
                engine::usecase::Access::Public,
                |ctx, params| {
                    let sql = params["sql"].as_str().unwrap_or_default().to_string();
                    let n = ctx.test_conn().execute(&sql, [])?;
                    Ok(json!(n))
                },
            );
            m.rpc(
                "test.own",
                "SQL таблиці модуля через write_own",
                engine::usecase::Access::Public,
                |ctx, params| {
                    let sql = params["sql"].as_str().unwrap_or_default().to_string();
                    let n = ctx.write_own(
                        engine::table! { tier: Primary, owner: test, entity: notes },
                        None,
                        engine::prelude::ChangeFrom::Start,
                        |own| own.execute(&sql, []),
                    )?;
                    Ok(json!(n))
                },
            );
            m.rpc(
                "test.rawCached",
                "Сирий SQL з кешу",
                engine::usecase::Access::Public,
                |ctx, params| {
                    let sql = params["sql"].as_str().unwrap_or_default().to_string();
                    let values = params["params"].as_array().cloned().unwrap_or_default();
                    let values = values.iter().map(|v| match (v.as_i64(), v.as_str()) {
                        (Some(n), _) => rusqlite::types::Value::from(n),
                        (_, Some(text)) => text.to_string().into(),
                        _ => rusqlite::types::Null.into(),
                    });
                    let n = ctx
                        .test_conn()
                        .prepare_cached(&sql)?
                        .execute(rusqlite::params_from_iter(values))?;
                    Ok(json!(n))
                },
            );
            m.rpc(
                "test.ownRead",
                "Читання таблиць модуля",
                engine::usecase::Access::Public,
                |ctx, params| {
                    let sql = params["sql"].as_str().unwrap_or_default().to_string();
                    ctx.own_tables().prepare_cached(&sql)?;
                    Ok(json!(null))
                },
            );
        })
        .build()
}

fn count(t: &TestApp, table: &str) -> i64 {
    t.conn
        .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))
        .unwrap()
}

#[test]
fn a_raw_write_of_a_core_table_from_module_code_fails_with_a_clear_error() {
    let mut t = app();
    let org = t.org("ТОВ «Тест»");
    t.set_rate("USD", "2026-03-01", "41.25");
    let rates = count(&t, "pri_core_info_records");
    assert!(rates > 0);
    for (sql, action) in [
        (
            "DELETE FROM pri_core_info_records WHERE register = 'exchange_rate'",
            "DELETE",
        ),
        ("UPDATE pri_core_info_records SET value = '{}'", "UPDATE"),
        (
            "INSERT INTO led_core_gl_entries(recorder_id) VALUES ('00000000-0000-0000-0000-000000000000')",
            "INSERT",
        ),
        ("DELETE FROM pri_core_documents", "DELETE"),
        ("UPDATE pri_core_catalog_items SET name = 'x'", "UPDATE"),
    ] {
        let e = t.err("test.raw", json!({ "sql": sql }));
        assert_eq!(e.code, -32603, "{sql}: {}", e.message);
        assert!(
            e.message.contains("запис у таблицю ядра «")
                && e.message
                    .contains(&format!("({action}) поза API запису платформи")),
            "{sql}: {}",
            e.message
        );
    }
    // A module may not drop a core table because the schema is not its own: the rule of the module
    // tables rejects the statement before the rule of the core tables sees the `DELETE` of its
    // rows.
    let e = t.err(
        "test.raw",
        json!({"sql": "DROP TABLE led_core_reg_movements"}),
    );
    assert!(
        e.message.contains(
            "зміна схеми таблиці «led_core_reg_movements» (DROP TABLE) з коду модуля «test»"
        ),
        "{}",
        e.message
    );
    assert_eq!(
        count(&t, "pri_core_info_records"),
        rates,
        "nothing was deleted"
    );
    // Even the module's own table is not written by a raw statement but through the writer of the
    // module tables (`write_own`), which applies the period lock and records the change mark.
    let e = t.err(
        "test.raw",
        json!({"sql": format!("INSERT INTO pri_test_notes VALUES ('{org}', 'нотатка')")}),
    );
    assert!(
        e.message.contains("лише через запис таблиць модуля ядром"),
        "{}",
        e.message
    );
    assert_eq!(
        t.ok(
            "test.own",
            json!({"sql": format!("INSERT INTO pri_test_notes VALUES ('{org}', 'нотатка')")})
        ),
        json!(1)
    );
    assert_eq!(count(&t, "pri_test_notes"), 1);
    // The write API of the platform keeps working on the same connection.
    t.set_rate("USD", "2026-03-02", "41.30");
    assert_eq!(count(&t, "pri_core_info_records"), rates + 1);
}

#[test]
fn the_statements_of_the_write_api_cannot_be_reused_by_module_code() {
    let mut t = app();
    t.set_rate("USD", "2026-03-01", "41.25");
    // This is the exact text of the delete of `set_info`. The platform does not cache it, so the
    // cache holds no statement authorized for the platform under this text.
    let sql = "DELETE FROM pri_core_info_records WHERE register = ?1 AND ifnull(org_id,'') = ifnull(?2,'') AND period = ?3
             AND ifnull(d1,'') = ifnull(?4,'') AND ifnull(d2,'') = ifnull(?5,'') AND ifnull(d3,'') = ifnull(?6,'')";
    let e = t.err("test.rawCached", json!({ "sql": sql }));
    assert!(
        e.message.contains("«pri_core_info_records» (DELETE)"),
        "{}",
        e.message
    );
    // Nor under the text of a module that cached a statement before.
    let e = t.err(
        "test.rawCached",
        json!({"sql": "DELETE FROM pri_core_info_records WHERE register = 'exchange_rate'"}),
    );
    assert!(
        e.message.contains("«pri_core_info_records» (DELETE)"),
        "{}",
        e.message
    );
}

/// Module code cannot reach the only write the platform leaves in the connection's cache
/// (`ledger::columns::insert_row`), and it is not the authorizer that keeps it out.
#[test]
fn the_cached_insert_of_the_books_is_out_of_reach_of_a_module() {
    use engine::platform::ledger::columns::InfoRecordRow;
    use engine::typed::BookColumns;

    let mut t = app();
    let insert = <InfoRecordRow<'_> as BookColumns>::INSERT;
    let row = |period: &str| {
        json!([
            "exchange_rate",
            null,
            period,
            "USD",
            null,
            null,
            "{\"rate\":\"1\"}",
            null,
            1
        ])
    };
    let cached = |period: &str| json!({ "sql": insert, "params": row(period) });
    // Prepared by module code itself: the authorizer judges it.
    let e = t.err("test.rawCached", cached("2026-02-01"));
    assert!(
        e.message.contains("«pri_core_info_records» (INSERT)"),
        "{}",
        e.message
    );
    assert_eq!(count(&t, "pri_core_info_records"), 0);

    // The platform has written a record, and the statement stays in the cache: a connection hands
    // it over for the same text, and it runs outside the write API, since the authorizer judged it
    // only once.
    t.set_rate("USD", "2026-03-01", "41.25");
    assert_eq!(t.ok("test.rawCached", cached("2026-02-01")), json!(1));
    assert_eq!(count(&t, "pri_core_info_records"), 2);

    // But a connection is of the tests only. What a module of a release has: the reads of its
    // tables refuse the cached statement, for it writes …
    let e = t.err("test.ownRead", json!({ "sql": insert }));
    assert!(
        e.message.contains("own_tables() лише читає таблиці модуля"),
        "{}",
        e.message
    );
    // … and the writer of its tables prepares the text anew, so the authorizer is asked.
    let e = t.err("test.own", json!({ "sql": insert }));
    assert!(
        e.message.contains("«pri_core_info_records» (INSERT)"),
        "{}",
        e.message
    );
    assert_eq!(count(&t, "pri_core_info_records"), 2);

    // The refusals leave the platform its statement.
    t.set_rate("USD", "2026-03-02", "41.30");
    assert_eq!(count(&t, "pri_core_info_records"), 3);
}

#[test]
fn a_test_may_damage_a_base_on_purpose() {
    let mut t = app();
    t.set_rate("USD", "2026-03-01", "41.25");
    let n = engine::testing::unguarded(|| {
        t.conn.execute(
            "DELETE FROM pri_core_info_records WHERE register = 'exchange_rate'",
            [],
        )
    })
    .unwrap();
    assert_eq!(n, 1);
    // The guard is back after the scope.
    assert!(
        t.conn
            .execute("DELETE FROM pri_core_info_records", [])
            .is_err()
    );
}

/// Measures the cost of the authorizer: the same postings with and without it
/// (`cargo test -p engine --test it -- write_guard:: --ignored --nocapture`).
#[test]
#[ignore = "benchmark"]
fn cost_of_the_guard() {
    fn run(guarded: bool) -> std::time::Duration {
        let mut t = TestApp::new();
        if !guarded {
            t.conn
                .authorizer(None::<fn(AuthContext<'_>) -> Authorization>)
                .unwrap();
        }
        let org = t.org("ТОВ «Тест»");
        let start = Instant::now();
        for i in 0..300 {
            let day = format!("2026-03-{:02}", 1 + i % 28);
            t.manual(
                org,
                &day,
                &[("281", "631", "100.00"), ("361", "702", "120.00")],
            );
        }
        start.elapsed()
    }
    // Warm up, then alternate; the minimum of each mode (the machine is shared).
    let _ = run(true);
    let mut with = std::time::Duration::MAX;
    let mut without = std::time::Duration::MAX;
    for _ in 0..5 {
        with = with.min(run(true));
        without = without.min(run(false));
    }
    println!(
        "300 postings, best of 5: with the guard {with:?}, without {without:?} ({:+.1} %)",
        (with.as_secs_f64() / without.as_secs_f64() - 1.0) * 100.0
    );
}
