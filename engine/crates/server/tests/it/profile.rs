//! The profile `server` (`ledgerd serve --data-dir`): the opening policy (`--migrations external`
//! and `ledgerd migrate`), the copy before an upgrade, made once under the lock of the database,
//! the daily copy on a connection of its own, the loopback without privileges, and the client
//! address taken from the trusted proxies only.

use std::net::SocketAddr;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crate::build_app;
use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::http::Request;
use chrono::{NaiveDate, NaiveDateTime};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use server::app_mode::{ServerConfig, open_state, server_state};
use server::directory::{MigrateWhich, OpenPolicy, Upgrade};
use server::paths::Layout;
use server::profile::TrustedProxies;
use server::{AppState, Caller, OriginPolicy, router};
use tower::ServiceExt;

fn data_dir() -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix("oblik-profile-")
        .tempdir()
        .expect("temporary data directory")
}

fn server(dir: &Path, app: engine::App, migrations: OpenPolicy) -> AppState {
    crate::app_client::with_admin(
        server_state(
            app,
            Layout::new(dir),
            &ServerConfig {
                port: 8080,
                migrations,
                trusted_proxies: TrustedProxies::parse(["10.0.0.5"]).unwrap(),
                ..ServerConfig::default()
            },
        )
        .expect("server state"),
    )
}

fn app() -> engine::App {
    build_app(None).expect("app")
}

/// A caller from a remote address (never «this computer»).
fn remote(token: Option<&str>) -> Caller {
    Caller {
        token: token.map(str::to_string),
        peer: "198.51.100.20".into(),
        agent: String::new(),
    }
}

async fn call(state: &AppState, token: Option<&str>, method: &str, params: Value) -> Value {
    let body = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
    state
        .dispatch_as(body.to_string(), remote(token))
        .await
        .response
        .expect("a response")
}

#[track_caller]
fn result(v: Value) -> Value {
    assert!(v.get("error").is_none(), "unexpected error: {v:#}");
    v["result"].clone()
}

#[track_caller]
fn error(v: Value) -> Value {
    assert!(v.get("result").is_none(), "an error expected: {v:#}");
    v["error"].clone()
}

/// A new empty database with its first user logged in: `(base id, token)`.
async fn base_with_user(state: &AppState, name: &str) -> (String, String) {
    let r = result(
        call(
            state,
            None,
            "infobase.create",
            json!({"serverPassword": crate::app_client::ADMIN_PASSWORD, "name": name, "template": "empty", "firstUser": {"name": "Анна Коваль", "password": crate::app_client::PASSWORD}}),
        )
        .await,
    );
    (
        r["id"].as_str().unwrap().to_string(),
        r["token"].as_str().unwrap().to_string(),
    )
}

/// The module of a newer version. With `migration`, its tables come with a simple change generated
/// from their declarations (`Touches::Schema`), a slow input migration fills one of them
/// (`Touches::Inputs`), and its seeder writes a row through `write_own`. Without it, there is only
/// a new seeder, which writes nothing.
struct Upgrade1 {
    migration: bool,
}

const PROFTEST_ROWS: engine::storage::Table = engine::table! {
    tier: Primary, owner: proftest, entity: rows,
    columns: { n: Integer [pk] },
};
const PROFTEST_SEEDS: engine::storage::Table = engine::table! {
    tier: Primary, owner: proftest, entity: seeds,
    columns: { id: Integer [pk], at: Text },
};

/// The tables of the newer version: the rows of the migration and the marks of the seeder.
const PROFTEST_TABLES: &[engine::storage::Table] = &[PROFTEST_ROWS, PROFTEST_SEEDS];

static ROWS_MIGRATIONS: std::sync::LazyLock<Vec<store::Migration>> =
    std::sync::LazyLock::new(|| {
        vec![
            engine::testing::generated_migration("proftest_e9_002", PROFTEST_TABLES),
            store::Migration::changing(
                "proftest_e9_003_rows",
                "WITH RECURSIVE c(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM c WHERE n < 200000)
                 INSERT INTO pri_proftest_rows(n) SELECT n FROM c;",
                store::Touches::Inputs {
                    schema: &[],
                    inputs: &[PROFTEST_ROWS],
                },
            ),
        ]
    });

