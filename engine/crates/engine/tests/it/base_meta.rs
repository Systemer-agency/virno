//! The tables of the stateless server (in the core's base schema): every database has them, with
//! its own generation and a chart version that the writer of the accounts raises with every change
//! (no trigger) and that a rollback restores; a reset re-creates them.

use engine::platform::base_meta::{chart_version, generation, renew_generation};
use engine::prelude::*;
use engine::testing::TestApp;
use pretty_assertions::assert_eq;
use rusqlite::Connection;

const NEW_TABLES: [&str; 3] = [
    "sys_core_change_feed",
    "sys_core_auth_failures",
    "sys_core_base_meta",
];
/// The chart version triggers of epoch 8. A database has none of them: the writer of the accounts
/// raises the version (a database has only the generated guard triggers).
const OLD_TRIGGERS: [&str; 3] = [
    "pri_core_accounts__trg_chart_version_insert",
    "pri_core_accounts__trg_chart_version_update",
    "pri_core_accounts__trg_chart_version_delete",
];

fn objects(conn: &Connection, kind: &str, names: &[&str]) -> Vec<String> {
    let mut found = Vec::new();
    for n in names {
        let exists: bool = conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = ?1 AND name = ?2)",
                [kind, n],
                |r| r.get(0),
            )
            .unwrap();
        if exists {
            found.push(n.to_string());
        }
    }
    found
}

fn has_schema(conn: &Connection) {
    assert_eq!(objects(conn, "table", &NEW_TABLES), NEW_TABLES);
    assert!(objects(conn, "trigger", &OLD_TRIGGERS).is_empty());
}

fn account(code: &str, name: &str) -> Account {
    Account {
        code: code.into(),
        name: name.into(),
        kind: AccountKind::Active,
        parent_code: None,
        quantitative: false,
        currency: false,
        off_balance: false,
        subconto: Vec::new(),
    }
}

fn version(t: &TestApp) -> i64 {
    chart_version(&t.conn).unwrap()
}

/// A UUID of version 4 in lowercase: 8-4-4-4-12 hex digits, `4` and the variant `8`–`b`.
fn is_uuid_v4(s: &str) -> bool {
    let parts: Vec<&str> = s.split('-').collect();
    let lens: Vec<usize> = parts.iter().map(|p| p.len()).collect();
    lens == [8, 4, 4, 4, 12]
        && s.chars()
            .all(|c| c == '-' || c.is_ascii_digit() || ('a'..='f').contains(&c))
        && parts[2].starts_with('4')
        && parts[3].starts_with(['8', '9', 'a', 'b'])
}

#[test]
fn a_new_base_has_the_tables_and_its_own_generation() {
    let a = TestApp::new();
    let b = TestApp::new();
    has_schema(&a.conn);
    let (ga, gb) = (generation(&a.conn).unwrap(), generation(&b.conn).unwrap());
    assert!(is_uuid_v4(&ga), "{ga}");
    assert!(is_uuid_v4(&gb), "{gb}");
    assert_ne!(ga, gb, "every new base has its own generation");
    // Seeding the chart is the same in every new database, and so is its version.
    assert!(version(&a) > 0, "the seeders wrote the chart");
    assert_eq!(version(&a), version(&b));
    for table in ["sys_core_change_feed", "sys_core_auth_failures"] {
        let n: i64 = a
            .conn
            .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 0, "{table}");
    }
}

#[test]
fn every_change_of_accounts_raises_the_chart_version() {
    let mut t = TestApp::new();
    let v0 = version(&t);
    t.write(|c| engine::testing::raw(c).upsert_account(&account("9990", "Перший")));
    assert_eq!(version(&t), v0 + 1, "insert");
    // Upserting an existing account counts as an update.
    t.write(|c| engine::testing::raw(c).upsert_account(&account("9990", "Другий")));
    assert_eq!(version(&t), v0 + 2, "update");
    // A statement that bypasses the writer (raw SQL in a test) does not raise the version: the
    // writer owns it, and a migration bumps it in its frame (`App::init`).
    engine::testing::unguarded(|| {
        t.conn
            .execute("DELETE FROM pri_core_accounts WHERE code = '9990'", [])
            .unwrap()
    });
    assert_eq!(version(&t), v0 + 2, "past the writer");
    // A write that does not touch the chart leaves the version alone.
    t.org("ТОВ «Без рахунків»");
    assert_eq!(version(&t), v0 + 2);
}

