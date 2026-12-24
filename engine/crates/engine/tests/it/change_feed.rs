//! The change feed, `changes.since` and presence in the stateless server. A committed call writes
//! its changes with their author; a dry run, a failed call, a read, a call with `x-effect: NONE`
//! and demo data seeding do not. `changes.since` continues from a cursor and answers `reset: true`
//! for another generation, a cursor older than the purge, or too many changes. A presence row lives
//! 30 s. The order of `seq` across two connections needs the full application and is not tested
//! here.

use engine::platform::base_meta::generation;
use engine::platform::change_feed::{self, KEEP_HOURS, MAX_CHANGES, PURGE_EVERY};
use engine::platform::presence::{self, TTL_SECS};
use engine::prelude::*;
use engine::testing::TestApp;
use engine::usecase::Trial;
use engine::users::{AgentGrant, TokenAccess};
use pretty_assertions::assert_eq;
use serde_json::json;

/// Every row as `(entity, id, action, user_id, user_name, session_id)`, in `seq` order.
type Row = (
    String,
    String,
    String,
    Option<String>,
    Option<String>,
    Option<String>,
);

fn feed(t: &TestApp) -> Vec<Row> {
    let mut stmt = t
        .conn
        .prepare(
            "SELECT entity, entity_id, action, user_id, user_name, session_id
             FROM sys_core_change_feed ORDER BY seq",
        )
        .unwrap();
    stmt.query_map([], |r| {
        Ok((
            r.get(0)?,
            r.get(1)?,
            r.get(2)?,
            r.get(3)?,
            r.get(4)?,
            r.get(5)?,
        ))
    })
    .unwrap()
    .collect::<Result<_, _>>()
    .unwrap()
}

fn rows(t: &TestApp) -> usize {
    feed(t).len()
}

/// A database user with a login session `session` (a row of `sys_core_auth_sessions`, as the server
/// writes it).
fn person(t: &mut TestApp, name: &str, session: &str) -> Actor {
    let mut actor = t.user(name);
    // A user after the first has no roles, so this one gets «Адміністратор», as users had before
    // the permissions.
    t.ok(
        "access.userRoles.set",
        json!({"user": actor.user_id, "roles": ["administrator"]}),
    );
    t.conn
        .execute(
            "INSERT INTO sys_core_auth_sessions(id, token_hash, user_id, created_at, last_seen_at)
             VALUES (?1, ?2, ?3, '2026-11-17T10:00:00.000Z', '2026-11-17T10:00:00.000Z')",
            rusqlite::params![
                session,
                format!("hash-{session}"),
                actor.user_id.to_string()
            ],
        )
        .unwrap();
    actor.session_id = Some(session.to_string());
    actor
}

fn counterparty(name: &str, edrpou: &str) -> Value {
    json!({"type": "counterparty", "item": {"name": name, "data": {"kind": "LEGAL", "edrpou": edrpou}}})
}

fn since(t: &mut TestApp, params: Value) -> Value {
    t.ok("changes.since", params)
}

#[test]
fn a_committed_call_writes_its_changes_with_the_author() {
    let mut t = TestApp::new();
    assert_eq!(rows(&t), 0, "a new base has no changes");
    let olena = person(&mut t, "Олена Коваль", "s-olena");
    // `user.create` by «Система» writes the user and, like every user write, an `ACCESS` row (so
    // the client reads the menu again).
    let created = feed(&t);
    assert_eq!(created.len(), 2);
    assert_eq!(created[0].0, "USER");
    assert_eq!(created[1].0, "ACCESS");
    assert_eq!(created[0].4.as_deref(), Some("Система"));
    t.changes.clear();
    let saved = t
        .call_as(
            &olena,
            "catalog.save",
            counterparty("ТОВ «Стрічка»", "40000001"),
        )
        .unwrap();
    let id = saved["id"].as_str().unwrap().to_string();
    let committed: Vec<(String, String, String)> = t
        .changes
        .iter()
        .map(|c| (c.entity.clone(), c.id.clone(), c.action.clone()))
        .collect();
    assert!(!committed.is_empty());
    let written = feed(&t).split_off(2);
    // One row for every change of the call, in order, each with the call's author.
    assert_eq!(
        written
            .iter()
            .map(|r| (r.0.clone(), r.1.clone(), r.2.clone()))
            .collect::<Vec<_>>(),
        committed
    );
    assert!(written.iter().any(|r| r.0 == "CATALOG" && r.1 == id));
    for r in &written {
        assert_eq!(r.3.as_deref(), Some(olena.user_id.to_string().as_str()));
        assert_eq!(r.4.as_deref(), Some("Олена Коваль"));
        assert_eq!(r.5.as_deref(), Some("s-olena"));
    }
}