impl engine::Module for Upgrade1 {
    fn manifest(&self) -> engine::Manifest {
        engine::Manifest::new("proftest", "proftest")
            .applies_to_all("тестова реєстрація")
            .version("0.1.0")
    }
    fn register(&self, m: &mut engine::ModuleBuilder<'_>) {
        let migration = self.migration;
        if migration {
            m.tables(PROFTEST_TABLES);
            m.migrations(ROWS_MIGRATIONS.as_slice());
        }
        m.seed(engine::app::Seed::run("proftest.seeded", move |ctx| {
            if migration {
                ctx.write_own(
                    PROFTEST_SEEDS,
                    None,
                    engine::prelude::ChangeFrom::Start,
                    |own| own.execute("INSERT INTO pri_proftest_seeds(at) VALUES ('now')", []),
                )?;
            }
            Ok(())
        }));
    }
}

fn newer_app(migration: bool) -> engine::App {
    crate::app_builder()
        .module(Upgrade1 { migration })
        .build()
        .expect("the newer application builds")
}

fn backups_of(dir: &Path, id: &str, reason: &str) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(Layout::new(dir).backups_dir(id))
        .map(|d| {
            d.filter_map(|e| e.ok())
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|n| n.contains(reason) && n.ends_with(".db"))
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names
}

fn seeded_rows(dir: &Path, id: &str) -> i64 {
    let conn = rusqlite::Connection::open(Layout::new(dir).base_file(id)).unwrap();
    conn.query_row("SELECT count(*) FROM pri_proftest_seeds", [], |r| r.get(0))
        .unwrap()
}

/// With `--migrations external`, a database from an older build is 1009 `UPGRADING` (the server
/// changes nothing). After `ledgerd migrate` it opens; the seeder has run once and the
/// `before-upgrade` copy has been made.
#[tokio::test]
async fn an_old_base_is_upgrading_until_migrate_with_external_migrations() {
    let dir = data_dir();
    let (id, token) = {
        let old = server(dir.path(), app(), OpenPolicy::default());
        base_with_user(&old, "Стара база").await
    };
    let new = server(dir.path(), newer_app(true), OpenPolicy::RequireCurrent);
    let e = error(
        call(
            &new,
            Some(&token),
            "catalog.list",
            json!({"type": "counterparty"}),
        )
        .await,
    );
    assert_eq!(e["code"], 1009, "{e}");
    assert_eq!(e["data"]["kind"], "UPGRADING", "{e}");
    // Logging in to a database being upgraded says the same.
    let users = error(call(&new, None, "auth.user.list", json!({"baseId": id})).await);
    assert_eq!(users["data"]["kind"], "UPGRADING", "{users}");
    // Nothing was changed or copied.
    assert!(backups_of(dir.path(), &id, "before-upgrade").is_empty());
    let applied: i64 = rusqlite::Connection::open(Layout::new(dir.path()).base_file(&id))
        .unwrap()
        .query_row(
            "SELECT count(*) FROM sys_core_migrations WHERE id LIKE 'proftest_%'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(applied, 0);

    let done = server::directory::migrate(
        &newer_app(true),
        &Layout::new(dir.path()),
        &MigrateWhich::All,
    )
    .unwrap();
    assert_eq!(done.len(), 1);
    assert!(
        matches!(&done[0].outcome, Ok(Upgrade::Upgraded { backup: Some(_) })),
        "{:?}",
        done[0].outcome
    );
    assert_eq!(backups_of(dir.path(), &id, "before-upgrade").len(), 1);
    let list = result(
        call(
            &new,
            Some(&token),
            "catalog.list",
            json!({"type": "counterparty"}),
        )
        .await,
    );
    assert!(list["items"].is_array(), "{list}");
    assert_eq!(seeded_rows(dir.path(), &id), 1);
    // A second run has nothing to do.
    let again = server::directory::migrate(
        &newer_app(true),
        &Layout::new(dir.path()),
        &MigrateWhich::One(id.clone()),
    )
    .unwrap();
    assert!(matches!(again[0].outcome, Ok(Upgrade::Current)));
    assert_eq!(backups_of(dir.path(), &id, "before-upgrade").len(), 1);
    // An unknown database is an error of the command.
    let none = server::directory::migrate(
        &newer_app(true),
        &Layout::new(dir.path()),
        &MigrateWhich::One("nemaie-0000".into()),
    );
    assert!(none.is_err());
}

/// «Current» means every migration *and* every seeder of this build, so a database missing only a
/// new seeder is upgrading too.
#[tokio::test]
async fn a_base_without_a_new_seeder_is_not_current() {
    let dir = data_dir();
    let (_, token) = {
        let old = server(dir.path(), app(), OpenPolicy::default());
        base_with_user(&old, "Без сідера").await
    };
    let new = server(dir.path(), newer_app(false), OpenPolicy::RequireCurrent);
    let e = error(
        call(
            &new,
            Some(&token),
            "catalog.list",
            json!({"type": "counterparty"}),
        )
        .await,
    );
    assert_eq!(e["data"]["kind"], "UPGRADING", "{e}");
    server::directory::migrate(
        &newer_app(false),
        &Layout::new(dir.path()),
        &MigrateWhich::All,
    )
    .unwrap();
    result(
        call(
            &new,
            Some(&token),
            "catalog.list",
            json!({"type": "counterparty"}),
        )
        .await,
    );
}

/// The default policy upgrades on opening. Two servers (two processes) opening the old database at
/// the same time upgrade it once and make one `before-upgrade` copy, because the copy is made under
/// the migration lock, after checking again there.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn two_openings_of_an_old_base_make_one_copy_before_the_upgrade() {
    let dir = data_dir();
    let (id, token) = {
        let old = server(dir.path(), app(), OpenPolicy::default());
        base_with_user(&old, "Дві копії").await
    };
    let a = server(dir.path(), newer_app(true), OpenPolicy::default());
    let b = server(dir.path(), newer_app(true), OpenPolicy::default());
    let (ra, rb) = tokio::join!(
        call(
            &a,
            Some(&token),
            "catalog.list",
            json!({"type": "counterparty"})
        ),
        call(
            &b,
            Some(&token),
            "catalog.list",
            json!({"type": "counterparty"})
        ),
    );
    for r in [ra, rb] {
        // On a slow machine one of them may have waited past `busy_timeout`; it is then told to
        // retry.
        if r["error"]["code"] == 1009 {
            assert_eq!(r["error"]["data"]["kind"], "UPGRADING", "{r}");
        } else {
            result(r);
        }
    }
    assert_eq!(
        backups_of(dir.path(), &id, "before-upgrade").len(),
        1,
        "one copy before the upgrade"
    );
    assert_eq!(seeded_rows(dir.path(), &id), 1);
}