#[test]
fn a_rolled_back_savepoint_brings_the_old_version_back() {
    let mut t = TestApp::new();
    let v0 = version(&t);
    let r: Result<()> = t.try_write(|c| {
        c.savepoint(|c| {
            engine::testing::raw(c).upsert_account(&account("9990", "Тимчасовий"))?;
            assert_eq!(chart_version(c.test_conn()).unwrap(), v0 + 1);
            Err(Error::business("назад"))
        })
    });
    assert!(r.is_err());
    assert_eq!(version(&t), v0);
    // A raw savepoint on the connection, like the dispatcher's own transaction.
    t.conn.execute_batch("SAVEPOINT s").unwrap();
    engine::testing::raw(&mut engine::testing::write_ctx(&t.app, &t.conn))
        .upsert_account(&account("9990", "Тимчасовий"))
        .unwrap();
    assert_eq!(version(&t), v0 + 1);
    t.conn.execute_batch("ROLLBACK TO s; RELEASE s").unwrap();
    assert_eq!(version(&t), v0);
    let missing: bool = t
        .conn
        .query_row(
            "SELECT NOT EXISTS(SELECT 1 FROM pri_core_accounts WHERE code = '9990')",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert!(missing);
}

#[test]
fn a_reset_re_creates_the_tables_and_a_new_generation() {
    let mut t = TestApp::new();
    let fresh = version(&t);
    t.write(|c| engine::testing::raw(c).upsert_account(&account("9990", "До скидання")));
    let before = generation(&t.conn).unwrap();
    t.ok("system.reset", json!({}));
    has_schema(&t.conn);
    let after = generation(&t.conn).unwrap();
    assert!(is_uuid_v4(&after), "{after}");
    assert_ne!(before, after, "a reset base is a new base");
    assert_eq!(version(&t), fresh, "the chart is seeded again from 0");
    t.write(|c| engine::testing::raw(c).upsert_account(&account("9990", "Після скидання")));
    assert_eq!(
        version(&t),
        fresh + 1,
        "the writer raises it after the reset"
    );
}

#[test]
fn a_renewed_generation_is_new_and_the_version_stays() {
    let t = TestApp::new();
    let v = version(&t);
    let before = generation(&t.conn).unwrap();
    let renewed = renew_generation(&t.conn).unwrap();
    assert!(is_uuid_v4(&renewed), "{renewed}");
    assert_ne!(before, renewed);
    assert_eq!(generation(&t.conn).unwrap(), renewed);
    assert_eq!(version(&t), v);
}

#[test]
fn module_code_cannot_write_the_tables_of_the_platform() {
    let mut t = TestApp::builder()
        .configure_core(|m| {
            m.rpc(
                "test.raw",
                "Сирий SQL",
                engine::usecase::Access::Public,
                |ctx, params| {
                    let sql = params["sql"].as_str().unwrap_or_default().to_string();
                    Ok(json!(ctx.test_conn().execute(&sql, [])?))
                },
            );
        })
        .build();
    for sql in [
        "UPDATE sys_core_base_meta SET value = '0' WHERE key = 'chart_version'",
        "INSERT INTO sys_core_change_feed(at, entity, entity_id, action) VALUES ('t', '*', '', 'RESET')",
    ] {
        let e = t.err("test.raw", json!({"sql": sql}));
        assert!(
            e.message.contains("поза API запису платформи"),
            "{sql}: {}",
            e.message
        );
    }
}