/// Writes, reports a change and fails.
struct Fails;

impl Command for Fails {
    const EFFECT: WriteEffect = WriteEffect::Data;
    const DRY_RUN: engine::usecase::DryRun = engine::usecase::DryRun::Person;
    const NAME: &'static str = "test.fails";
    const DESCRIPTION: &'static str = "Перевірка";
    const ACCESS: engine::usecase::Access = engine::usecase::Access::Public;
    type Input = engine::usecase::NoInput;
    type Output = bool;

    fn execute(&self, _: engine::usecase::NoInput, ctx: &mut WriteCtx<'_>) -> Result<bool> {
        ctx.set_ui_prefs(json!({"fails": true}).as_object().unwrap())?;
        ctx.notify(engine::audit::AuditEntity::Catalog, "failed", "SAVED");
        Err(Error::business("Перевірка: виклик не вдався"))
    }
}

#[test]
fn a_dry_run_a_failed_call_and_a_read_write_nothing() {
    let mut t = TestApp::builder()
        .configure(|m| {
            m.usecase(Fails);
        })
        .build();
    let before = rows(&t);
    // A dry run: checked, rolled back.
    let mut params = counterparty("ТОВ «Пробний»", "40000002");
    params["dryRun"] = json!(true);
    let dry = t.ok("catalog.save", params);
    assert_eq!(dry["dryRun"], true);
    assert_eq!(rows(&t), before, "dryRun");
    t.ok("catalog.save", counterparty("ТОВ «Перший»", "40000003"));
    let after_first = rows(&t);
    assert!(after_first > before);
    // A call that failed after it wrote and reported a change.
    let err = t.err("test.fails", json!({}));
    assert_eq!(err.code, 1006, "{err:?}");
    assert_eq!(rows(&t), after_first, "a failed call");
    // reads
    t.ok("catalog.list", json!({"type": "counterparty"}));
    since(&mut t, json!({}));
    assert_eq!(rows(&t), after_first, "a read");
}

/// A trial (`Trial`, like `payroll.preview`) declared `x-effect: NONE` on a `WriteCtx`: it writes
/// inside its own dry run, so its change is neither kept nor in the feed (one that kept rows would
/// break its declaration, and the seal rejects it; see `artifacts::`).
struct NoneNotes;

impl Trial for NoneNotes {
    /// A test trial (`x-holdsWriter`).
    const CLASS: engine::usecase::TrialClass = engine::usecase::TrialClass::Interactive;
    const NAME: &'static str = "test.noneNotes";
    const DESCRIPTION: &'static str = "Перевірка";
    const ACCESS: engine::usecase::Access = engine::usecase::Access::Public;
    type Input = engine::usecase::NoInput;
    type Output = bool;

    fn execute(&self, _: engine::usecase::NoInput, ctx: &mut WriteCtx<'_>) -> Result<bool> {
        ctx.probe(|c| c.set_ui_prefs(json!({"noneNotes": true}).as_object().unwrap()))?;
        ctx.notify(engine::audit::AuditEntity::Document, "x", "SAVED");
        Ok(true)
    }
}

/// A demo module's seeder: its module writes nothing to the feed.
struct Seed;

impl Command for Seed {
    const EFFECT: WriteEffect = WriteEffect::Data;
    const DRY_RUN: engine::usecase::DryRun = engine::usecase::DryRun::Person;
    const NAME: &'static str = "test.seed";
    const DESCRIPTION: &'static str = "Перевірка";
    const ACCESS: engine::usecase::Access = engine::usecase::Access::Public;
    type Input = engine::usecase::NoInput;
    type Output = bool;

    fn execute(&self, _: engine::usecase::NoInput, ctx: &mut WriteCtx<'_>) -> Result<bool> {
        ctx.set_ui_prefs(json!({"seeded": true}).as_object().unwrap())?;
        ctx.notify(engine::audit::AuditEntity::Catalog, "seeded", "SAVED");
        Ok(true)
    }
}