/// The daily copy is a queue job at the database's own time of day (not the first call of a day,
/// which falls in the morning peak), and only for a database changed since its last daily copy. A
/// database that stays open in the pool for days gets one a day without being reopened.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_changed_base_gets_its_daily_copy_at_its_moment_of_the_day() {
    use server::jobs::JobKind;
    use server::jobs::maintenance::{Schedule, moment_of};
    let dir = data_dir();
    let s = server(dir.path(), app(), OpenPolicy::default());
    let (id, token) = base_with_user(&s, "Щоденна").await;
    let moment = moment_of(&id);
    let today = chrono::Local::now().date_naive();
    let clock = Arc::new(std::sync::Mutex::new(today.and_time(moment)));
    {
        let clock = clock.clone();
        s.services()
            .bases()
            .unwrap()
            .set_clock(move || *clock.lock().unwrap());
    }
    let mut schedule = Schedule::new(s.job_server());
    let tick = |schedule: &mut Schedule, at: NaiveDateTime| {
        *clock.lock().unwrap() = at;
        schedule.tick(&s.live(), at);
        assert!(
            s.services()
                .jobs
                .wait_for(JobKind::DailyCopy, None, Duration::from_secs(30))
        );
    };
    let minute = chrono::Duration::minutes(1);
    let first = today.and_time(moment);
    if moment >= chrono::NaiveTime::from_hms_opt(0, 1, 0).unwrap() {
        tick(&mut schedule, first - minute);
        assert!(
            backups_of(dir.path(), &id, "daily").is_empty(),
            "before its moment"
        );
    }
    tick(&mut schedule, first + minute);
    assert_eq!(
        backups_of(dir.path(), &id, "daily").len(),
        1,
        "at its moment"
    );
    // Later the same day there is no new copy.
    tick(&mut schedule, first + chrono::Duration::hours(2));
    assert_eq!(backups_of(dir.path(), &id, "daily").len(), 1);
    // The next day nothing has changed, so there is no copy (the checkpoint after the copy moved
    // the time of the file, not its changes).
    tick(&mut schedule, first + chrono::Duration::days(1) + minute);
    assert_eq!(
        backups_of(dir.path(), &id, "daily").len(),
        1,
        "an idle base"
    );
    // After a change, the next day gets a copy, and the database stayed open.
    result(
        call(
            &s,
            Some(&token),
            "catalog.save",
            json!({"type": "counterparty", "item": {"name": "ТОВ «Нова»", "data": {"kind": "LEGAL"}}}),
        )
        .await,
    );
    assert!(s.services().pool.is_open(&id));
    tick(&mut schedule, first + chrono::Duration::days(2) + minute);
    assert_eq!(backups_of(dir.path(), &id, "daily").len(), 2);
    assert!(s.services().pool.is_open(&id), "the base was not reopened");
    // If the last copy is a day old, a new one is made immediately, regardless of the time of day
    // (the server was stopped at that moment).
    result(
        call(
            &s,
            Some(&token),
            "catalog.save",
            json!({"type": "counterparty", "item": {"name": "ТОВ «Ще одна»", "data": {"kind": "LEGAL"}}}),
        )
        .await,
    );
    tick(
        &mut schedule,
        first + chrono::Duration::days(3) + chrono::Duration::hours(1),
    );
    assert_eq!(backups_of(dir.path(), &id, "daily").len(), 3);
}

