//! The server without a current database and without a global mutex: the database of every call
//! comes from its token, the pool keeps the connections of every database on their own, and the
//! sessions live in the databases. Two servers over the same data directory see the same sessions,
//! and neither ends a session that the other one keeps busy.

use std::time::{Duration, Instant};

use crate::build_app;
use serde_json::{Value, json};
use server::app_mode::open_state;
use server::paths::Layout;
use server::{AppState, AuthMode, Caller, OriginPolicy, PoolLimits};

const PORT: u16 = 17380;

fn data_dir() -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix("oblik-stateless-")
        .tempdir()
        .expect("temporary data directory")
}

fn start(dir: &std::path::Path) -> AppState {
    crate::app_client::with_admin(
        open_state(
            build_app(None).expect("app"),
            Layout::new(dir),
            None,
            OriginPolicy::own_origin(PORT),
            PORT,
        )
        .expect("app mode state"),
    )
    .with_auth(AuthMode::Required)
}

async fn call(state: &AppState, token: Option<&str>, method: &str, params: Value) -> Value {
    let body = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
    let caller = Caller {
        token: token.map(str::to_string),
        ..Caller::local()
    };
    state
        .dispatch_as(body.to_string(), caller)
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

/// The idle limit of the idleness tests, and the step by which the session clock moves between two
/// rounds of calls (`Services::set_clock_offset`, feature `test-clock`). Four rounds stay 400 s
/// under the limit, so the real time the calls take on a loaded machine does not count against it,
/// and the fifth is over it by as much. A step is longer than the minimum interval between
/// `last_seen_at` writes (an eighth of the limit), so every call that counts as activity renews it.
const IDLE_LIMIT: Duration = Duration::from_secs(3600);
const IDLE_STEP: i64 = 800;

/// Moves the session clock of `servers` to `round` steps of [`IDLE_STEP`].
fn idle_round(servers: &[&AppState], round: i64) {
    for s in servers {
        s.services().set_clock_offset(round * IDLE_STEP);
    }
}

/// A new empty database with its first user logged in: `(base id, token)`.
async fn base_with_user(state: &AppState, name: &str, user: &str) -> (String, String) {
    let r = result(
        call(
            state,
            None,
            "infobase.create",
            json!({"serverPassword": crate::app_client::ADMIN_PASSWORD, "name": name, "template": "empty", "firstUser": {"name": user, "password": crate::app_client::PASSWORD}}),
        )
        .await,
    );
    (
        r["id"].as_str().unwrap().to_string(),
        r["token"].as_str().unwrap().to_string(),
    )
}

/// Another user in the database of `token`, logged in on `via`, with the role «Адміністратор» (a
/// new user has no roles): `(user id, token)`.
async fn colleague(
    state: &AppState,
    via: &AppState,
    base: &str,
    token: &str,
    name: &str,
) -> (Value, String) {
    let user = result(
        call(
            state,
            Some(token),
            "user.create",
            json!({"name": name, "password": crate::app_client::PASSWORD, "roles": ["administrator"]}),
        )
        .await,
    );
    result(
        call(
            state,
            Some(token),
            "access.userRoles.set",
            json!({"user": user["id"], "roles": ["administrator"]}),
        )
        .await,
    );
    let login = result(
        call(
            via,
            None,
            "auth.login",
            json!({"baseId": base, "userId": user["id"], "password": crate::app_client::PASSWORD}),
        )
        .await,
    );
    (
        user["id"].clone(),
        login["token"].as_str().unwrap().to_string(),
    )
}

/// The prefix of the counterparties the tests create.
const MARK: &str = "Тест ";

async fn counterparty(state: &AppState, token: &str, name: &str) {
    let name = format!("{MARK}{name}");
    result(
        call(
            state,
            Some(token),
            "catalog.save",
            json!({"type": "counterparty", "item": {"name": name, "data": {"kind": "LEGAL"}}}),
        )
        .await,
    );
}

async fn counterparties(state: &AppState, token: &str) -> Vec<String> {
    let list = result(
        call(
            state,
            Some(token),
            "catalog.list",
            json!({"type": "counterparty"}),
        )
        .await,
    );
    // Only the tests' counterparties: an empty database has its predefined ones.
    list["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["name"].as_str().unwrap().to_string())
        .filter(|n| n.starts_with(MARK))
        .collect()
}

/// A slow write to database A holds only A's write connection: a call to database B and a read of A
/// are answered while it holds, and a write to A waits for it. The slow write holds until the test
/// releases it, so the responses are judged by the state at the moment they arrive, not by how long
/// they took.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_slow_call_in_one_base_does_not_delay_another() {
    let dir = data_dir();
    let s = start(dir.path());
    let (a, anna) = base_with_user(&s, "Альфа", "Анна Коваль").await;
    let (_, oleg) = base_with_user(&s, "Бета", "Олег Петренко").await;
    let (held_tx, held_rx) = std::sync::mpsc::channel();
    let (go_tx, go_rx) = std::sync::mpsc::channel::<()>();
    let released = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    // A write to A that holds A's write connection as a call does, until released.
    let holder = {
        let s = s.clone();
        let a = a.clone();
        let released = released.clone();
        tokio::task::spawn_blocking(move || {
            s.services()
                .with_base_write(s.app(), &a, |_| {
                    held_tx.send(()).unwrap();
                    go_rx.recv().unwrap();
                    released.store(true, std::sync::atomic::Ordering::SeqCst);
                    Ok(())
                })
                .unwrap();
        })
    };
    held_rx.recv().unwrap();
    let still_held = || !released.load(std::sync::atomic::Ordering::SeqCst);
    result(call(&s, Some(&oleg), "doc.list", json!({})).await);
    assert!(still_held(), "base B waited for base A");
    // A read of A does not wait for A's write, since it uses a read connection …
    result(call(&s, Some(&anna), "doc.list", json!({})).await);
    assert!(still_held(), "a read of A waited for the write of A");
    // … a write of A waits in its queue: it is there (the queue of the write permit of A tells
    // the engine its waiters), unanswered, until the slow one ends
    let write = {
        let (s, anna) = (s.clone(), anna.clone());
        tokio::spawn(async move { counterparty(&s, &anna, "Після довгого").await })
    };
    let file = dir.path().join("bases").join(&a).join("oblik.db");
    let queued = Instant::now();
    while !engine::platform::writers::any_waiting(&std::fs::canonicalize(&file).unwrap()) {
        assert!(
            !write.is_finished(),
            "a write of A did not wait for the slow one"
        );
        // A time limit that only matters for a broken test: the write is spawned and joins the
        // queue immediately.
        assert!(
            queued.elapsed() < Duration::from_secs(120),
            "the write of A is not in the queue"
        );
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert!(
        !write.is_finished(),
        "a write of A did not wait for the slow one"
    );
    go_tx.send(()).unwrap();
    write.await.unwrap();
    holder.await.unwrap();
    // The long operation is announced to nobody: `notify.busy` is gone with the global mutex.
    let discover = result(call(&s, None, "rpc.discover", json!({})).await);
    assert!(
        engine::platform::api::openrpc::method_object(&discover, "infobase.open").is_none(),
        "infobase.open is gone"
    );
}

/// Concurrent calls with the tokens of three databases: each call reads and writes its own
/// database.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn parallel_calls_of_three_bases_get_their_own_base() {
    let dir = data_dir();
    let s = start(dir.path());
    let mut bases = Vec::new();
    for (name, user) in [
        ("Альфа", "Анна Коваль"),
        ("Бета", "Олег Петренко"),
        ("Гамма", "Ірина Гнатюк"),
    ] {
        let (_, token) = base_with_user(&s, name, user).await;
        bases.push((name, token));
    }
    let mut jobs = Vec::new();
    for round in 0..6 {
        for (name, token) in &bases {
            let (s, name, token) = (s.clone(), name.to_string(), token.clone());
            jobs.push(tokio::spawn(async move {
                counterparty(&s, &token, &format!("ТОВ «{name} {round}»")).await;
                counterparties(&s, &token).await
            }));
        }
    }
    for job in jobs {
        job.await.unwrap();
    }
    for (name, token) in &bases {
        let names = counterparties(&s, token).await;
        assert_eq!(names.len(), 6, "{name}: {names:?}");
        assert!(
            names.iter().all(|n| n.contains(name)),
            "{name} sees another base: {names:?}"
        );
    }
}

/// Sweeps the pool until at most `open` databases are open: a database busy with a request or with
/// its daily copy is closed by a later sweep.
async fn sweep_until(s: &AppState, open: usize) {
    let started = Instant::now();
    loop {
        s.services().pool.sweep();
        let now = s.services().pool.open_count();
        if now <= open {
            return;
        }
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "{now} bases stay open"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// With a pool that keeps one database open, databases close and reopen in turn, and the calls
/// never notice.
#[tokio::test]
async fn eviction_from_the_pool_is_invisible() {
    let dir = data_dir();
    let s = start(dir.path()).with_pool_limits(PoolLimits {
        max_open: 1,
        idle_close: Duration::from_secs(3600),
        ..PoolLimits::default()
    });
    let (_, anna) = base_with_user(&s, "Альфа", "Анна Коваль").await;
    let (_, oleg) = base_with_user(&s, "Бета", "Олег Петренко").await;
    for round in 0..3 {
        counterparty(&s, &anna, &format!("Альфа {round}")).await;
        counterparty(&s, &oleg, &format!("Бета {round}")).await;
        // The limit is kept by the sweeper, not by the request (it may be past it for a moment).
        sweep_until(&s, 1).await;
    }
    assert_eq!(counterparties(&s, &anna).await.len(), 3);
    assert_eq!(counterparties(&s, &oleg).await.len(), 3);
    // Sessions survive eviction because they live in the databases.
    let st = result(call(&s, Some(&anna), "auth.status.get", json!({})).await);
    assert_eq!(st["session"]["user"]["name"], "Анна Коваль");
    // An idle database is closed by the sweep and reopened by the next call.
    s.services().pool.set_limits(PoolLimits {
        max_open: 1,
        idle_close: Duration::ZERO,
        ..PoolLimits::default()
    });
    sweep_until(&s, 0).await;
    // With `idle_close` at zero the sweeper thread closes every database the moment its call ends,
    // so a `/health` after a call would race with it. The limit is restored, and a sweep from this
    // thread waits for any sweep of the sweeper that may have read the zero (one sweep at a time).
    s.services().pool.set_limits(PoolLimits {
        max_open: 1,
        idle_close: Duration::from_secs(3600),
        ..PoolLimits::default()
    });
    s.services().pool.sweep();
    assert_eq!(counterparties(&s, &oleg).await.len(), 3);
    // `/health` reports how many databases are open, not a current one.
    let health = health(&s).await;
    assert_eq!(health["openBases"], 1, "{health}");
    assert!(health.get("base").is_none(), "{health}");
}

/// Dropping the server closes its databases before the drop returns, even while another thread
/// still holds the pool (the sweeper between its `Weak::upgrade` and its sweep, or a daily copy
/// about to start). The file is then free and self-contained (no connection left, the WAL
/// checkpointed), and nothing opens it again. Otherwise the last holder would close the files later
/// on its own thread, and a test reading the file after `drop` would see it change
/// (`infobase::a_base_of_an_older_format_is_refused_and_left_unchanged` under load).
#[tokio::test]
async fn a_dropped_server_leaves_its_files_closed() {
    let dir = data_dir();
    let s = start(dir.path());
    let (id, anna) = base_with_user(&s, "Альфа", "Анна Коваль").await;
    counterparty(&s, &anna, "Альфа 1").await;
    assert_eq!(counterparties(&s, &anna).await.len(), 1);
    let file = dir.path().join("bases").join(&id).join("oblik.db");
    if let Some(n) = open_fds(&file) {
        assert!(n >= 1, "the base is open in the pool");
    }
    let held = s.services().pool.clone();
    drop(s);
    assert!(!held.is_open(&id));
    if let Some(n) = open_fds(&file) {
        assert_eq!(n, 0, "a connection to the file outlived the server");
    }
    let mut wal = file.as_os_str().to_owned();
    wal.push("-wal");
    assert!(
        std::fs::metadata(std::path::PathBuf::from(wal)).map_or(true, |m| m.len() == 0),
        "the WAL was checkpointed into the file"
    );
    let before = std::fs::read(&file).unwrap();
    held.sweep();
    drop(held);
    assert_eq!(std::fs::read(&file).unwrap(), before);
}

/// Descriptors of this process open on `path` (Linux; elsewhere `None`).
fn open_fds(path: &std::path::Path) -> Option<usize> {
    if !cfg!(target_os = "linux") {
        return None;
    }
    let target = std::fs::canonicalize(path).ok()?;
    let fds = std::fs::read_dir("/proc/self/fd").ok()?;
    Some(
        fds.filter_map(|e| e.ok())
            .filter(|e| std::fs::read_link(e.path()).is_ok_and(|l| l == target))
            .count(),
    )
}

async fn health(s: &AppState) -> Value {
    use http_body_util::BodyExt;
    use tower::ServiceExt;
    let req = axum::http::Request::builder()
        .uri("/health")
        .body(axum::body::Body::empty())
        .unwrap();
    let resp = server::router(s.clone()).oneshot(req).await.unwrap();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    serde_json::from_slice(&bytes).unwrap()
}

/// Two servers over the same data directory: a session's state is in its database. A session kept
/// busy through B is not ended for idleness by A, which has not seen it for longer than the limit;
/// A's «Хто працює» lists the session opened through B; and A's check for other users before a
/// reset sees the user of B.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn two_servers_over_one_base_share_the_sessions() {
    let dir = data_dir();
    // The clock of the sessions moves by rounds ([`idle_round`]), not by the wall clock.
    let a = start(dir.path()).with_idle_limit(IDLE_LIMIT);
    let b = start(dir.path()).with_idle_limit(IDLE_LIMIT);
    let (base, anna) = base_with_user(&a, "Спільна", "Анна Коваль").await;
    result(call(&a, Some(&anna), "doc.list", json!({})).await);
    // Анна works through B for five rounds, longer than the idle limit; A does not see her
    for round in 1..=5 {
        idle_round(&[&a, &b], round);
        result(call(&b, Some(&anna), "doc.list", json!({})).await);
    }
    let st = result(call(&a, Some(&anna), "auth.status.get", json!({})).await);
    assert_eq!(
        st["session"]["user"]["name"], "Анна Коваль",
        "A ended a session that B keeps busy: {st}"
    );
    // Олег logs in through B: A lists him, and A's reset sees him
    let (_, oleg) = colleague(&a, &b, &base, &anna, "Олег Петренко").await;
    result(call(&b, Some(&oleg), "doc.list", json!({})).await);
    let list = result(call(&a, Some(&anna), "session.list", json!({})).await);
    let names: Vec<&str> = list
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["user"]["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["Анна Коваль", "Олег Петренко"], "{list}");
    let e = error(
        call(
            &a,
            Some(&anna),
            "infobase.reset",
            json!({"id": base, "confirm": "Спільна", "mode": "empty"}),
        )
        .await,
    );
    assert_eq!(e["data"]["kind"], "OTHER_SESSIONS", "{e}");
    assert_eq!(e["data"]["sessions"][0]["user"]["name"], "Олег Петренко");
    // Анна ends Олег's session through A, and B rejects his token immediately (because of the row
    // in the database).
    let oleg_session = list
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["user"]["name"] == "Олег Петренко")
        .unwrap()["id"]
        .clone();
    result(call(&a, Some(&anna), "session.end", json!({"id": oleg_session})).await);
    let e = error(call(&b, Some(&oleg), "doc.list", json!({})).await);
    assert_eq!(e["data"]["reason"], "ENDED_BY", "{e}");
}

/// A session that only polls (the `NOT_ACTIVITY` methods: `changes.since`, `presence.set`) ends
/// after the idle limit, while a working session stays.
#[tokio::test]
async fn a_session_that_only_polls_ends_after_the_idle_limit() {
    let dir = data_dir();
    // The clock of the sessions moves by rounds ([`idle_round`]), not by the wall clock.
    let s = start(dir.path()).with_idle_limit(IDLE_LIMIT);
    let (base, poller) = base_with_user(&s, "Опитування", "Анна Коваль").await;
    let (_, worker) = colleague(&s, &s, &base, &poller, "Олег Петренко").await;
    let item = result(
        call(&s, Some(&worker), "catalog.save", json!({"type": "counterparty", "item": {"name": "ТОВ «Опитування»", "data": {"kind": "LEGAL"}}})).await,
    );
    let object = format!("catalog:{}", item["id"].as_str().unwrap());
    result(call(&s, Some(&poller), "presence.set", json!({"object": object})).await);
    // Neither the presence heartbeat nor polling for changes counts as activity. The polling-only
    // session is answered for four rounds (under the limit since login), and if either call renewed
    // it, it would survive the fifth; the working session stays.
    for round in 1..=4 {
        idle_round(&[&s], round);
        let v = if round % 2 == 0 {
            call(&s, Some(&poller), "presence.set", json!({"object": object})).await
        } else {
            call(&s, Some(&poller), "changes.since", json!({})).await
        };
        assert!(v.get("error").is_none(), "round {round}: {v:#}");
        result(call(&s, Some(&worker), "doc.list", json!({})).await);
    }
    idle_round(&[&s], 5);
    let e = error(call(&s, Some(&poller), "changes.since", json!({})).await);
    assert_eq!(e["data"]["kind"], "SESSION_ENDED", "{e}");
    assert_eq!(e["data"]["reason"], "IDLE", "{e}");
    let st = result(call(&s, Some(&worker), "auth.status.get", json!({})).await);
    assert_eq!(st["session"]["user"]["name"], "Олег Петренко", "{st}");
    // The ended session is gone from «Хто працює», and what it had open is no longer open.
    let list = result(call(&s, Some(&worker), "session.list", json!({})).await);
    assert_eq!(list.as_array().unwrap().len(), 1, "{list}");
    let seen = result(
        call(
            &s,
            Some(&worker),
            "changes.since",
            json!({"watch": [object]}),
        )
        .await,
    );
    assert_eq!(seen["presence"][0]["users"], json!([]), "{seen}");
}

/// A tab that only polls and re-reads its lists by itself (`background: true`: the «Хто працює»
/// timer, `reloadOnChanges` after someone else's change) ends after the idle limit, for single
/// calls and batches alike. The same calls without the mark keep the other session alive.
#[tokio::test]
async fn a_tab_that_only_rereads_by_itself_ends_after_the_idle_limit() {
    let dir = data_dir();
    // The clock of the sessions moves by rounds ([`idle_round`]), not by the wall clock.
    let s = start(dir.path()).with_idle_limit(IDLE_LIMIT);
    let (base, tab) = base_with_user(&s, "Фонові виклики", "Анна Коваль").await;
    let (_, worker) = colleague(&s, &s, &base, &tab, "Олег Петренко").await;
    let bg = json!({"background": true});
    // Each kind of re-read runs once within the four rounds under the limit, and the fifth is over
    // it, so if any of them renewed the session, it would survive the fifth round.
    let mut ended = None;
    for round in 1..=5 {
        idle_round(&[&s], round);
        let v = match round % 4 {
            0 => call(&s, Some(&tab), "changes.since", json!({})).await,
            1 => call(&s, Some(&tab), "session.list", bg.clone()).await,
            2 => call(&s, Some(&tab), "doc.list", bg.clone()).await,
            _ => {
                let body = json!([
                    {"jsonrpc": "2.0", "id": 1, "method": "session.list", "params": bg},
                    {"jsonrpc": "2.0", "id": 2, "method": "catalog.list",
                     "params": {"type": "counterparty", "background": true}},
                ]);
                let caller = Caller {
                    token: Some(tab.clone()),
                    ..Caller::local()
                };
                let out = s
                    .dispatch_as(body.to_string(), caller)
                    .await
                    .response
                    .unwrap();
                out[0].clone()
            }
        };
        if round == 5 {
            ended = Some(v);
            break;
        }
        assert!(v.get("error").is_none(), "round {round}: {v:#}");
        // The same re-read without the mark counts as activity.
        result(call(&s, Some(&worker), "session.list", json!({})).await);
    }
    let e = error(ended.expect("the fifth round"));
    assert_eq!(e["data"]["kind"], "SESSION_ENDED", "{e}");
    assert_eq!(e["data"]["reason"], "IDLE", "{e}");
    let st = result(call(&s, Some(&worker), "auth.status.get", json!({})).await);
    assert_eq!(st["session"]["user"]["name"], "Олег Петренко", "{st}");
}

/// `background` is a dispatcher param, removed before the method runs, for server and engine
/// methods alike. A repeat of a stored write matches with or without it, and a value that is not a
/// boolean gets 1001 on the field.
#[tokio::test]
async fn the_background_mark_belongs_to_the_dispatcher() {
    let dir = data_dir();
    let s = start(dir.path());
    let (_, token) = base_with_user(&s, "Позначка", "Анна Коваль").await;
    let save = |background: bool| {
        json!({"type": "counterparty", "requestId": "bg-1", "background": background,
               "item": {"name": "ТОВ «Фон»", "data": {"kind": "LEGAL"}}})
    };
    let first = result(call(&s, Some(&token), "catalog.save", save(true)).await);
    let again = result(call(&s, Some(&token), "catalog.save", save(false)).await);
    assert_eq!(first["id"], again["id"], "a repeat, not a second item");
    result(
        call(
            &s,
            Some(&token),
            "session.list",
            json!({"background": false}),
        )
        .await,
    );
    for method in ["session.list", "doc.list"] {
        let e = error(call(&s, Some(&token), method, json!({"background": "так"})).await);
        assert_eq!(e["code"], 1001, "{method}: {e}");
        assert_eq!(
            e["data"]["messages"][0]["field"], "background",
            "{method}: {e}"
        );
    }
}

/// A database's last login is shown in `infobase.list` (`lastOpenedAt`) and `auth.status.get`
/// (`lastBase`); `needsFirstUser` comes from `auth.user.list`, not from the list.
#[tokio::test]
async fn the_last_opened_base_comes_from_the_logins() {
    let dir = data_dir();
    let s = start(dir.path());
    let (a, _) = base_with_user(&s, "Перша", "Анна Коваль").await;
    let empty = result(
        call(
            &s,
            None,
            "infobase.create",
            json!({"serverPassword": crate::app_client::ADMIN_PASSWORD, "name": "Без людей", "template": "empty"}),
        )
        .await,
    )["id"]
        .as_str()
        .unwrap()
        .to_string();
    let list = result(call(&s, None, "infobase.list", json!({})).await);
    for b in list["bases"].as_array().unwrap() {
        assert!(b.get("current").is_none(), "{b}");
        assert!(b.get("needsFirstUser").is_none(), "{b}");
        assert!(b["lastOpenedAt"].is_string(), "{b}");
    }
    let users = result(call(&s, None, "auth.user.list", json!({"baseId": empty})).await);
    assert_eq!(users["needsFirstUser"], true);
    std::thread::sleep(Duration::from_millis(1100));
    let users = result(call(&s, None, "auth.user.list", json!({"baseId": a})).await);
    assert_eq!(users["needsFirstUser"], false);
    result(
        call(
            &s,
            None,
            "auth.login",
            json!({"baseId": a, "userId": users["users"][0]["id"], "password": crate::app_client::PASSWORD}),
        )
        .await,
    );
    let st = result(call(&s, None, "auth.status.get", json!({})).await);
    assert_eq!(st["lastBase"], a.as_str(), "{st}");
}

/// How many times database mutexes were acquired during `f`.
async fn acquisitions<F: std::future::Future<Output = Value>>(s: &AppState, f: F) -> (u64, Value) {
    let before = s.services().pool.acquisitions();
    let v = f.await;
    (s.services().pool.acquisitions() - before, v)
}

async fn get(s: &AppState, uri: &str, token: Option<&str>) -> axum::http::StatusCode {
    use tower::ServiceExt;
    let mut req = axum::http::Request::builder().uri(uri);
    if let Some(t) = token {
        req = req.header("authorization", format!("Bearer {t}"));
    }
    let resp = server::router(s.clone())
        .oneshot(req.body(axum::body::Body::empty()).unwrap())
        .await
        .unwrap();
    resp.status()
}

/// The session check and the call happen in **one** acquisition of the database's mutex, so a
/// restore, a reset, the end of the session or a disabled user cannot come between them. Print
/// forms (through the RPC) work the same way, and a user disabled by the call loses their sessions
/// in the same acquisition.
#[tokio::test]
async fn a_call_checks_its_session_and_runs_under_one_lock() {
    let dir = data_dir();
    let s = start(dir.path());
    let (base, anna) = base_with_user(&s, "Один замок", "Анна Коваль").await;
    let (oleg_id, oleg) = colleague(&s, &s, &base, &anna, "Олег Петренко").await;
    let (n, v) = acquisitions(&s, call(&s, Some(&anna), "doc.list", json!({}))).await;
    result(v);
    assert_eq!(n, 1, "doc.list: the check and the call");
    // Disabling a user and ending their sessions happen in the same acquisition as user.disable.
    let (n, v) = acquisitions(
        &s,
        call(&s, Some(&anna), "user.disable", json!({"id": oleg_id})),
    )
    .await;
    result(v);
    assert_eq!(n, 1, "user.disable and the end of the user's sessions");
    let e = error(call(&s, Some(&oleg), "doc.list", json!({})).await);
    assert_eq!(e["data"]["reason"], "USER_DISABLED", "{e}");
    // A check that read before the commit of a write that may end a token is not cached
    // (`server::auth::life::LiveTicket`). Анна's own `user.disable` was such a write, so one call
    // of hers checks her session again and is cached.
    result(call(&s, Some(&anna), "doc.list", json!({})).await);
    // Print goes through the RPC with the token (there is no print endpoint and no ticket), so the
    // session check and the form take one acquisition.
    let (n, v) = acquisitions(
        &s,
        call(
            &s,
            Some(&anna),
            "print.report",
            json!({"code": "trial_balance", "params": {}}),
        ),
    )
    .await;
    // The empty database has no parameters for the report, so the call gets past the session check
    // and fails with 1001.
    assert_eq!(error(v)["code"], 1001);
    assert_eq!(n, 1, "print.report: the check and the print");
    let before = s.services().pool.acquisitions();
    let status = get(&s, "/print/report/trial_balance", Some(&anna)).await;
    assert_eq!(status, axum::http::StatusCode::NOT_FOUND);
    assert_eq!(
        s.services().pool.acquisitions(),
        before,
        "no print endpoint"
    );
}

/// A database's users are checked (and, with `force`, logged out) in the same acquisition of its
/// mutex as the reset, the restore or the deletion itself, so nobody can log in between the check
/// and the operation.
#[tokio::test]
async fn the_check_of_other_people_is_under_the_lock_of_the_operation() {
    let dir = data_dir();
    let s = start(dir.path());
    let (base, anna) = base_with_user(&s, "Перевірка", "Анна Коваль").await;
    let (_, oleg) = colleague(&s, &s, &base, &anna, "Олег Петренко").await;
    let backup = result(
        call(
            &s,
            Some(&anna),
            "infobase.backup.create",
            json!({"id": base}),
        )
        .await,
    )["file"]
        .as_str()
        .unwrap()
        .to_string();
    let reset = json!({"id": base, "confirm": "Перевірка", "mode": "empty"});
    let restore = json!({"id": base, "backup": backup, "confirm": "Перевірка"});
    let delete = json!({"id": base, "confirm": "Перевірка"});
    for (method, params) in [
        ("infobase.reset", &reset),
        ("infobase.restore", &restore),
        ("infobase.delete", &delete),
    ] {
        let (n, v) = acquisitions(&s, call(&s, Some(&anna), method, params.clone())).await;
        let e = error(v);
        assert_eq!(e["data"]["kind"], "OTHER_SESSIONS", "{method}: {e}");
        // The two acquisitions check the caller's token and then run the operation with its check.
        assert_eq!(n, 2, "{method}");
    }
    let mut forced = restore.clone();
    forced["force"] = json!(true);
    let (n, v) = acquisitions(&s, call(&s, Some(&anna), "infobase.restore", forced)).await;
    result(v);
    assert_eq!(
        n, 2,
        "a forced restore ends the others in its own acquisition"
    );
    let e = error(call(&s, Some(&oleg), "doc.list", json!({})).await);
    assert_eq!(e["data"]["reason"], "BASE_RESTORE", "{e}");
    // The restorer is still logged in (her session was in the copy too).
    result(call(&s, Some(&anna), "doc.list", json!({})).await);
}

/// A user who restores a copy they were not in keeps their roles in it: the copy brings them in,
/// and without their roles they could do nothing there, not even restore it back.
#[tokio::test]
async fn the_restorer_keeps_his_roles_in_a_copy_he_was_not_in() {
    let dir = data_dir();
    let s = start(dir.path());
    let (base, anna) = base_with_user(&s, "Відновлення", "Анна Коваль").await;
    let backup = result(
        call(
            &s,
            Some(&anna),
            "infobase.backup.create",
            json!({"id": base}),
        )
        .await,
    )["file"]
        .as_str()
        .unwrap()
        .to_string();
    let (_, oleg) = colleague(&s, &s, &base, &anna, "Олег Петренко").await;
    result(
        call(
            &s,
            Some(&oleg),
            "infobase.restore",
            json!({"id": base, "backup": backup, "confirm": "Відновлення", "force": true}),
        )
        .await,
    );
    let me = result(call(&s, Some(&oleg), "access.effective.get", json!({})).await);
    assert_eq!(me["roles"][0]["code"], "administrator", "{me}");
    result(call(&s, Some(&oleg), "doc.list", json!({})).await);
    result(call(&s, Some(&oleg), "infobase.backup.list", json!({"id": base})).await);
}

/// The tests' «new version»: the same modules and one more migration.
struct Extra;

impl engine::Module for Extra {
    fn manifest(&self) -> engine::Manifest {
        engine::Manifest::new("stprobe", "stprobe")
            .applies_to_all("тестова реєстрація")
            .version("0.1.0")
    }
    fn register(&self, m: &mut engine::ModuleBuilder<'_>) {
        const TABLES: &[engine::storage::Table] =
            &[engine::table! { tier: Primary, owner: stprobe, entity: probes }];
        const MIGRATIONS: &[engine::Migration] = &[engine::Migration::new(
            "stprobe_e9_001",
            "CREATE TABLE pri_stprobe_probes(x INTEGER);",
        )];
        m.tables(TABLES);
        m.migrations(MIGRATIONS);
    }
}

/// A deletion does not upgrade a database of an older version for nothing. Only a session in the
/// database can delete it (and its login opens, and so upgrades, the database anyway). A deletion
/// from another database's session, forced or not, is rejected before the database is opened: no
/// upgrade, no `before-upgrade` copy, no session in it ended.
#[tokio::test]
async fn a_refused_deletion_does_not_migrate_the_base() {
    let dir = data_dir();
    let (old, anna) = {
        let s = start(dir.path());
        let (old, oleg) = base_with_user(&s, "Стара", "Олег Петренко").await;
        let (_, anna) = base_with_user(&s, "Інша", "Анна Коваль").await;
        result(call(&s, Some(&oleg), "doc.list", json!({})).await);
        (old, anna)
    };
    let newer = crate::app_builder().module(Extra).build().unwrap();
    let s = crate::app_client::with_admin(
        open_state(
            newer,
            Layout::new(dir.path()),
            None,
            OriginPolicy::own_origin(PORT),
            PORT,
        )
        .unwrap(),
    )
    .with_auth(AuthMode::Required);
    for force in [false, true] {
        let e = error(
            call(
                &s,
                Some(&anna),
                "infobase.delete",
                json!({"id": old, "confirm": "Стара", "force": force}),
            )
            .await,
        );
        assert_eq!(e["data"]["kind"], "WRONG_BASE", "{e}");
    }
    let backups: Vec<String> = std::fs::read_dir(dir.path().join("backups").join(&old))
        .map(|d| {
            d.map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    assert!(
        !backups.iter().any(|b| b.contains("_before-upgrade-")),
        "{backups:?}"
    );
    let db = rusqlite::Connection::open(Layout::new(dir.path()).base_file(&old)).unwrap();
    let probe: i64 = db
        .query_row(
            "SELECT count(*) FROM sys_core_migrations WHERE id = 'stprobe_e9_001'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(probe, 0, "the base was not upgraded");
    let ended: i64 = db
        .query_row(
            "SELECT count(*) FROM sys_core_auth_sessions WHERE end_reason IS NOT NULL",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(ended, 0, "no session of the base was ended");
    assert!(Layout::new(dir.path()).base_file(&old).is_file());
}

/// The «no people yet» check and the creation of the first user happen in one acquisition, so of
/// many anonymous `auth.firstUser.create` calls at once exactly one becomes the first user.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn only_one_caller_becomes_the_first_user() {
    let dir = data_dir();
    let s = start(dir.path());
    let id = result(
        call(
            &s,
            None,
            "infobase.create",
            json!({"serverPassword": crate::app_client::ADMIN_PASSWORD, "name": "Без людей", "template": "empty"}),
        )
        .await,
    )["id"]
        .as_str()
        .unwrap()
        .to_string();
    let mut jobs = Vec::new();
    for i in 0..8 {
        let (s, id) = (s.clone(), id.clone());
        jobs.push(tokio::spawn(async move {
            // on a slow machine a caller may wait for the database longer than the server lets it:
            // «busy, try again» creates nobody, so the caller does try again
            for _ in 0..60 {
                let v = call(
                    &s,
                    None,
                    "auth.firstUser.create",
                    json!({"serverPassword": crate::app_client::ADMIN_PASSWORD, "baseId": id, "name": format!("Перший {i}"), "password": crate::app_client::PASSWORD}),
                )
                .await;
                if v["error"]["code"] != 1009 {
                    return v;
                }
                tokio::time::sleep(std::time::Duration::from_millis(500)).await;
            }
            panic!("the database stays busy");
        }));
    }
    let mut ok = 0;
    for j in jobs {
        let v = j.await.unwrap();
        if v.get("result").is_some() {
            ok += 1;
        } else {
            assert_eq!(v["error"]["code"], 1006, "{v}");
        }
    }
    assert_eq!(ok, 1);
}

/// `infobase.create {firstUser}` creates the first user before the database is in the registry, so
/// whoever sees the new database in `infobase.list` cannot become its first user.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_new_base_is_listed_only_with_its_first_user() {
    let dir = data_dir();
    let s = start(dir.path());
    let creating = {
        let s = s.clone();
        tokio::spawn(async move {
            call(
                &s,
                None,
                "infobase.create",
                json!({"serverPassword": crate::app_client::ADMIN_PASSWORD, "name": "Нова", "template": "empty", "firstUser": {"name": "Анна Коваль", "password": crate::app_client::PASSWORD}}),
            )
            .await
        })
    };
    let mut tried = 0;
    while !creating.is_finished() || tried == 0 {
        let list = result(call(&s, None, "infobase.list", json!({})).await);
        for b in list["bases"].as_array().unwrap() {
            let v = call(
                &s,
                None,
                "auth.firstUser.create",
                json!({"serverPassword": crate::app_client::ADMIN_PASSWORD, "baseId": b["id"], "name": "Сторонній", "password": crate::app_client::PASSWORD}),
            )
            .await;
            assert_eq!(
                v["error"]["code"], 1006,
                "a stranger became the first user: {v}"
            );
            tried += 1;
        }
        if creating.is_finished() && tried == 0 {
            break;
        }
    }
    result(creating.await.unwrap());
    // After creation the database has only its first user.
    let id = result(call(&s, None, "infobase.list", json!({})).await)["bases"][0]["id"].clone();
    let users = result(call(&s, None, "auth.user.list", json!({"baseId": id})).await);
    let names: Vec<&str> = users["users"]
        .as_array()
        .unwrap()
        .iter()
        .map(|u| u["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["Анна Коваль"]);
}

/// An agent token of a deleted database gets 1007, like a login token (not 1004).
#[tokio::test]
async fn an_agent_token_of_a_deleted_base_is_not_logged_in() {
    let dir = data_dir();
    let s = start(dir.path());
    let (base, anna) = base_with_user(&s, "Агентова", "Анна Коваль").await;
    let issued = result(
        call(
            &s,
            Some(&anna),
            "user.agentToken.create",
            json!({"label": "тест", "access": "READ"}),
        )
        .await,
    );
    let agent = issued["token"].as_str().unwrap().to_string();
    result(call(&s, Some(&agent), "doc.list", json!({})).await);
    result(
        call(
            &s,
            Some(&anna),
            "infobase.delete",
            json!({"id": base, "confirm": "Агентова", "force": true}),
        )
        .await,
    );
    let e = error(call(&s, Some(&agent), "doc.list", json!({})).await);
    assert_eq!(e["code"], 1007, "{e}");
}

/// `server.shutdown` does not treat a database it cannot read (because it is busy) as one nobody
/// works in.
#[tokio::test]
async fn a_shutdown_does_not_take_a_busy_base_for_an_empty_one() {
    let dir = data_dir();
    let s = start(dir.path());
    let (busy, _) = base_with_user(&s, "Зайнята", "Олег Петренко").await;
    let (_, anna) = base_with_user(&s, "Своя", "Анна Коваль").await;
    s.services().pool.set_limits(PoolLimits {
        max_open: 16,
        idle_close: Duration::ZERO,
        ..PoolLimits::default()
    });
    s.services().pool.sweep();
    // Another program holds the file of «Зайнята».
    let holder =
        rusqlite::Connection::open(dir.path().join("bases").join(&busy).join("oblik.db")).unwrap();
    holder
        .execute_batch(
            "PRAGMA locking_mode = EXCLUSIVE; UPDATE sys_core_auth_sessions SET peer = peer;",
        )
        .unwrap();
    let e = error(call(&s, Some(&anna), "server.shutdown", json!({})).await);
    assert_eq!(e["data"]["kind"], "OTHER_SESSIONS", "{e}");
    assert!(e["message"].as_str().unwrap().contains("Зайнята"), "{e}");
    drop(holder);
}

/// The single database of `ledgerd serve --db` whose file was replaced outside the server (a manual
/// restore while it runs): the next call works on the new file, opened from the same path as at
/// startup. Otherwise the pool would close the pinned database and ask the directory to open it,
/// but the directory has no database `local`, so every later call would be «not found» until a
/// restart.
#[tokio::test]
async fn a_replaced_file_of_serve_db_is_opened_again() {
    let dir = data_dir();
    let file = dir.path().join("books.db");
    let app = build_app(None).expect("app");
    let mark = |conn: &rusqlite::Connection, v: i64| {
        conn.execute_batch(&format!(
            "CREATE TABLE IF NOT EXISTS probe(v INTEGER); DELETE FROM probe; INSERT INTO probe VALUES ({v});"
        ))
        .unwrap();
    };
    let conn = server::open_db(&app, &file).unwrap();
    mark(&conn, 1);
    let s = crate::app_client::with_admin(AppState::new(build_app(None).expect("app"), conn));
    let probe = |s: &AppState| {
        s.with_base(server::auth::SINGLE_BASE, |c| {
            Ok(c.query_row("SELECT v FROM probe", [], |r| r.get::<_, i64>(0))?)
        })
    };
    assert_eq!(probe(&s).unwrap(), 1);
    // A copy of the database with a different mark is written over the file.
    let other = dir.path().join("restored.db");
    {
        let conn = server::open_db(&app, &other).unwrap();
        mark(&conn, 2);
        server::pool::close(conn);
    }
    std::fs::rename(&other, &file).unwrap();
    assert_eq!(probe(&s).unwrap(), 2, "the call reads the new file");
    // An RPC call uses the new file too.
    let r = result(call(&s, None, "catalog.list", json!({"type": "counterparty"})).await);
    assert!(r.is_object() || r.is_array(), "{r}");
    assert_eq!(probe(&s).unwrap(), 2);
    // A missing file is not recreated as an empty database.
    let moved = dir.path().join("moved.db");
    std::fs::rename(&file, &moved).unwrap();
    let e = probe(&s).unwrap_err();
    assert!(e.to_string().contains("зник"), "{e}");
    assert!(!file.exists(), "no empty base was created in its place");
}

/// Closing the databases for good when `ledgerd app` / `serve` exits (after the runtime is
/// stopped): a request that outlived the runtime opens no database afterwards, when the data
/// directory lock is already gone. Only closing the databases (`close_all`) would let such a
/// request open its database again.
#[tokio::test]
async fn the_end_of_the_bases_at_the_exit_opens_none_again() {
    let dir = data_dir();
    let s = start(dir.path());
    let (id, anna) = base_with_user(&s, "Альфа", "Анна Коваль").await;
    counterparty(&s, &anna, "Альфа 1").await;
    s.shutdown_bases();
    assert!(!s.services().pool.is_open(&id));
    let e = s.with_base(&id, |_| Ok(())).unwrap_err();
    assert!(e.to_string().contains("зупиняється"), "{e}");
    assert!(!s.services().pool.is_open(&id));
}