#[test]
fn a_call_of_x_effect_none_and_the_seeding_of_demo_data_write_nothing() {
    let mut t = TestApp::builder()
        .configure(|m| {
            m.usecase(NoneNotes);
            m.usecase(Seed)
                .contribute::<engine::app::DemoMethods>(engine::app::DemoSeeder {
                    seed: "test.seed".into(),
                    // A method the point names belongs to the module. This test lists no templates,
                    // so the seeder stands in for both.
                    templates: "test.seed".into(),
                    extend: None,
                });
        })
        .build();
    assert!(t.app.is_seeding_method("test.seed"));
    assert!(t.app.is_seeding_method("test.noneNotes"), "the same module");
    assert!(!t.app.is_seeding_method("catalog.save"));
    // A trial keeps nothing: its writes and notification roll back with its dry run.
    t.ok("test.noneNotes", json!({}));
    assert_eq!(t.changes.last().map(|c| c.action.as_str()), None);
    t.ok("test.seed", json!({}));
    assert_eq!(rows(&t), 0);
    // Without a demo module no method is a seeding method.
    assert!(!TestApp::new().app.is_seeding_method("catalog.save"));
}

#[test]
fn changes_since_continues_a_cursor() {
    let mut t = TestApp::new();
    let first = since(&mut t, json!({}));
    let generation = first["generation"].as_str().unwrap().to_string();
    assert_eq!(first["cursor"], 0);
    assert_eq!(first["reset"], false);
    assert_eq!(first["changes"], json!([]));
    assert_eq!(first["presence"], json!([]));
    let olena = person(&mut t, "Олена Коваль", "s-olena");
    let id = t
        .call_as(
            &olena,
            "catalog.save",
            counterparty("ТОВ «Курсор»", "40000004"),
        )
        .unwrap()["id"]
        .clone();
    let next = since(&mut t, json!({"generation": generation, "cursor": 0}));
    assert_eq!(next["reset"], false);
    let changes = next["changes"].as_array().unwrap();
    let saved = changes
        .iter()
        .find(|c| c["entity"] == "CATALOG" && c["id"] == id)
        .expect("the saved counterparty");
    assert_eq!(
        saved["by"],
        json!({"userId": olena.user_id.to_string(), "name": "Олена Коваль", "sessionId": "s-olena"})
    );
    let cursor = next["cursor"].as_i64().unwrap();
    assert_eq!(cursor, change_feed::head(&t.conn).unwrap());
    assert!(cursor >= changes.len() as i64);
    // Nothing new.
    let again = since(&mut t, json!({"generation": generation, "cursor": cursor}));
    assert_eq!(again["changes"], json!([]));
    assert_eq!(again["cursor"], cursor);
    assert_eq!(again["reset"], false);
    // Without a cursor: the head again, no changes.
    let fresh = since(&mut t, json!({"generation": generation}));
    assert_eq!(fresh["cursor"], cursor);
    assert_eq!(fresh["changes"], json!([]));
}

#[test]
fn another_generation_is_a_reset() {
    let mut t = TestApp::new();
    t.ok("catalog.save", counterparty("ТОВ «Покоління»", "40000005"));
    let other = since(
        &mut t,
        json!({"generation": "00000000-0000-4000-8000-000000000000", "cursor": 0}),
    );
    assert_eq!(other["reset"], true);
    assert_eq!(other["changes"], json!([]));
    assert_eq!(other["cursor"], change_feed::head(&t.conn).unwrap());
    // Resetting the database gives it a new generation, so a cursor of the old one answers with a
    // reset.
    let old = generation(&t.conn).unwrap();
    t.ok("system.reset", json!({}));
    let after = since(&mut t, json!({"generation": old, "cursor": 0}));
    assert_eq!(after["reset"], true);
    assert_ne!(after["generation"], json!(old));
}