/// A closed database is copied on its turn too, because the copy does not need it open in the pool;
/// otherwise it would wait for its next call.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_closed_base_is_copied_without_being_opened() {
    let dir = data_dir();
    let s = server(dir.path(), app(), OpenPolicy::default());
    let (id, _token) = base_with_user(&s, "Щоденна").await;
    s.services().pool.set_limits(server::PoolLimits {
        idle_close: Duration::ZERO,
        ..server::PoolLimits::default()
    });
    wait_for(|| {
        s.services().pool.sweep();
        !s.services().pool.is_open(&id)
    });
    let made = server::jobs::maintenance::daily_copy(&s.live(), &id).unwrap();
    assert!(made.is_some());
    assert_eq!(backups_of(dir.path(), &id, "daily").len(), 1);
    assert!(!s.services().pool.is_open(&id), "not opened for the copy");
    // A second run the same day does nothing.
    assert_eq!(
        server::jobs::maintenance::daily_copy(&s.live(), &id).unwrap(),
        None
    );
}

fn at(y: i32, m: u32, d: u32, h: u32) -> NaiveDateTime {
    NaiveDate::from_ymd_opt(y, m, d)
        .unwrap()
        .and_hms_opt(h, 0, 0)
        .unwrap()
}

#[track_caller]
fn wait_for(done: impl Fn() -> bool) {
    let until = Instant::now() + Duration::from_secs(30);
    while !done() {
        assert!(Instant::now() < until, "timed out");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Copying a large database (`VACUUM INTO` on a separate connection) does not block a write to it:
/// the write commits while the copy is still being made.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_copy_of_a_large_base_does_not_hold_a_write() {
    let dir = data_dir();
    let s = server(dir.path(), app(), OpenPolicy::default());
    let (id, token) = base_with_user(&s, "Велика").await;
    let layout = Layout::new(dir.path());
    let file = layout.base_file(&id);
    {
        // ~160 MB of data, written past the engine (a raw connection: no write guard)
        let conn = rusqlite::Connection::open(&file).unwrap();
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS ballast(b BLOB);
             WITH RECURSIVE c(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM c WHERE n < 160)
             INSERT INTO ballast SELECT randomblob(1048576) FROM c;",
        )
        .unwrap();
    }
    let finished = Arc::new(AtomicBool::new(false));
    let copier = {
        let (layout, id, file, finished) =
            (layout.clone(), id.clone(), file.clone(), finished.clone());
        std::thread::spawn(move || {
            // The copy is made for a day that has none yet. The thread plays another process, so it
            // opens its own connection to the catalog.
            let catalog = server::catalog::Catalog::open_file(&layout.catalog_file()).unwrap();
            let made = server::jobs::maintenance::daily_copy_of(
                &catalog,
                &layout,
                &id,
                &file,
                at(2030, 1, 2, 9),
                |copy| Some(copy()),
            );
            finished.store(true, Ordering::SeqCst);
            made
        })
    };
    // The copy has started: its partial file is there.
    wait_for(|| {
        assert!(
            !finished.load(Ordering::SeqCst),
            "the copy ended before it was seen"
        );
        std::fs::read_dir(layout.backups_dir(&id)).is_ok_and(|d| {
            d.filter_map(|e| e.ok())
                .any(|e| e.file_name().to_string_lossy().ends_with(".partial"))
        })
    });
    let started = Instant::now();
    let saved = result(
        call(
            &s,
            Some(&token),
            "catalog.save",
            json!({"type": "counterparty", "item": {"name": "ТОВ «Під час копії»", "data": {"kind": "LEGAL"}}}),
        )
        .await,
    );
    let took = started.elapsed();
    let copying = !finished.load(Ordering::SeqCst);
    let made = copier.join().unwrap().unwrap();
    assert!(saved["id"].is_string());
    assert!(copying, "the write waited for the copy ({took:?})");
    assert!(made.is_some_and(|f| f.ends_with("_daily.db")));
}

