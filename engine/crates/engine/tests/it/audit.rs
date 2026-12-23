//! The change journal and the version history: the dispatcher writes one operation per committed
//! mutating call, the tables are append-only, the hash chain detects edits of the database file,
//! and identical version bodies are stored once.

use engine::prelude::*;
use engine::testing::TestApp;
use pretty_assertions::assert_eq;

fn count(t: &TestApp, sql: &str) -> i64 {
    t.conn.query_row(sql, [], |r| r.get(0)).unwrap()
}

fn ops(t: &TestApp) -> i64 {
    count(t, "SELECT COUNT(*) FROM pri_core_audit_operations")
}

/// A posted manual operation of `org`; returns its id. The provision on 471 names its part, the
/// vacation pay (`engine.entry_required_subconto`).
fn manual(t: &mut TestApp, actor: &Actor, org: Id, amount: &str) -> Id {
    let salary = t.by_code("expense_item", "salary");
    let doc = json!({"type": "manual_operation", "org": org, "date": "2026-03-10",
        "comment": "Тест", "tables": {"entries": [
            {"dr": "92", "cr": "471", "crSub2": salary, "amount": amount}]}});
    let saved = t
        .call_as(actor, "doc.save", json!({"doc": doc, "post": true}))
        .unwrap_or_else(|e| panic!("doc.save: {}", e.message));
    Id::parse(saved["id"].as_str().unwrap()).unwrap()
}