#[test]
fn the_server_records_its_changes_and_a_replaced_base() {
    let mut t = TestApp::new();
    let olena = person(&mut t, "Олена Коваль", "s-olena");
    let before = since(&mut t, json!({}));
    let (g0, c0) = (before["generation"].clone(), before["cursor"].clone());
    let app = t.app.clone();
    app.record_changes(&mut t.conn, &olena, &[Change::new("*", "base", "RESET")])
        .unwrap();
    let star = since(&mut t, json!({"generation": g0, "cursor": c0}));
    assert_eq!(star["changes"][0]["entity"], "*");
    assert_eq!(star["changes"][0]["action"], "RESET");
    assert_eq!(star["changes"][0]["by"]["sessionId"], "s-olena");
    // A restored file: a new generation and `*` in one transaction.
    let cursor = star["cursor"].clone();
    let renewed = app
        .record_base_replaced(&mut t.conn, &olena, "RESTORED")
        .unwrap();
    assert_ne!(json!(renewed), g0);
    let after = since(&mut t, json!({"generation": g0, "cursor": cursor}));
    assert_eq!(after["reset"], true, "the old generation");
    assert_eq!(after["generation"], json!(renewed));
    let last = feed(&t).pop().unwrap();
    assert_eq!((last.0.as_str(), last.2.as_str()), ("*", "RESTORED"));
}