/// In the profile `server` a request from the loopback is not «this computer»: no
/// `server.shutdown` (the method does not exist there), no `bug.token.get` without a login. The
/// desktop keeps both.
#[tokio::test]
async fn the_loopback_gives_no_privileges_on_a_server() {
    let dir = data_dir();
    let s = server(dir.path(), app(), OpenPolicy::default());
    let loopback: SocketAddr = "127.0.0.1:50000".parse().unwrap();
    let stop = post(
        &s,
        loopback,
        &[],
        None,
        "server.shutdown",
        json!({"force": true}),
    )
    .await;
    assert_eq!(stop["error"]["code"], -32601, "{stop}");
    let stopped = tokio::time::timeout(Duration::from_millis(200), s.shutdown_requested()).await;
    assert!(stopped.is_err(), "the server was not told to stop");
    let tokens = post(&s, loopback, &[], None, "bug.token.get", json!({})).await;
    assert_eq!(tokens["error"]["code"], 1007, "{tokens}");
    let status = post(&s, loopback, &[], None, "auth.status.get", json!({})).await;
    assert_eq!(status["result"]["network"]["local"], false, "{status}");
    // Even a caller that says «local» (an in-process tool) cannot shut down a server.
    let local = s
        .dispatch_as(
            json!({"jsonrpc": "2.0", "id": 1, "method": "server.shutdown", "params": {}})
                .to_string(),
            Caller::local(),
        )
        .await
        .response
        .unwrap();
    assert_eq!(local["error"]["code"], -32601, "{local}");

    // The desktop: the loopback is the accountant's computer.
    let ddir = data_dir();
    let desktop = crate::app_client::with_admin(
        open_state(
            app(),
            Layout::new(ddir.path()),
            None,
            OriginPolicy::own_origin(17380),
            17380,
        )
        .unwrap(),
    )
    .with_auth(server::AuthMode::Required);
    let status = post(&desktop, loopback, &[], None, "auth.status.get", json!({})).await;
    assert_eq!(status["result"]["network"]["local"], true, "{status}");
    let tokens = post(&desktop, loopback, &[], None, "bug.token.get", json!({})).await;
    assert_ne!(tokens["error"]["code"], 1007, "{tokens}");
}

/// `system.info.get.mode` names the profile: `"server"` for `serve --data-dir`, `"app"` for
/// `ledgerd app`, `"single"` for `serve --db` (the client shows «Зупинити програму» in `"app"`
/// only).
#[tokio::test]
async fn system_info_names_the_profile() {
    let dir = data_dir();
    let s = server(dir.path(), app(), OpenPolicy::default());
    let info = result(call(&s, None, "system.info.get", json!({})).await);
    assert_eq!(info["mode"], "server", "{info}");
    let (_, token) = base_with_user(&s, "Профіль").await;
    let info = result(call(&s, Some(&token), "system.info.get", json!({})).await);
    assert_eq!(info["mode"], "server", "{info}");
    assert_eq!(info["baseName"], "Профіль", "{info}");

    let ddir = data_dir();
    let desktop = crate::app_client::with_admin(
        open_state(
            app(),
            Layout::new(ddir.path()),
            None,
            OriginPolicy::own_origin(17381),
            17381,
        )
        .unwrap(),
    );
    let info = result(call(&desktop, None, "system.info.get", json!({})).await);
    assert_eq!(info["mode"], "app", "{info}");

    let single_app = build_app(Some(":memory:")).unwrap();
    let conn = single_app.open_in_memory().unwrap();
    let single = crate::app_client::with_admin(AppState::new(single_app, conn));
    let info = result(call(&single, None, "system.info.get", json!({})).await);
    assert_eq!(info["mode"], "single", "{info}");
}