#[test]
fn a_mutating_call_is_one_sealed_operation_with_its_author() {
    let mut t = TestApp::new();
    let org = t.org("ТОВ «Тест»");
    let anna = t.user("Анна Коваль");
    let before = ops(&t);
    let id = manual(&mut t, &anna, org, "100");
    assert_eq!(ops(&t), before + 1);
    let (method, user, kind, title, objects, hash): (String, String, String, String, i64, Option<String>) = t
        .conn
        .query_row(
            "SELECT method, user_name, kind, title, objects, hash FROM pri_core_audit_operations ORDER BY id DESC LIMIT 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
        )
        .unwrap();
    assert_eq!(
        (method.as_str(), user.as_str(), kind.as_str()),
        ("doc.save", "Анна Коваль", "DOCUMENT")
    );
    assert!(title.starts_with("Проведено «Ручна операція"), "{title}");
    assert_eq!(objects, 1);
    assert!(hash.is_some());
    // The version and the record name the author and the operation.
    let (version_user, op): (String, i64) = t
        .conn
        .query_row(
            "SELECT user_id, op_id FROM pri_core_document_versions WHERE doc_id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(version_user, anna.user_id.to_string());
    let last_op: i64 = count(&t, "SELECT MAX(id) FROM pri_core_audit_operations");
    assert_eq!(op, last_op);
    // The notifications name the author.
    let change = t.changes.last().unwrap();
    assert_eq!(change.by.as_ref().unwrap().name, "Анна Коваль");
}

#[test]
fn failed_reads_skipped_and_unchanged_calls_write_no_operation() {
    let mut t = TestApp::new();
    let org = t.org("ТОВ «Тест»");
    let before = ops(&t);
    // A failed call: its changes are rolled back, the journal too.
    let err = t.err(
        "doc.save",
        json!({"doc": {"type": "manual_operation", "org": org, "date": "2026-03-10",
                        "tables": {"entries": [{"dr": "92", "cr": "631", "amount": "1"}]}}, "post": true}),
    );
    assert_eq!(err.code, 1001);
    // a read
    t.ok("doc.list", json!({"org": org}));
    // A method with AUDIT = Skip.
    t.ok("doc.new", json!({"type": "manual_operation", "org": org}));
    t.ok(
        "ui.prefs.set",
        json!({"values": {"workingPeriod": "2026-03"}}),
    );
    // A write use case that changes nothing.
    t.ok("period.lock.set", json!({"org": org}));
    assert_eq!(
        ops(&t),
        before + 1,
        "only the lock (a record of its own) is journaled"
    );
}

#[test]
fn a_module_that_writes_without_records_is_still_journaled() {
    let mut t = TestApp::builder()
        .configure(|m| {
            const MIGRATIONS: &[Migration] = &[Migration::new(
                "test_audit_001",
                "CREATE TABLE pri_test_things(id INTEGER PRIMARY KEY, name TEXT NOT NULL);",
            )];
            m.tables({
                const TABLES: &[engine::storage::Table] =
                    &[engine::table! { tier: Primary, owner: test, entity: things }];
                TABLES
            });
            m.migrations(MIGRATIONS);
        })
        .configure_core(|m| {
            m.rpc(
                "test.write",
                "Тест",
                engine::usecase::Access::Public,
                |ctx, _| {
                    ctx.write_own(
                        engine::table! { tier: Primary, owner: test, entity: things },
                        None,
                        engine::prelude::ChangeFrom::Start,
                        |own| own.execute("INSERT INTO pri_test_things(name) VALUES ('x')", []),
                    )?;
                    Ok(json!({}))
                },
            );
            m.rpc(
                "test.notify",
                "Тест",
                engine::usecase::Access::Public,
                |ctx, _| {
                    ctx.write_own(
                        engine::table! { tier: Primary, owner: test, entity: things },
                        None,
                        engine::prelude::ChangeFrom::Start,
                        |own| own.execute("INSERT INTO pri_test_things(name) VALUES ('y')", []),
                    )?;
                    ctx.notify(engine::testing::TestEntity::Test, "7", "CHANGED");
                    Ok(json!({}))
                },
            );
            m.rpc(
                "test.dry",
                "Тест",
                engine::usecase::Access::Public,
                |ctx, _| {
                    ctx.probe(|c| {
                        c.write_own(
                            engine::table! { tier: Primary, owner: test, entity: things },
                            None,
                            engine::prelude::ChangeFrom::Start,
                            |own| own.execute("INSERT INTO pri_test_things(name) VALUES ('z')", []),
                        )?;
                        Ok(())
                    })?;
                    Ok(json!({}))
                },
            );
        })
        .build();
    let before = ops(&t);
    t.ok("test.write", json!({}));
    assert_eq!(
        ops(&t),
        before + 1,
        "a change without a record is an operation"
    );
    t.ok("test.notify", json!({}));
    assert_eq!(ops(&t), before + 2);
    let (entity, action): (String, String) = t
        .conn
        .query_row(
            "SELECT entity, action FROM pri_core_audit_entries ORDER BY id DESC LIMIT 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!((entity.as_str(), action.as_str()), ("TEST", "CHANGED"));
    t.ok("test.dry", json!({}));
    assert_eq!(ops(&t), before + 2, "rolled back writes are not a change");
}

#[test]
fn audit_tables_are_append_only() {
    let mut t = TestApp::new();
    let org = t.org("ТОВ «Тест»");
    let anna = t.user("Анна Коваль");
    manual(&mut t, &anna, org, "100");
    let journal = "Журнал змін не можна змінювати або видаляти";
    let history = "Історію версій не можна змінювати або видаляти";
    for (sql, text) in [
        (
            "UPDATE pri_core_audit_entries SET label = 'x' WHERE id = (SELECT MAX(id) FROM pri_core_audit_entries)",
            journal,
        ),
        (
            "DELETE FROM pri_core_audit_entries WHERE id = (SELECT MAX(id) FROM pri_core_audit_entries)",
            journal,
        ),
        (
            "UPDATE pri_core_audit_operations SET title = 'x' WHERE id = (SELECT MAX(id) FROM pri_core_audit_operations)",
            journal,
        ),
        (
            "DELETE FROM pri_core_audit_operations WHERE id = 1",
            journal,
        ),
        ("UPDATE pri_core_document_versions SET body = '{}'", history),
        ("DELETE FROM pri_core_document_versions", history),
        ("UPDATE pri_core_catalog_versions SET body = '{}'", history),
        ("DELETE FROM pri_core_catalog_versions", history),
        (
            "DELETE FROM pri_core_users WHERE kind = 'PERSON'",
            "Користувача не можна видалити — його можна вимкнути",
        ),
    ] {
        let err = engine::testing::unguarded(|| t.conn.execute(sql, []))
            .unwrap_err()
            .to_string();
        assert!(err.contains(text), "{sql}: {err}");
    }
    // The catalog item has versions (created and changed by the test helpers).
    assert!(count(&t, "SELECT COUNT(*) FROM pri_core_catalog_versions") > 0);
}

#[test]
fn chain_detects_tampering() {
    let mut t = TestApp::new();
    let org = t.org("ТОВ «Тест»");
    let anna = t.user("Анна Коваль");
    manual(&mut t, &anna, org, "100");
    manual(&mut t, &anna, org, "200");
    assert_eq!(t.ok("audit.chain.check", json!({}))["ok"], true);
    let (entry, op): (i64, i64) = t
        .conn
        .query_row(
            "SELECT id, op_id FROM pri_core_audit_entries WHERE entity = 'DOCUMENT' ORDER BY id LIMIT 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    // Another program drops the trigger and edits a record.
    t.conn
        .execute_batch("DROP TRIGGER pri_core_audit_entries__trg_no_update;")
        .unwrap();
    engine::testing::unguarded(|| {
        t.conn.execute(
            "UPDATE pri_core_audit_entries SET label = 'x' WHERE id = ?1",
            [entry],
        )
    })
    .unwrap();
    let v = t.ok("audit.chain.check", json!({}));
    assert_eq!(v["ok"], false);
    assert_eq!(v["broken"]["reason"], "entries");
    assert_eq!(v["broken"]["id"], op);
    assert!(
        v["broken"]["message"]
            .as_str()
            .unwrap()
            .contains(&op.to_string())
    );
}

/// The digest of an operation covers the whole row of a version, not only its body: who saved it,
/// when, the status, the deletion mark and what it restores.
#[test]
fn chain_detects_a_changed_column_of_a_version() {
    for (table, change) in [
        ("pri_core_document_versions", "status = 'DRAFT'"),
        ("pri_core_document_versions", "deletion_mark = 1"),
        ("pri_core_document_versions", "restored_from = 1"),
        (
            "pri_core_document_versions",
            "changed_at = '2020-01-01T00:00:00Z'",
        ),
        ("pri_core_document_versions", "user_id = NULL"),
        ("pri_core_catalog_versions", "restored_from = 1"),
        ("pri_core_catalog_versions", "user_id = NULL"),
    ] {
        let mut t = TestApp::new();
        let org = t.org("ТОВ «Тест»");
        let anna = t.user("Анна Коваль");
        manual(&mut t, &anna, org, "100");
        assert_eq!(t.ok("audit.chain.check", json!({}))["ok"], true);
        t.conn
            .execute_batch(&format!("DROP TRIGGER {table}__trg_no_update;"))
            .unwrap();
        let rows = engine::testing::unguarded(|| {
            t.conn.execute(
                &format!("UPDATE {table} SET {change} WHERE op_id IS NOT NULL"),
                [],
            )
        })
        .unwrap();
        assert!(rows > 0, "{table}");
        let v = t.ok("audit.chain.check", json!({}));
        assert_eq!(v["ok"], false, "{table}: {change}");
        assert_eq!(v["broken"]["reason"], "entries", "{table}: {change}");
    }
}

/// The date of the books that an entry of the change journal concerns (`on_date`: the causes of a
/// re-closing select a month's changes by it) is not in the chain's hash. It is a function of the
/// details, which are hashed, so the chain check compares the two: a date changed by another
/// program breaks the chain just as a changed detail does.
#[test]
fn chain_detects_a_changed_date_of_the_books_of_an_entry() {
    let mut t = TestApp::new();
    let org = t.org("ТОВ «Тест»");
    let anna = t.user("Анна Коваль");
    manual(&mut t, &anna, org, "100");
    assert_eq!(t.ok("audit.chain.check", json!({}))["ok"], true);
    let (entry, op): (i64, i64) = t
        .conn
        .query_row(
            "SELECT id, op_id FROM pri_core_audit_entries
              WHERE entity = 'DOCUMENT' AND on_date IS NOT NULL ORDER BY id LIMIT 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    t.conn
        .execute_batch("DROP TRIGGER pri_core_audit_entries__trg_no_update;")
        .unwrap();
    // A change of March moved to the next year: the causes of a re-closing would miss it.
    engine::testing::unguarded(|| {
        t.conn.execute(
            "UPDATE pri_core_audit_entries SET on_date = '2099-01-01' WHERE id = ?1",
            [entry],
        )
    })
    .unwrap();
    let v = t.ok("audit.chain.check", json!({}));
    assert_eq!(v["ok"], false);
    assert_eq!(v["broken"]["reason"], "entries");
    assert_eq!(v["broken"]["id"], op);
    let message = v["broken"]["message"].as_str().unwrap();
    assert!(message.contains("дату обліку"), "{message}");
    assert!(message.contains(&entry.to_string()), "{message}");
}

#[test]
fn chain_detects_an_edited_or_removed_operation() {
    let mut t = TestApp::new();
    let org = t.org("ТОВ «Тест»");
    let anna = t.user("Анна Коваль");
    manual(&mut t, &anna, org, "100");
    manual(&mut t, &anna, org, "200");
    let last = count(&t, "SELECT MAX(id) FROM pri_core_audit_operations");
    t.conn
        .execute_batch("DROP TRIGGER pri_core_audit_operations__trg_set_once; DROP TRIGGER pri_core_audit_operations__trg_fixed; DROP TRIGGER pri_core_audit_operations__trg_no_delete;")
        .unwrap();
    engine::testing::unguarded(|| {
        t.conn.execute(
            "UPDATE pri_core_audit_operations SET user_name = 'Хтось' WHERE id = ?1",
            [last],
        )
    })
    .unwrap();
    let v = t.ok("audit.chain.check", json!({}));
    assert_eq!(
        (v["broken"]["reason"].clone(), v["broken"]["id"].clone()),
        (json!("hash"), json!(last))
    );
    // Removing an operation tears the chain at the next one.
    let mut t = TestApp::new();
    let org = t.org("ТОВ «Тест»");
    let anna = t.user("Анна Коваль");
    manual(&mut t, &anna, org, "100");
    manual(&mut t, &anna, org, "200");
    let last = count(&t, "SELECT MAX(id) FROM pri_core_audit_operations");
    t.conn
        .execute_batch(
            "PRAGMA foreign_keys = OFF; DROP TRIGGER pri_core_audit_operations__trg_no_delete; DROP TRIGGER pri_core_audit_entries__trg_no_delete;",
        )
        .unwrap();
    engine::testing::unguarded(|| {
        t.conn.execute(
            "DELETE FROM pri_core_audit_entries WHERE op_id = ?1",
            [last - 1],
        )
    })
    .unwrap();
    engine::testing::unguarded(|| {
        t.conn.execute(
            "DELETE FROM pri_core_audit_operations WHERE id = ?1",
            [last - 1],
        )
    })
    .unwrap();
    let v = t.ok("audit.chain.check", json!({}));
    assert_eq!(
        (v["broken"]["reason"].clone(), v["broken"]["id"].clone()),
        (json!("link"), json!(last))
    );
}

#[test]
fn version_body_dedup() {
    let mut t = TestApp::new();
    let org = t.org("ТОВ «Тест»");
    let id = manual(&mut t, Actor::system(), org, "100");
    t.ok("doc.post", json!({"id": id}));
    let (body, same_as): (String, Option<i64>) = t
        .conn
        .query_row(
            "SELECT body, same_as FROM pri_core_document_versions WHERE doc_id = ?1 AND version = 2",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!((body.as_str(), same_as), ("", Some(1)));
    // A third repost points to the version with the body, not to the empty one.
    t.ok("doc.post", json!({"id": id}));
    let same_as: Option<i64> = t
        .conn
        .query_row(
            "SELECT same_as FROM pri_core_document_versions WHERE doc_id = ?1 AND version = 3",
            [id],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(same_as, Some(1));
    let v2 = t.ok("doc.version.get", json!({"id": id, "version": 2}));
    assert_eq!(v2["version"], 2);
    assert_eq!(v2["tables"]["entries"][0]["amount"], "100.00");
    let versions = t.ok("doc.version.list", json!({"id": id}));
    assert_eq!(versions[2]["contentChanged"], false);
}

#[test]
fn reset_keeps_users_and_starts_a_new_journal() {
    let mut t = TestApp::new();
    let anna = t.user("Анна Коваль");
    t.ok(
        "user.setPassword",
        json!({"id": anna.user_id, "password": "секрет-1"}),
    );
    let hash: String = t
        .conn
        .query_row(
            "SELECT password_hash FROM pri_core_users WHERE id = ?1",
            [anna.user_id],
            |r| r.get(0),
        )
        .unwrap();
    let head = count(&t, "SELECT MAX(id) FROM pri_core_audit_operations");
    t.call_as(&anna, "system.reset", json!({})).unwrap();
    let after: String = t
        .conn
        .query_row(
            "SELECT password_hash FROM pri_core_users WHERE id = ?1",
            [anna.user_id],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(after, hash, "the same user with the same password");
    let (method, user, params): (String, String, String) = t
        .conn
        .query_row(
            "SELECT method, user_name, params FROM pri_core_audit_operations WHERE method = 'system.reset'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap();
    assert_eq!(
        (method.as_str(), user.as_str()),
        ("system.reset", "Анна Коваль")
    );
    let params: Value = serde_json::from_str(&params).unwrap();
    assert_eq!(params["previousHead"]["id"], head);
    assert_eq!(t.ok("audit.chain.check", json!({}))["ok"], true);
}

#[test]
fn disabled_and_unknown_users_are_refused() {
    let mut t = TestApp::new();
    let anna = t.user("Анна Коваль");
    let oleg = t.user("Олег Петренко");
    t.call_as(&anna, "user.disable", json!({"id": oleg.user_id}))
        .unwrap();
    let err = t.call_as(&oleg, "doc.list", json!({})).unwrap_err();
    assert_eq!(
        (err.code, err.data["kind"].clone()),
        (1007, json!("USER_DISABLED"))
    );
    let ghost = Actor::user(Id::new(), "Привид");
    let err = t.call_as(&ghost, "doc.list", json!({})).unwrap_err();
    assert_eq!(
        (err.code, err.data["kind"].clone()),
        (1007, json!("UNKNOWN_USER"))
    );
}

#[test]
fn module_migrations_cannot_touch_the_journal() {
    let err = TestApp::builder()
        .configure(|m| {
            const MIGRATIONS: &[Migration] = &[Migration::new(
                "test_bad_001",
                "DROP TRIGGER pri_core_audit_entries__trg_no_update; UPDATE pri_core_audit_entries SET label = '';",
            )];
            m.migrations(MIGRATIONS);
        })
        .build_error();
    assert!(err.contains("test_bad_001"), "{err}");
}

/// The journal masks the params that each method declares secret (`Command::SECRET_PARAMS`, by
/// path), the same list that the server's answer and compression use. A long secret is masked, not
/// stored as its hash.
#[test]
fn every_declared_secret_of_every_method_is_masked_in_the_journal() {
    let t = TestApp::new();
    let mut checked = 0;
    for m in t.app.rpc_methods() {
        let secrets = &m.ext().secret_params;
        for path in secrets {
            let secret = format!("секрет-{}-{}", m.name(), "x".repeat(5000));
            let mut params = serde_json::json!({});
            let mut at = &mut params;
            for key in path.split('.') {
                at = at
                    .as_object_mut()
                    .unwrap()
                    .entry(key.to_string())
                    .or_insert(serde_json::json!({}));
            }
            *at = serde_json::json!(secret);
            let stored = engine::audit::redact::redact(m.name(), &params, secrets, &[]).to_string();
            assert!(
                !stored.contains("секрет-"),
                "{} keeps {path}: {stored}",
                m.name()
            );
            checked += 1;
        }
    }
    assert!(checked >= 3, "user.create, user.setPassword: {checked}");
}

/// The object kinds of the test module `shop` in the change journal; its manifest names them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, engine::CodeEnum)]
enum ShopEntity {
    #[value(code = "SHOP_ORDER", label = "Замовлення магазину")]
    Order,
}
engine::audit_entities!(ShopEntity);

/// A list of kinds no manifest names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, engine::CodeEnum)]
enum StrayEntity {
    #[value(code = "SHOP_STRAY", label = "Неоголошений вид")]
    Stray,
}
engine::audit_entities!(StrayEntity);

/// A list of kinds that includes a code of the core.
#[derive(Debug, Clone, Copy, PartialEq, Eq, engine::CodeEnum)]
enum TwiceEntity {
    #[value(code = "DOCUMENT", label = "Документ магазину")]
    Document,
}
engine::audit_entities!(TwiceEntity);

/// The test module `shop`: it declares the kinds of its objects (`D` is the list).
struct Shop<D>(std::marker::PhantomData<D>);

impl<D: engine::audit::AuditEntities> engine::Module for Shop<D> {
    fn manifest(&self) -> engine::Manifest {
        engine::Manifest::new("shop", "Магазин (тестовий модуль)")
            .applies_to_all("тестова реєстрація")
            .version("0.1.0")
            .of_tests()
            .audit_entities::<D>()
    }
    fn register(&self, _m: &mut engine::ModuleBuilder<'_>) {}
}

/// A raw method `name` that writes a row and notifies a change of `entity`.
fn writes_and_notifies(
    m: &mut engine::app::CoreBuilder<'_>,
    name: &'static str,
    entity: engine::audit::EntityKind,
) {
    m.rpc(
        name,
        "Тест",
        engine::usecase::Access::Public,
        move |ctx, _| {
            ctx.write_own(
                engine::table! { tier: Primary, owner: test, entity: things },
                None,
                engine::prelude::ChangeFrom::Start,
                |own| own.execute("INSERT INTO pri_test_things(name) VALUES ('x')", []),
            )?;
            ctx.notify(entity, "7", "CHANGED");
            Ok(json!({}))
        },
    );
}

/// A method without a record in the journal (`AuditPolicy::Skip`) that notifies a change of a
/// kind no manifest names: the feed refuses it too (`seal::finish`), not only the journal.
struct UnjournaledStray;

impl engine::usecase::Command for UnjournaledStray {
    const NAME: &'static str = "test.unjournaledStray";
    const DESCRIPTION: &'static str = "Перевірка";
    const ACCESS: engine::usecase::Access = engine::usecase::Access::Public;
    const EFFECT: engine::usecase::WriteEffect = engine::usecase::WriteEffect::Data;
    const DRY_RUN: engine::usecase::DryRun = engine::usecase::DryRun::Person;
    const AUDIT: engine::usecase::AuditPolicy = engine::usecase::AuditPolicy::Skip;
    type Input = engine::usecase::NoInput;
    type Output = bool;

    fn execute(&self, _: engine::usecase::NoInput, ctx: &mut WriteCtx<'_>) -> Result<bool> {
        ctx.set_ui_prefs(json!({"stray": true}).as_object().unwrap())?;
        ctx.notify(StrayEntity::Stray, "7", "CHANGED");
        Ok(true)
    }
}

#[test]
fn the_kinds_of_objects_of_a_module_are_the_registry_of_the_journal() {
    let mut t = TestApp::builder()
        .module(Shop::<ShopEntity>(std::marker::PhantomData))
        .configure(|m| {
            const MIGRATIONS: &[Migration] = &[Migration::new(
                "test_audit_002",
                "CREATE TABLE pri_test_things(id INTEGER PRIMARY KEY, name TEXT NOT NULL);",
            )];
            m.tables({
                const TABLES: &[engine::storage::Table] =
                    &[engine::table! { tier: Primary, owner: test, entity: things }];
                TABLES
            });
            m.migrations(MIGRATIONS);
        })
        .configure_core(|m| {
            writes_and_notifies(m, "test.order", ShopEntity::Order.into());
            writes_and_notifies(m, "test.stray", StrayEntity::Stray.into());
            m.usecase(UnjournaledStray);
        })
        .build();
    // The list the manifest names: a generic record of its kind, found by the filter, named by the
    // registry.
    t.ok("test.order", json!({}));
    let page = t.ok("audit.operation.list", json!({"entity": "SHOP_ORDER"}));
    assert_eq!(page["items"].as_array().map(Vec::len), Some(1), "{page}");
    let entry = &page["items"][0]["entries"][0];
    assert_eq!(entry["entity"], "SHOP_ORDER");
    assert_eq!(entry["entityLabel"], "Замовлення магазину");
    let kinds = t.ok("audit.kind.list", json!({}));
    assert!(
        kinds["entities"].as_array().is_some_and(|es| es
            .iter()
            .any(|e| e["code"] == "SHOP_ORDER" && e["label"] == "Замовлення магазину")),
        "{kinds}"
    );
    // Only the feed: the interface settings get no generic record.
    assert!(
        !kinds["entities"]
            .as_array()
            .is_some_and(|es| es.iter().any(|e| e["code"] == "UI_PREFS")),
        "{kinds}"
    );
    // A kind off the registry: an error of the field, with its list.
    let wrong = t.err("audit.operation.list", json!({"entity": "SHOP_ORDERS"}));
    assert_eq!(wrong.code, 1001, "{wrong:?}");
    assert!(
        format!("{wrong:?}").contains("SHOP_ORDER — Замовлення магазину"),
        "{wrong:?}"
    );
    // No manifest names this list: the call that writes it fails, and nothing is kept.
    let before = ops(&t);
    let stray = t.err("test.stray", json!({}));
    assert!(format!("{stray:?}").contains("SHOP_STRAY"), "{stray:?}");
    assert_eq!(ops(&t), before, "the failed call is rolled back");
    // Even for a method without the journal, the change of the feed is rejected.
    let unjournaled = t.err("test.unjournaledStray", json!({}));
    assert!(
        format!("{unjournaled:?}").contains("SHOP_STRAY"),
        "{unjournaled:?}"
    );
}

#[test]
fn a_kind_of_objects_of_the_core_declared_by_a_module_fails_build() {
    let err = TestApp::builder()
        .module(Shop::<TwiceEntity>(std::marker::PhantomData))
        .build_error();
    assert!(
        err.contains("D02") && err.contains("вид об'єкта журналу змін «DOCUMENT» оголошено двічі"),
        "{err}"
    );
}

/// One object, one record: the rule drops only a record that repeats another record of the
/// operation, never a change to a different object. Of two settings of one kind with one of them
/// recorded, both are in the journal; a lock date of an organization that nobody recorded is
/// journaled as a record of the organization; a whole with no recorded part (`access`, `closing`)
/// keeps its generic record.
#[test]
fn one_object_one_record_keeps_every_other_object_of_the_operation() {
    use engine::audit::AuditEntity;
    let mut t = TestApp::builder()
        .configure(|m| {
            const MIGRATIONS: &[Migration] = &[Migration::new(
                "test_audit_003",
                "CREATE TABLE pri_test_things(id INTEGER PRIMARY KEY, name TEXT NOT NULL);",
            )];
            m.tables({
                const TABLES: &[engine::storage::Table] =
                    &[engine::table! { tier: Primary, owner: test, entity: things }];
                TABLES
            });
            m.migrations(MIGRATIONS);
        })
        .configure_core(|m| {
            m.rpc(
                "test.manyObjects",
                "Тест",
                engine::usecase::Access::Public,
                |ctx, _| {
                    ctx.write_own(
                        engine::table! { tier: Primary, owner: test, entity: things },
                        None,
                        engine::prelude::ChangeFrom::Start,
                        |own| own.execute("INSERT INTO pri_test_things(name) VALUES ('x')", []),
                    )?;
                    ctx.audit("SET", AuditEntity::Setting, "a.recorded", json!({}))?;
                    ctx.notify(AuditEntity::Settings, "a.recorded", "CHANGED");
                    ctx.notify(AuditEntity::Settings, "a.other", "CHANGED");
                    ctx.notify(AuditEntity::Period, "org-x", "CHANGED");
                    ctx.notify(AuditEntity::Closing, "org-x", "CHANGED");
                    ctx.notify(AuditEntity::Access, "roles", "CHANGED");
                    Ok(json!({}))
                },
            );
        })
        .build();
    t.ok("test.manyObjects", json!({}));
    let mut stmt = t
        .conn
        .prepare(
            "SELECT entity, entity_id, action FROM pri_core_audit_entries
             WHERE op_id = (SELECT MAX(id) FROM pri_core_audit_operations) ORDER BY id",
        )
        .unwrap();
    let records: Vec<(String, String, String)> = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    let records: Vec<(&str, &str, &str)> = records
        .iter()
        .map(|(e, i, a)| (e.as_str(), i.as_str(), a.as_str()))
        .collect();
    assert_eq!(
        records,
        vec![
            ("SETTING", "a.recorded", "SET"),
            ("SETTING", "a.other", "CHANGED"),
            ("ORGANIZATION", "org-x", "CHANGED"),
            ("CLOSING", "org-x", "CHANGED"),
            ("ACCESS", "roles", "CHANGED"),
        ]
    );
    let objects = count(
        &t,
        "SELECT objects FROM pri_core_audit_operations ORDER BY id DESC LIMIT 1",
    );
    assert_eq!(objects, 5);
}

/// The closing of an organization is the whole of that organization's months only: a month of
/// organization A does not take the generic record of B's closing. An organization's card and its
/// policy are two records of one object.
#[test]
fn a_whole_keeps_its_bound_and_one_object_is_counted_once() {
    use engine::audit::AuditEntity;
    let mut t = TestApp::builder()
        .configure_core(|m| {
            m.rpc(
                "test.twoOrganizations",
                "Тест",
                engine::usecase::Access::Public,
                |ctx, _| {
                    ctx.audit(
                        "CLOSE_MONTH",
                        AuditEntity::Period,
                        "org-a:2026-01",
                        json!({}),
                    )?;
                    ctx.notify(AuditEntity::Closing, "org-a", "CHANGED");
                    ctx.notify(AuditEntity::Closing, "org-b", "CHANGED");
                    ctx.audit("CREATE", AuditEntity::Catalog, "org-c", json!({}))?;
                    ctx.audit("SET_POLICY", AuditEntity::Organization, "org-c", json!({}))?;
                    Ok(json!({}))
                },
            );
        })
        .build();
    t.ok("test.twoOrganizations", json!({}));
    let mut stmt = t
        .conn
        .prepare(
            "SELECT entity, entity_id FROM pri_core_audit_entries
             WHERE op_id = (SELECT MAX(id) FROM pri_core_audit_operations) ORDER BY id",
        )
        .unwrap();
    let records: Vec<(String, String)> = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    let records: Vec<(&str, &str)> = records
        .iter()
        .map(|(e, i)| (e.as_str(), i.as_str()))
        .collect();
    assert_eq!(
        records,
        vec![
            ("PERIOD", "org-a:2026-01"),
            ("CATALOG", "org-c"),
            ("ORGANIZATION", "org-c"),
            ("CLOSING", "org-b"),
        ]
    );
    // The month of A, the card of C with its policy, and the closing of B.
    let objects = count(
        &t,
        "SELECT objects FROM pri_core_audit_operations ORDER BY id DESC LIMIT 1",
    );
    assert_eq!(objects, 3);
}