#[test]
fn a_cursor_older_than_the_purge_is_a_reset() {
    let mut t = TestApp::new();
    let app = t.app.clone();
    let changes: Vec<Change> = (0..5)
        .map(|i| Change::new("CATALOG", format!("c{i}"), "SAVED"))
        .collect();
    for c in &changes {
        app.record_changes(&mut t.conn, Actor::system(), std::slice::from_ref(c))
            .unwrap();
    }
    let head = change_feed::head(&t.conn).unwrap();
    let g = generation(&t.conn).unwrap();
    // Beyond the last 2 rows: the first 3 go.
    let cutoff = "2000-01-01T00:00:00.000Z";
    assert_eq!(change_feed::purge_with(&t.conn, cutoff, 2).unwrap(), 3);
    assert_eq!(change_feed::purged(&t.conn).unwrap(), head - 2);
    let lost = since(&mut t, json!({"generation": g, "cursor": head - 3}));
    assert_eq!(lost["reset"], true, "a change after the cursor was purged");
    assert_eq!(lost["cursor"], head);
    let kept = since(&mut t, json!({"generation": g, "cursor": head - 2}));
    assert_eq!(kept["reset"], false, "the cursor saw every purged change");
    let ids: Vec<&str> = kept["changes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["c3", "c4"]);
    // Everything older than 24 hours is purged, but the head stays.
    let later = chrono::Utc::now() + chrono::Duration::hours(KEEP_HOURS + 1);
    assert_eq!(change_feed::purge(&t.conn, later).unwrap(), 2);
    assert_eq!(rows(&t), 0);
    assert_eq!(change_feed::head(&t.conn).unwrap(), head);
    let current = since(&mut t, json!({"generation": g, "cursor": head}));
    assert_eq!(current["reset"], false);
    assert_eq!(current["changes"], json!([]));
    let behind = since(&mut t, json!({"generation": g, "cursor": head - 1}));
    assert_eq!(behind["reset"], true);
    // A younger feed is not purged by age.
    app.record_changes(&mut t.conn, Actor::system(), &changes[..1])
        .unwrap();
    assert_eq!(change_feed::purge(&t.conn, chrono::Utc::now()).unwrap(), 0);
    // A cursor ahead of the feed (a different database) also starts over.
    let ahead = since(&mut t, json!({"generation": g, "cursor": head + 100}));
    assert_eq!(ahead["reset"], true);
}

/// The feed of a database purges itself once per [`PURGE_EVERY`] of its own changes: the changes of
/// the other databases of the process neither bring its purge nearer nor take its turn.
#[test]
fn a_feed_is_purged_by_the_count_of_its_own_changes() {
    let mut t = TestApp::new();
    let mut other = TestApp::new();
    let app = t.app.clone();
    let one = [Change::new("CATALOG", "c", "SAVED")];
    // A row older than the feed keeps.
    engine::testing::unguarded(|| {
        t.conn.execute(
            "INSERT INTO sys_core_change_feed(at, entity, entity_id, action)
             VALUES ('2000-01-01T00:00:00.000Z', '*', '', 'RESET')",
            [],
        )
    })
    .unwrap();
    let old = change_feed::head(&t.conn).unwrap();
    while change_feed::head(&t.conn).unwrap() < PURGE_EVERY - 1 {
        app.record_changes(&mut t.conn, Actor::system(), &one)
            .unwrap();
        for _ in 0..2 {
            other
                .app
                .clone()
                .record_changes(&mut other.conn, Actor::system(), &one)
                .unwrap();
        }
    }
    assert_eq!(change_feed::purged(&t.conn).unwrap(), 0, "purged too early");
    app.record_changes(&mut t.conn, Actor::system(), &one)
        .unwrap();
    assert_eq!(change_feed::purged(&t.conn).unwrap(), old, "the old row");
    assert_eq!(change_feed::head(&t.conn).unwrap(), PURGE_EVERY);
}

#[test]
fn more_than_500_changes_are_a_reset() {
    let mut t = TestApp::new();
    let app = t.app.clone();
    let g = generation(&t.conn).unwrap();
    let many: Vec<Change> = (0..=MAX_CHANGES)
        .map(|i| Change::new("DOCUMENT", format!("d{i}"), "POSTED"))
        .collect();
    app.record_changes(&mut t.conn, Actor::system(), &many[..MAX_CHANGES])
        .unwrap();
    let all = since(&mut t, json!({"generation": g, "cursor": 0}));
    assert_eq!(all["reset"], false);
    assert_eq!(all["changes"].as_array().unwrap().len(), MAX_CHANGES);
    app.record_changes(&mut t.conn, Actor::system(), &many[MAX_CHANGES..])
        .unwrap();
    let too_many = since(&mut t, json!({"generation": g, "cursor": 0}));
    assert_eq!(too_many["reset"], true);
    assert_eq!(too_many["changes"], json!([]));
    assert_eq!(too_many["cursor"], (MAX_CHANGES + 1) as i64);
}

#[test]
fn presence_lives_a_minute() {
    let mut t = TestApp::new();
    let olena = person(&mut t, "Олена Коваль", "s-olena");
    let petro = person(&mut t, "Петро Бондар", "s-petro");
    let doc = "document:0198a3c4-1111-7000-8000-000000000001";
    let bare = "0198a3c4-1111-7000-8000-000000000001";
    t.call_as(
        &olena,
        "presence.set",
        json!({"object": doc, "mode": "edit"}),
    )
    .unwrap();
    t.call_as(&petro, "presence.set", json!({"object": doc}))
        .unwrap();
    let seen = since(&mut t, json!({"watch": [doc, bare, "catalog:nobody"]}));
    let users = |i: usize| seen["presence"][i]["users"].clone();
    let both = json!([
        {"userId": olena.user_id.to_string(), "name": "Олена Коваль", "sessionId": "s-olena", "mode": "edit"},
        {"userId": petro.user_id.to_string(), "name": "Петро Бондар", "sessionId": "s-petro", "mode": "view"},
    ]);
    assert_eq!(seen["presence"][0]["object"], doc);
    assert_eq!(users(0), both);
    assert_eq!(users(1), both, "the bare id matches too");
    assert_eq!(
        seen["presence"][2],
        json!({"object": "catalog:nobody", "users": []})
    );
    // A row is visible for half a minute after its update and no longer, so a closed browser is
    // forgotten (three client heartbeats, one every 10 s: `ChangePoller.presenceInterval`; with a
    // minute, a closed browser would be named for tens of seconds).
    assert_eq!(TTL_SECS, 30);
    let now = chrono::Utc::now();
    presence::set(
        &t.conn,
        "s-petro",
        Some(doc),
        "view",
        now - chrono::Duration::seconds(TTL_SECS + 1),
    )
    .unwrap();
    let names = |t: &TestApp, at| -> Vec<String> {
        presence::of_objects(&t.conn, &[doc.to_string()], at).unwrap()[0]
            .users
            .iter()
            .map(|u| u.name.clone())
            .collect()
    };
    assert_eq!(names(&t, now), ["Олена Коваль"]);
    // By session, for «Хто працює» of the server.
    assert_eq!(
        presence::live(&t.conn, now).unwrap(),
        [presence::SessionPresence {
            session_id: "s-olena".into(),
            object: doc.into(),
            mode: "edit".into(),
        }]
    );
    assert_eq!(
        names(&t, now - chrono::Duration::seconds(2)),
        ["Олена Коваль", "Петро Бондар"],
        "59 s after its update the row still lives"
    );
    // Presence lives in the process memory; the database has no table for it.
    let tables: i64 = t
        .conn
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE name = 'sys_core_presence'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(tables, 0);
    // Without `object`, the session's row is removed.
    t.call_as(&olena, "presence.set", json!({})).unwrap();
    assert_eq!(names(&t, chrono::Utc::now()), Vec::<String>::new());
    // An ended session is not shown; the server deletes the row of a session that ended.
    t.call_as(&petro, "presence.set", json!({"object": doc}))
        .unwrap();
    t.conn
        .execute(
            "UPDATE sys_core_auth_sessions SET ended_at = '2026-11-17T11:00:00.000Z' WHERE id = 's-petro'",
            [],
        )
        .unwrap();
    assert_eq!(names(&t, chrono::Utc::now()), Vec::<String>::new());
    let count =
        |t: &TestApp| -> usize { presence::live(&t.conn, chrono::Utc::now()).unwrap().len() };
    // The server removes at once the marks of all the sessions it ended (a restored copy) …
    t.call_as(&olena, "presence.set", json!({"object": doc}))
        .unwrap();
    assert_eq!(count(&t), 2);
    presence::remove_ended(&t.conn).unwrap();
    assert_eq!(count(&t), 1, "the open session keeps its mark");
    // … and the mark of a single ended session.
    presence::remove_session(&t.conn, "s-olena").unwrap();
    assert_eq!(count(&t), 0);
    // Another database (another generation) does not see this one's marks.
    let other = TestApp::new();
    assert!(
        presence::live(&other.conn, chrono::Utc::now())
            .unwrap()
            .is_empty()
    );
}

#[test]
fn presence_set_writes_neither_the_journal_nor_the_feed() {
    let mut t = TestApp::new();
    let olena = person(&mut t, "Олена Коваль", "s-olena");
    let ops = |t: &TestApp| -> i64 {
        t.conn
            .query_row("SELECT COUNT(*) FROM pri_core_audit_operations", [], |r| {
                r.get(0)
            })
            .unwrap()
    };
    let (ops0, feed0) = (ops(&t), rows(&t));
    let doc = "document:0198a3c4-1111-7000-8000-000000000002";
    t.call_as(&olena, "presence.set", json!({"object": doc}))
        .unwrap();
    assert_eq!((ops(&t), rows(&t)), (ops0, feed0));
    // A wrong object is 1001 on the field.
    let err = t
        .call_as(&olena, "presence.set", json!({"object": "document:x"}))
        .unwrap_err();
    assert_eq!(err.code, 1001);
    assert_eq!(err.data["messages"][0]["field"], "object");
    // Without a login session (login optional), nothing is marked.
    t.ok("presence.set", json!({"object": doc}));
    assert_eq!(
        presence::live(&t.conn, chrono::Utc::now()).unwrap().len(),
        1
    );
    // `watch` takes at most 20 objects.
    let many: Vec<String> = (0..21).map(|i| format!("catalog:{i}")).collect();
    let err = t.err("changes.since", json!({"watch": many}));
    assert_eq!(err.code, 1001);
    assert_eq!(err.data["messages"][0]["field"], "watch");
}

#[test]
fn an_agent_token_for_reading_may_poll_the_feed() {
    let mut t = TestApp::new();
    let mut agent = person(&mut t, "Олена Коваль", "agent-token:t1");
    agent.agent = Some(AgentGrant::stored("t1", TokenAccess::Read));
    let polled = t.call_as(&agent, "changes.since", json!({"cursor": 0}));
    assert!(polled.is_ok(), "{polled:?}");
    // Presence is for people (a read from process memory, `x-agent: NEVER`): no agent token can set
    // it, not even a write token.
    for access in [TokenAccess::Read, TokenAccess::Write] {
        agent.agent = Some(AgentGrant::stored("t1", access));
        let err = t
            .call_as(
                &agent,
                "presence.set",
                json!({"object": "document:0198a3c4-1111-7000-8000-000000000003"}),
            )
            .unwrap_err();
        assert_eq!(err.code, 1007, "{err:?}");
        assert_eq!(err.data["reason"], "ADMIN", "{err:?}");
    }
}

#[test]
fn changes_since_reports_the_build_of_the_server() {
    let mut t = TestApp::new();
    let version = t.app.version().to_string();
    assert_eq!(since(&mut t, json!({}))["build"], json!(version));
    let mut t = TestApp::builder()
        .server_build("0.13.0 v0.13.0-5-gabc 2026-11-17")
        .build();
    assert_eq!(
        since(&mut t, json!({}))["build"],
        "0.13.0 v0.13.0-5-gabc 2026-11-17"
    );
    assert_eq!(t.app.server_build(), "0.13.0 v0.13.0-5-gabc 2026-11-17");
}