/// The client address (used by the session journal and login limits) comes from `X-Forwarded-For`
/// only when the connection is from a trusted proxy; otherwise it is the connection's address,
/// whatever the header says.
#[tokio::test]
async fn the_client_address_comes_from_a_trusted_proxy_only() {
    let dir = data_dir();
    let s = server(dir.path(), app(), OpenPolicy::default());
    let proxy: SocketAddr = "10.0.0.5:41000".parse().unwrap();
    let created = post(
        &s,
        proxy,
        &[("x-forwarded-for", "203.0.113.7")],
        None,
        "infobase.create",
        json!({"serverPassword": crate::app_client::ADMIN_PASSWORD, "name": "Адреси", "template": "empty", "firstUser": {"name": "Анна Коваль", "password": crate::app_client::PASSWORD}}),
    )
    .await;
    let base = created["result"]["id"].as_str().unwrap().to_string();
    let anna = created["result"]["token"].as_str().unwrap().to_string();
    // A direct client that forges the header.
    let users = result(call(&s, None, "auth.user.list", json!({"baseId": base})).await);
    let user = users["users"][0]["id"].clone();
    let direct: SocketAddr = "198.51.100.9:52000".parse().unwrap();
    let login = post(
        &s,
        direct,
        &[("x-forwarded-for", "10.0.0.5")],
        None,
        "auth.login",
        json!({"baseId": base, "userId": user, "password": crate::app_client::PASSWORD}),
    )
    .await;
    assert!(login["result"]["token"].is_string(), "{login}");
    // A loopback client through no proxy: its address, not «local».
    let loopback: SocketAddr = "127.0.0.1:53000".parse().unwrap();
    post(
        &s,
        loopback,
        &[],
        None,
        "auth.login",
        json!({"baseId": base, "userId": user, "password": crate::app_client::PASSWORD}),
    )
    .await;
    let list = post(
        &s,
        proxy,
        &[("x-forwarded-for", "203.0.113.7")],
        Some(&anna),
        "session.list",
        json!({}),
    )
    .await;
    let mut peers: Vec<String> = list["result"]
        .as_array()
        .unwrap_or_else(|| panic!("{list}"))
        .iter()
        .map(|r| r["peer"].as_str().unwrap().to_string())
        .collect();
    peers.sort();
    assert_eq!(
        peers,
        ["127.0.0.1", "198.51.100.9", "203.0.113.7"],
        "{list}"
    );
}

/// Behind a local nginx not listed in `--trusted-proxy`, `ledgerd serve --db` or `ledgerd app`
/// would see every client of the proxy on the loopback as «this computer» (able to set the first
/// password of a user without one). A request with `X-Forwarded-For` is rejected there with the way
/// out; without the header the loopback is still this computer.
#[tokio::test]
async fn a_forwarded_request_without_a_trusted_proxy_is_refused_where_the_loopback_is_this_computer()
 {
    let single_app = build_app(Some(":memory:")).unwrap();
    let conn = single_app.open_in_memory().unwrap();
    let single = crate::app_client::with_admin(AppState::new(single_app, conn));
    let ddir = data_dir();
    let desktop = crate::app_client::with_admin(
        open_state(
            app(),
            Layout::new(ddir.path()),
            None,
            OriginPolicy::own_origin(17382),
            17382,
        )
        .unwrap(),
    );
    let loopback: SocketAddr = "127.0.0.1:53000".parse().unwrap();
    for (state, host) in [(&single, "127.0.0.1:8080"), (&desktop, "127.0.0.1:17382")] {
        let (status, text) = raw_post(
            state,
            loopback,
            &[("host", host), ("x-forwarded-for", "203.0.113.7")],
            "system.info.get",
        )
        .await;
        assert_eq!(status, 403, "{text}");
        assert!(text.contains("--trusted-proxy"), "{text}");
        let (status, text) = raw_post(state, loopback, &[("host", host)], "system.info.get").await;
        assert_eq!(status, 200, "{text}");
    }
    // A server: the header of an untrusted connection is ignored, not refused.
    let dir = data_dir();
    let s = server(dir.path(), app(), OpenPolicy::default());
    let (status, text) = raw_post(
        &s,
        loopback,
        &[("x-forwarded-for", "203.0.113.7")],
        "system.info.get",
    )
    .await;
    assert_eq!(status, 200, "{text}");
}

/// `POST /rpc` through the router from `from`: the status and the text of the answer.
async fn raw_post(
    state: &AppState,
    from: SocketAddr,
    headers: &[(&str, &str)],
    method: &str,
) -> (u16, String) {
    let body = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": {}});
    let mut req = Request::builder()
        .method("POST")
        .uri("/rpc")
        .header("content-type", "application/json")
        .extension(ConnectInfo(from));
    for (k, v) in headers {
        req = req.header(*k, *v);
    }
    let resp = router(state.clone())
        .oneshot(req.body(Body::from(body.to_string())).unwrap())
        .await
        .unwrap();
    let status = resp.status().as_u16();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    (status, String::from_utf8_lossy(&bytes).into_owned())
}

/// `POST /rpc` through the router from `from` with extra headers.
async fn post(
    state: &AppState,
    from: SocketAddr,
    headers: &[(&str, &str)],
    token: Option<&str>,
    method: &str,
    params: Value,
) -> Value {
    let body = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
    let mut req = Request::builder()
        .method("POST")
        .uri("/rpc")
        .header("content-type", "application/json")
        .extension(ConnectInfo(from));
    for (k, v) in headers {
        req = req.header(*k, *v);
    }
    if let Some(t) = token {
        req = req.header("authorization", format!("Bearer {t}"));
    }
    let resp = router(state.clone())
        .oneshot(req.body(Body::from(body.to_string())).unwrap())
        .await
        .unwrap();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    serde_json::from_slice(&bytes).unwrap()
}

/// Ended sessions past their retention period (90 days) are removed, 1000 per transaction, through
/// the database's queue; open ones and recently ended ones stay.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_ended_sessions_past_their_keeping_are_removed() {
    use server::jobs::maintenance::{SESSIONS_KEPT_DAYS, prune_sessions};
    let dir = data_dir();
    let s = server(dir.path(), app(), OpenPolicy::default());
    let (id, _token) = base_with_user(&s, "Сеанси").await;
    let now = chrono::Utc::now();
    let stamp = |days: i64| engine::Stamp::at(now - chrono::Duration::days(days)).to_string();
    let count = |s: &AppState| -> (i64, i64) {
        s.services()
            .with_base_background(s.app(), &id, |conn| {
                Ok(conn.query_row(
                    "SELECT count(*), count(ended_at) FROM sys_core_auth_sessions",
                    [],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )?)
            })
            .unwrap()
    };
    let (open_before, ended_before) = count(&s);
    let old = stamp(SESSIONS_KEPT_DAYS + 10);
    let late = stamp(10);
    s.services()
        .with_base_background(s.app(), &id, |conn| {
            let user: String =
                conn.query_row("SELECT user_id FROM sys_core_auth_sessions LIMIT 1", [], |r| {
                    r.get(0)
                })?;
            let tx = conn.transaction()?;
            for n in 0..1500 {
                tx.execute(
                    "INSERT INTO sys_core_auth_sessions(id, token_hash, user_id, created_at, last_seen_at, ended_at, end_reason)
                     VALUES (?1, ?1, ?2, ?3, ?3, ?3, 'LOGOUT')",
                    rusqlite::params![format!("old-{n}"), user, old],
                )?;
            }
            tx.execute(
                "INSERT INTO sys_core_auth_sessions(id, token_hash, user_id, created_at, last_seen_at, ended_at, end_reason)
                 VALUES ('late', 'late', ?1, ?2, ?2, ?2, 'LOGOUT')",
                rusqlite::params![user, late],
            )?;
            tx.execute(
                "INSERT INTO sys_core_auth_sessions(id, token_hash, user_id, created_at, last_seen_at)
                 VALUES ('open-old', 'open-old', ?1, ?2, ?2)",
                rusqlite::params![user, old],
            )?;
            tx.commit()?;
            Ok(())
        })
        .unwrap();
    // A slice, then the rest.
    assert_eq!(prune_sessions(&s.live(), &id, now).unwrap(), 1000);
    assert_eq!(prune_sessions(&s.live(), &id, now).unwrap(), 500);
    assert_eq!(prune_sessions(&s.live(), &id, now).unwrap(), 0);
    let (all, ended) = count(&s);
    assert_eq!(all, open_before + 2, "the late one and the open one stay");
    assert_eq!(ended, ended_before + 1);
}
