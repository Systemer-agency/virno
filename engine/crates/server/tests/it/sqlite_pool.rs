//! The SQLite pool of one process: one write connection per database with an asynchronous queue, a
//! few `query_only` read connections, the service writes «if free», and closing a database for a
//! restore.
//!
//! The tests build the program with a few test methods of their own: a write that takes as long as
//! the test says, or holds until the test releases it (`test.slowWrite`, [`hold_slow_writes`]), and
//! a read use case that tries to write (`test.readWrites`).

use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use engine::prelude::*;
use serde_json::{Value, json};
use server::app_mode::open_state;
use server::paths::Layout;
use server::{AppState, AuthMode, Caller, OriginPolicy, PoolLimits};

const PORT: u16 = 17380;

/// How long `test.slowWrite` takes, ms.
static SLOW_MS: AtomicU64 = AtomicU64::new(0);
/// The number of `test.slowWrite` calls running now, and the most at once.
static RUNNING: AtomicUsize = AtomicUsize::new(0);
static MOST: AtomicUsize = AtomicUsize::new(0);
/// `test.slowWrite` holds until the test releases it ([`hold_slow_writes`]) instead of sleeping.
static HELD: AtomicBool = AtomicBool::new(false);
/// The slow writes held by [`HELD`] may end.
static LET_GO: (Mutex<bool>, Condvar) = (Mutex::new(false), Condvar::new());
/// The tests that use the statics above run one at a time (`cargo test` runs them in threads).
static ONE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

#[derive(Default)]
struct SlowWrite;

impl Command for SlowWrite {
    const NAME: &'static str = "test.slowWrite";
    const DESCRIPTION: &'static str = "Довгий запис (тест черги)";
    const ACCESS: engine::usecase::Access = engine::usecase::Access::Public;
    const EFFECT: WriteEffect = WriteEffect::Data;
    type Input = NoInput;
    type Output = bool;

    fn execute(&self, _: NoInput, _ctx: &mut WriteCtx<'_>) -> engine::Result<bool> {
        let now = RUNNING.fetch_add(1, Ordering::SeqCst) + 1;
        MOST.fetch_max(now, Ordering::SeqCst);
        if HELD.load(Ordering::SeqCst) {
            let (go, ended) = &LET_GO;
            let mut go = go.lock().unwrap_or_else(|p| p.into_inner());
            while !*go {
                go = ended.wait(go).unwrap_or_else(|p| p.into_inner());
            }
        } else {
            std::thread::sleep(Duration::from_millis(SLOW_MS.load(Ordering::SeqCst)));
        }
        RUNNING.fetch_sub(1, Ordering::SeqCst);
        Ok(true)
    }

    fn respond(&self, done: &bool, _ctx: &dyn InteractiveReads) -> engine::Result<Value> {
        Ok(json!({"ok": done}))
    }
}

/// A read use case that writes by mistake: on a read connection it fails, never writes.
#[derive(Default)]
struct ReadWrites;

impl Query for ReadWrites {
    const NAME: &'static str = "test.readWrites";
    const DESCRIPTION: &'static str = "Читання, що пише (тест query_only)";
    const ACCESS: engine::usecase::Access = engine::usecase::Access::Public;
    type Speed = engine::usecase::SlowOnLargeData;
    type Input = NoInput;
    type Output = i64;

    fn execute(&self, _: NoInput, ctx: &engine::ReadCtx<'_>) -> engine::Result<i64> {
        ctx.test_conn()
            .execute("CREATE TABLE read_writes_probe(x INTEGER)", [])?;
        Ok(1)
    }
}

fn app() -> engine::App {
    crate::app_builder()
        .module(engine::testing::test_module(|m| {
            m.usecase(SlowWrite).usecase(ReadWrites);
        }))
        .build()
        .expect("app")
}

fn start(dir: &std::path::Path, limits: PoolLimits) -> AppState {
    crate::app_client::with_admin(
        open_state(
            app(),
            Layout::new(dir),
            None,
            OriginPolicy::own_origin(PORT),
            PORT,
        )
        .expect("app mode state"),
    )
    .with_auth(AuthMode::Required)
    .with_pool_limits(limits)
}

fn data_dir() -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix("oblik-sqlite-pool-")
        .tempdir()
        .expect("temporary data directory")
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

/// A new empty database with its first user logged in: `(base id, token, user id)`.
async fn base_with_user(state: &AppState, name: &str) -> (String, String, Value) {
    let r = result(
        call(
            state,
            None,
            "infobase.create",
            json!({"serverPassword": crate::app_client::ADMIN_PASSWORD, "name": name, "template": "empty", "firstUser": {"name": "Анна Коваль", "password": crate::app_client::PASSWORD}}),
        )
        .await,
    );
    let token = r["token"].as_str().unwrap().to_string();
    let st = result(call(state, Some(&token), "auth.status.get", json!({})).await);
    (
        r["id"].as_str().unwrap().to_string(),
        token,
        st["session"]["user"]["id"].clone(),
    )
}

/// Another session of the same user.
async fn second_login(state: &AppState, base: &str, user: &Value) -> String {
    let r = result(
        call(
            state,
            None,
            "auth.login",
            json!({"baseId": base, "userId": user, "password": crate::app_client::PASSWORD}),
        )
        .await,
    );
    r["token"].as_str().unwrap().to_string()
}

async fn save_counterparty(state: &AppState, token: &str, name: &str) {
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

async fn names(state: &AppState, token: &str) -> Vec<String> {
    let list = result(
        call(
            state,
            Some(token),
            "catalog.list",
            json!({"type": "counterparty"}),
        )
        .await,
    );
    list["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["name"].as_str().unwrap().to_string())
        .collect()
}

/// Slow writes started while it exists hold the write connection until it is dropped, which also
/// happens when a test fails, so the runtime does not wait for them forever.
struct HeldWrites;

/// Makes `test.slowWrite` hold until the returned guard is dropped, so the test judges the state at
/// the moment a response arrives, not how long the response took.
fn hold_slow_writes() -> HeldWrites {
    *LET_GO.0.lock().unwrap_or_else(|p| p.into_inner()) = false;
    HELD.store(true, Ordering::SeqCst);
    HeldWrites
}

impl Drop for HeldWrites {
    fn drop(&mut self) {
        HELD.store(false, Ordering::SeqCst);
        *LET_GO.0.lock().unwrap_or_else(|p| p.into_inner()) = true;
        LET_GO.1.notify_all();
    }
}

/// A time limit that only matters for a broken test: a response that does not arrive while a write
/// holds has waited for it (otherwise it arrives immediately, however loaded the machine is).
const WAITED_FOR_THE_WRITE: Duration = Duration::from_secs(60);

/// Reads the counterparty names on a separate task while the slow write holds: either the response
/// arrives within [`WAITED_FOR_THE_WRITE`], or the read waited for the write. A separate task lets
/// the test see this even if the read blocks its thread.
async fn names_while_held(state: &AppState, token: &str, what: &str) -> Vec<String> {
    let (s, t) = (state.clone(), token.to_string());
    let read = tokio::spawn(async move { names(&s, &t).await });
    tokio::time::timeout(WAITED_FOR_THE_WRITE, read)
        .await
        .unwrap_or_else(|_| panic!("{what}"))
        .unwrap()
}

/// Starts `test.slowWrite` of `ms` in the background and waits until it runs.
async fn slow_write(state: &AppState, token: &str, ms: u64) -> tokio::task::JoinHandle<Value> {
    SLOW_MS.store(ms, Ordering::SeqCst);
    let (s, t) = (state.clone(), token.to_string());
    let job = tokio::spawn(async move { call(&s, Some(&t), "test.slowWrite", json!({})).await });
    let started = Instant::now();
    while RUNNING.load(Ordering::SeqCst) == 0 {
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "the write did not start"
        );
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    job
}

/// `last_seen_at` of the session of `token`, read from the database file.
fn last_seen(dir: &std::path::Path, base: &str, token: &str) -> String {
    let secret = token.rsplit_once('.').unwrap().1;
    let hash = server::auth::sha256_hex(secret);
    let file = Layout::new(dir).base_file(base);
    let conn = rusqlite::Connection::open_with_flags(
        file,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .unwrap();
    conn.query_row(
        "SELECT last_seen_at FROM sys_core_auth_sessions WHERE token_hash = ?1",
        [hash],
        |r| r.get(0),
    )
    .unwrap()
}

/// A long write to database A does not delay a read of the same database; the next write waits for
/// it.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_long_write_does_not_delay_a_read_of_its_base() {
    let _one = ONE.lock().await;
    let dir = data_dir();
    let s = start(dir.path(), PoolLimits::default());
    let (base, token, _) = base_with_user(&s, "Альфа").await;
    save_counterparty(&s, &token, "Тест До").await;
    let held = hold_slow_writes();
    let slow = slow_write(&s, &token, 0).await;
    // The read is answered while the long write holds the write connection.
    let read = names_while_held(&s, &token, "a read waited for the write").await;
    assert!(read.contains(&"Тест До".to_string()));
    assert_eq!(RUNNING.load(Ordering::SeqCst), 1, "the long write ended");
    // A write waits in the queue: it is there (the queue of the write permit tells the engine its
    // waiters), unanswered, until the long one is let go.
    let write = {
        let (s, token) = (s.clone(), token.clone());
        tokio::spawn(async move { save_counterparty(&s, &token, "Тест Після").await })
    };
    let file = std::fs::canonicalize(Layout::new(dir.path()).base_file(&base)).unwrap();
    let queued = Instant::now();
    while !engine::platform::writers::any_waiting(&file) {
        assert!(
            !write.is_finished(),
            "a write did not wait for the long one"
        );
        assert!(
            queued.elapsed() < WAITED_FOR_THE_WRITE,
            "the write is not in the queue"
        );
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert!(
        !write.is_finished(),
        "a write did not wait for the long one"
    );
    drop(held);
    result(slow.await.unwrap());
    write.await.unwrap();
    assert!(names(&s, &token).await.contains(&"Тест Після".to_string()));
}

/// Twenty writes to one database run one after another, none rejected with 1009, and waiting writes
/// take no thread: with three blocking threads, a read is answered while they wait.
#[test]
fn twenty_parallel_writes_queue_without_threads() {
    let _one = ONE.blocking_lock();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .max_blocking_threads(3)
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        let dir = data_dir();
        let s = start(dir.path(), PoolLimits::default());
        let (_, token, _) = base_with_user(&s, "Альфа").await;
        SLOW_MS.store(150, Ordering::SeqCst);
        MOST.store(0, Ordering::SeqCst);
        let started = Instant::now();
        let writes: Vec<_> = (0..20)
            .map(|_| {
                let (s, t) = (s.clone(), token.clone());
                tokio::spawn(async move { call(&s, Some(&t), "test.slowWrite", json!({})).await })
            })
            .collect();
        tokio::time::sleep(Duration::from_millis(300)).await;
        let read = Instant::now();
        names(&s, &token).await;
        assert!(
            read.elapsed() < Duration::from_millis(1000),
            "the read waited for a thread: {:?}",
            read.elapsed()
        );
        for w in writes {
            let answer = w.await.unwrap();
            assert!(
                answer.get("error").is_none(),
                "a write was refused: {answer:#}"
            );
        }
        assert_eq!(
            MOST.load(Ordering::SeqCst),
            1,
            "the writes ran one at a time"
        );
        assert!(started.elapsed() >= Duration::from_millis(20 * 150));
    });
}

/// A write that waits longer than the limit of the queue is 1009 `BUSY`, and has not run.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_write_past_the_wait_of_the_queue_is_1009_busy() {
    let _one = ONE.lock().await;
    let dir = data_dir();
    let s = start(
        dir.path(),
        PoolLimits {
            write_wait: Duration::from_millis(300),
            ..PoolLimits::default()
        },
    );
    let (_, token, _) = base_with_user(&s, "Альфа").await;
    let slow = slow_write(&s, &token, 1500).await;
    let started = Instant::now();
    let answer = call(
        &s,
        Some(&token),
        "catalog.save",
        json!({"type": "counterparty", "item": {"name": "Тест Зайнято", "data": {"kind": "LEGAL"}}}),
    )
    .await;
    assert!(started.elapsed() < Duration::from_millis(1200));
    assert_eq!(answer["error"]["code"], 1009, "{answer:#}");
    assert_eq!(answer["error"]["data"]["kind"], "BUSY");
    // A read is not in the queue.
    names(&s, &token).await;
    result(slow.await.unwrap());
    assert!(
        !names(&s, &token)
            .await
            .contains(&"Тест Зайнято".to_string())
    );
}

/// The request log: a write queued behind a long one records how long it waited for the write
/// connection (`writeWaitMs`) and how many were queued before it (`writeQueue`); the long one
/// records how long it held the write connection (`writeHoldMs`). A read of the database meanwhile
/// shows that it waited for no read connection (`readWaitMs`) and has no write fields.
#[test]
fn the_log_tells_the_waits_and_the_hold_of_the_write_connection() {
    let _one = ONE.blocking_lock();
    let dir = data_dir();
    let s = start(dir.path(), PoolLimits::default());
    let token = {
        let rt = crate::without_session::runtime();
        rt.block_on(base_with_user(&s, "Альфа")).1
    };
    let slow_ms = 600;
    SLOW_MS.store(slow_ms, Ordering::SeqCst);
    server::logging::set_request_log(true);
    let (_, lines) = crate::dry_run_review::captured(|rt| {
        rt.block_on(async {
            let post = |method: &'static str, params: Value| posted(&s, &token, method, params);
            let slow = post("test.slowWrite", json!({}));
            let started = Instant::now();
            while RUNNING.load(Ordering::SeqCst) == 0 {
                assert!(started.elapsed() < Duration::from_secs(10), "the write did not start");
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            let write = post(
                "catalog.save",
                json!({"type": "counterparty", "item": {"name": "Тест Черга", "data": {"kind": "LEGAL"}}}),
            );
            let read = post("catalog.list", json!({"type": "counterparty"}));
            for job in [slow, write, read] {
                assert!(job.await.unwrap().is_success());
            }
        })
    });
    server::logging::set_request_log(false);
    let line = |method: &str| -> Value {
        lines
            .iter()
            .find(|l| l["target"] == "oblik::rpc" && l["method"] == method)
            .unwrap_or_else(|| panic!("no line of {method}: {lines:#?}"))
            .clone()
    };
    let (slow, write, read) = (
        line("test.slowWrite"),
        line("catalog.save"),
        line("catalog.list"),
    );
    let ms = |l: &Value, f: &str| l[f].as_u64().unwrap_or_else(|| panic!("{f}: {l}"));
    assert!(ms(&slow, "writeHoldMs") >= slow_ms, "{slow}");
    assert_eq!(slow["writeQueue"], 0, "{slow}");
    // The queued write waited for the long one: most of its time is the wait.
    assert!(ms(&write, "writeWaitMs") >= slow_ms / 2, "{write}");
    assert!(ms(&write, "writeWaitMs") <= ms(&write, "ms"), "{write}");
    assert_eq!(
        write["writeQueue"], 0,
        "nobody before it but the holder: {write}"
    );
    assert!(ms(&write, "writeHoldMs") <= ms(&write, "ms"), "{write}");
    assert!(write.get("readWaitMs").is_none(), "{write}");
    // The read got a read connection immediately.
    assert!(ms(&read, "readWaitMs") < slow_ms / 2, "{read}");
    for absent in ["writeWaitMs", "writeQueue", "writeHoldMs"] {
        assert!(read.get(absent).is_none(), "{absent}: {read}");
    }
}

/// A saved document's response is built after the write connection is released. `doc.save` through
/// the server's dispatcher returns the whole document for its form: the representation that the
/// engine left for after the commit is completed on a read connection (`Handled::complete_answers`
/// asserts that the write lease is gone by then). The log line of the save reports how long it held
/// the write connection separately from its total time. That the response is left for after the
/// lease at all is checked by `rpc::tests::a_document_answer_is_completed_after_the_write_lease`.
#[test]
fn the_answer_of_a_saved_document_comes_after_the_write_connection() {
    let _one = ONE.blocking_lock();
    let dir = data_dir();
    let s = start(dir.path(), PoolLimits::default());
    let (token, org, landlord) = {
        let rt = crate::without_session::runtime();
        rt.block_on(async {
            let token = base_with_user(&s, "Бета").await.1;
            let org = result(
                call(
                    &s,
                    Some(&token),
                    "catalog.save",
                    json!({"type": "organization", "item": {"name": "ТОВ «Бета»", "data": {
                        "edrpou": "14360570", "vatPayer": false, "taxSystem": "GENERAL"}}}),
                )
                .await,
            )["id"]
                .clone();
            let landlord = result(
                call(
                    &s,
                    Some(&token),
                    "catalog.save",
                    json!({"type": "counterparty", "item": {"name": "ТОВ «Орендодавець»",
                           "data": {"kind": "LEGAL", "edrpou": "43000009"}}}),
                )
                .await,
            )["id"]
                .clone();
            (token, org, landlord)
        })
    };
    let doc = json!({"type": "manual_operation", "org": org, "date": "2026-03-20", "header": {},
        "comment": "Відповідь після коміту",
        "tables": {"entries": [{"dr": "92", "cr": "685", "crSub1": landlord, "amount": "10.00"}]}});
    let saved = {
        let rt = crate::without_session::runtime();
        result(rt.block_on(call(
            &s,
            Some(&token),
            "doc.save",
            json!({"doc": doc.clone(), "post": true}),
        )))
    };
    assert!(saved.get("$afterCommit").is_none(), "{saved:#}");
    assert!(saved.get("$receipt").is_none(), "{saved:#}");
    assert_eq!(saved["status"], "POSTED", "{saved:#}");
    assert!(
        saved["version"].as_i64().is_some_and(|v| v > 0),
        "{saved:#}"
    );
    // The representation for the form: computed after the commit.
    assert!(
        saved["typeLabel"].as_str().is_some_and(|t| !t.is_empty()),
        "{saved:#}"
    );
    assert!(saved.get("availableActions").is_some(), "{saved:#}");
    assert!(saved.get("createdBy").is_some(), "{saved:#}");
    server::logging::set_request_log(true);
    let (_, lines) = crate::dry_run_review::captured(|rt| {
        rt.block_on(async {
            let job = posted(&s, &token, "doc.save", json!({"doc": doc, "post": true}));
            assert!(job.await.unwrap().is_success());
        })
    });
    server::logging::set_request_log(false);
    let line = lines
        .iter()
        .find(|l| l["target"] == "oblik::rpc" && l["method"] == "doc.save")
        .unwrap_or_else(|| panic!("no line of doc.save: {lines:#?}"));
    let ms = |f: &str| line[f].as_u64().unwrap_or_else(|| panic!("{f}: {line}"));
    assert!(ms("writeHoldMs") <= ms("ms"), "{line}");
}

/// A message posted to `/rpc` through the router, so the log of requests writes its line.
fn posted(
    s: &AppState,
    token: &str,
    method: &'static str,
    params: Value,
) -> tokio::task::JoinHandle<axum::http::StatusCode> {
    let (s, t) = (s.clone(), token.to_string());
    tokio::spawn(async move {
        use tower::ServiceExt;
        let body =
            json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}).to_string();
        let req = axum::http::Request::builder()
            .method("POST")
            .uri("/rpc")
            .header("host", format!("127.0.0.1:{PORT}"))
            .header("content-type", "application/json")
            .header("authorization", format!("Bearer {t}"))
            .body(axum::body::Body::from(body))
            .unwrap();
        server::router(s).oneshot(req).await.unwrap().status()
    })
}

/// A message rejected past the queue limit (1009 `BUSY`) logs how long it waited and how many were
/// queued before it, with no hold time, so the log line of a rejection distinguishes a long write
/// ahead from a queue.
#[test]
fn the_log_of_a_refused_write_tells_its_wait() {
    let _one = ONE.blocking_lock();
    let dir = data_dir();
    let wait_ms = 300;
    let s = start(
        dir.path(),
        PoolLimits {
            write_wait: Duration::from_millis(wait_ms),
            ..PoolLimits::default()
        },
    );
    let token = {
        let rt = crate::without_session::runtime();
        rt.block_on(base_with_user(&s, "Альфа")).1
    };
    SLOW_MS.store(1500, Ordering::SeqCst);
    server::logging::set_request_log(true);
    let (_, lines) = crate::dry_run_review::captured(|rt| {
        rt.block_on(async {
            let slow = posted(&s, &token, "test.slowWrite", json!({}));
            let started = Instant::now();
            while RUNNING.load(Ordering::SeqCst) == 0 {
                assert!(started.elapsed() < Duration::from_secs(10), "the write did not start");
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            let refused = posted(
                &s,
                &token,
                "catalog.save",
                json!({"type": "counterparty", "item": {"name": "Тест Зайнято", "data": {"kind": "LEGAL"}}}),
            );
            for job in [refused, slow] {
                assert!(job.await.unwrap().is_success());
            }
        })
    });
    server::logging::set_request_log(false);
    let line = lines
        .iter()
        .find(|l| l["target"] == "oblik::rpc" && l["method"] == "catalog.save")
        .unwrap_or_else(|| panic!("no line of catalog.save: {lines:#?}"));
    assert_eq!(line["code"], 1009, "{line}");
    let waited = line["writeWaitMs"]
        .as_u64()
        .unwrap_or_else(|| panic!("writeWaitMs: {line}"));
    assert!(waited >= wait_ms - 10, "{line}");
    assert_eq!(line["writeQueue"], 0, "{line}");
    for absent in ["writeHoldMs", "readWaitMs"] {
        assert!(line.get(absent).is_none(), "{absent}: {line}");
    }
}

/// A read use case is routed to a read connection: what it writes by mistake fails there
/// (`query_only`), it is never written.
#[tokio::test]
async fn a_read_connection_does_not_write_even_when_misrouted() {
    let dir = data_dir();
    let s = start(dir.path(), PoolLimits::default());
    let (base, token, _) = base_with_user(&s, "Альфа").await;
    let answer = call(&s, Some(&token), "test.readWrites", json!({})).await;
    assert!(answer.get("error").is_some(), "{answer:#}");
    let exists: bool = s
        .with_base(&base, |conn| {
            Ok(conn.query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE name = 'read_writes_probe')",
                [],
                |r| r.get(0),
            )?)
        })
        .unwrap();
    assert!(!exists);
}

/// `payroll.preview` and the `*_fill` methods write inside a dry run: they go to the write
/// connection and are answered (here with the errors of their input), not with a refused write.
#[tokio::test]
async fn preview_and_fill_methods_run_on_the_write_connection() {
    let dir = data_dir();
    let s = start(dir.path(), PoolLimits::default());
    let (_, token, _) = base_with_user(&s, "Альфа").await;
    let app = s.app();
    let mut methods: Vec<&str> = app
        .rpc_methods()
        .map(|m| m.name())
        .filter(|n| *n == "payroll.preview" || n.ends_with("_fill") || n.ends_with(".fill"))
        .collect();
    methods.sort();
    assert!(methods.contains(&"payroll.preview"), "{methods:?}");
    assert!(methods.len() > 1, "{methods:?}");
    for m in methods {
        let answer = call(&s, Some(&token), m, json!({})).await;
        let text = answer.to_string().to_lowercase();
        assert!(
            !text.contains("readonly") && !text.contains("read-only"),
            "{m}: {answer:#}"
        );
    }
}

/// A read during a long write does not wait for `last_seen_at`: the write of the time is
/// skipped, and the next call when the queue is free writes it.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_read_during_a_long_write_skips_last_seen_at() {
    let _one = ONE.lock().await;
    let dir = data_dir();
    // `last_seen_at` is written at most once every idle limit / 8 = 1 s.
    let s = start(dir.path(), PoolLimits::default()).with_idle_limit(Duration::from_secs(8));
    let (base, token, user) = base_with_user(&s, "Альфа").await;
    // The long write runs in another session of the same user.
    let other = second_login(&s, &base, &user).await;
    // The time of the session is due to be written: the clock of the sessions moves 2 s on (feature
    // `test-clock`) instead of a pause of the test.
    s.services().set_clock_offset(2);
    let before = last_seen(dir.path(), &base, &token);
    let held = hold_slow_writes();
    let slow = slow_write(&s, &other, 0).await;
    // The read is answered while the long write holds the write connection, so it did not wait to
    // write the session time.
    names_while_held(&s, &token, "the read waited for the long write").await;
    assert_eq!(RUNNING.load(Ordering::SeqCst), 1, "the long write ended");
    assert_eq!(last_seen(dir.path(), &base, &token), before, "skipped");
    drop(held);
    result(slow.await.unwrap());
    names(&s, &token).await;
    assert_ne!(
        last_seen(dir.path(), &base, &token),
        before,
        "written when free"
    );
}

/// A restore while the database is being read: every read is answered (with the data from before
/// the restore, or the restored copy after it), and none fails.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_restore_during_reads() {
    let dir = data_dir();
    let s = start(dir.path(), PoolLimits::default());
    let (base, token, _) = base_with_user(&s, "Альфа").await;
    save_counterparty(&s, &token, "Тест Перший").await;
    let backup = result(
        call(
            &s,
            Some(&token),
            "infobase.backup.create",
            json!({"id": base}),
        )
        .await,
    );
    let backup = backup["file"].as_str().unwrap().to_string();
    save_counterparty(&s, &token, "Тест Другий").await;
    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let readers: Vec<_> = (0..4)
        .map(|_| {
            let (s, t, stop) = (s.clone(), token.clone(), stop.clone());
            tokio::spawn(async move {
                let mut seen = Vec::new();
                while !stop.load(Ordering::SeqCst) {
                    let answer = call(
                        &s,
                        Some(&t),
                        "catalog.list",
                        json!({"type": "counterparty"}),
                    )
                    .await;
                    assert!(answer.get("error").is_none(), "a read failed: {answer:#}");
                    let two = answer.to_string().contains("Тест Другий");
                    seen.push(two);
                }
                seen
            })
        })
        .collect();
    tokio::time::sleep(Duration::from_millis(100)).await;
    result(
        call(
            &s,
            Some(&token),
            "infobase.restore",
            json!({"id": base, "backup": backup, "confirm": "Альфа", "force": true}),
        )
        .await,
    );
    tokio::time::sleep(Duration::from_millis(100)).await;
    stop.store(true, Ordering::SeqCst);
    for r in readers {
        let seen = r.await.unwrap();
        // Once the restored copy is seen, the old data never returns.
        let first_restored = seen.iter().position(|two| !two);
        if let Some(at) = first_restored {
            assert!(seen[at..].iter().all(|two| !two), "{seen:?}");
        }
    }
    let after = names(&s, &token).await;
    assert!(after.contains(&"Тест Перший".to_string()));
    assert!(!after.contains(&"Тест Другий".to_string()));
}

/// The client sees what it has just written in its next read.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_client_sees_its_write_in_the_next_read() {
    let dir = data_dir();
    let s = start(dir.path(), PoolLimits::default());
    let (_, token, _) = base_with_user(&s, "Альфа").await;
    for i in 0..30 {
        let name = format!("Тест {i}");
        save_counterparty(&s, &token, &name).await;
        assert!(names(&s, &token).await.contains(&name), "{name}");
    }
}

/// The presence heartbeat (the engine's `presence.set`) writes nothing to the database, since
/// presence lives in process memory. During a long write it is answered immediately and others
/// still see it; the database has no table for it.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_heartbeat_of_the_presence_writes_nothing_and_waits_for_no_write() {
    let _one = ONE.lock().await;
    let dir = data_dir();
    let s = start(dir.path(), PoolLimits::default());
    let (base, token, _) = base_with_user(&s, "Альфа").await;
    let rows = |s: &AppState| {
        s.with_base(&base, |conn| {
            Ok(
                // There is no presence table at all; any change to the database counts.
                conn.query_row(
                    "SELECT count(*) FROM sqlite_master WHERE name = 'sys_core_presence'",
                    [],
                    |r| r.get::<_, i64>(0),
                )?,
            )
        })
        .unwrap()
    };
    let object = format!("document:{}", engine::kernel::Id::new());
    let slow = slow_write(&s, &token, 1500).await;
    let started = Instant::now();
    let set = result(call(&s, Some(&token), "presence.set", json!({"object": object})).await);
    assert!(started.elapsed() < Duration::from_millis(700));
    assert_eq!(set, json!({"ok": true}));
    let seen = result(
        call(
            &s,
            Some(&token),
            "changes.since",
            json!({"watch": [object.clone()]}),
        )
        .await,
    );
    assert_eq!(
        seen["presence"][0]["users"].as_array().map(Vec::len),
        Some(1),
        "{seen}"
    );
    result(slow.await.unwrap());
    assert_eq!(rows(&s), 0, "the base has no row of the presence");
    result(call(&s, Some(&token), "presence.set", json!({})).await);
    let gone = result(
        call(
            &s,
            Some(&token),
            "changes.since",
            json!({"watch": [object]}),
        )
        .await,
    );
    assert_eq!(gone["presence"][0]["users"], json!([]), "{gone}");
}

/// A message with a server method waits for its database's queue on its blocking thread (such
/// messages reach databases one at a time). Behind one long write, more of them than there are
/// blocking threads must not leave a message for another database without a thread: they take their
/// turn among `SERVER_JOBS` without holding a thread, and a login-screen message without a session
/// does so among `LOGIN_JOBS`, the same number. Otherwise every waiting login would take a thread,
/// and a read of another database would wait for the long write of the first.
///
/// The messages are `auth.password.set` for a user without a password (a server-level write, like a
/// login): since a login always takes a password, parallel logins of one user are paused by the
/// attempt limit after the fifth, which is not what this test is about. The first one sets the
/// password; the others are rejected with `PASSWORD_ALREADY_SET` once they get the database, so
/// each gets an answer.
#[test]
fn logins_behind_a_long_write_leave_threads_for_other_bases() {
    let _one = ONE.blocking_lock();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .max_blocking_threads(server::LOGIN_JOBS + 6)
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        let dir = data_dir();
        let s = start(dir.path(), PoolLimits::default());
        let (alfa, token_a, _) = base_with_user(&s, "Альфа").await;
        let user_a = result(
            call(
                &s,
                Some(&token_a),
                "user.create",
                json!({"name": "Олег Петренко", "password": crate::app_client::PASSWORD, "roles": ["administrator"]}),
            )
            .await,
        )["id"]
            .clone();
        // A user without a password (a database from before one was required; the API creates none)
        // is made by editing the database file, and this computer of the app sets the password.
        {
            let conn = rusqlite::Connection::open(
                server::paths::Layout::new(dir.path()).base_file(&alfa),
            )
            .unwrap();
            conn.busy_timeout(Duration::from_secs(5)).unwrap();
            conn.execute(
                "UPDATE pri_core_users SET password_hash = NULL WHERE id = ?1",
                [user_a.as_str().unwrap()],
            )
            .unwrap();
        }
        let (_, token_b, _) = base_with_user(&s, "Бета").await;
        save_counterparty(&s, &token_b, "Бета 1").await;
        let slow = slow_write(&s, &token_a, 3000).await;
        // More logins into «Альфа» than the blocking threads: each waits for its write.
        let logins: Vec<_> = (0..server::LOGIN_JOBS + 20)
            .map(|_| {
                let (s, base, user) = (s.clone(), alfa.clone(), user_a.clone());
                tokio::spawn(async move {
                    call(
                        &s,
                        None,
                        "auth.password.set",
                        json!({"baseId": base, "userId": user, "password": crate::app_client::PASSWORD}),
                    )
                    .await
                })
            })
            .collect();
        // The logins wait for the write of «Альфа» on their threads, as many as may.
        let until = Instant::now() + Duration::from_secs(30);
        while s.services().pool.waiting(&alfa) < server::LOGIN_JOBS {
            assert!(Instant::now() < until, "the logins did not start");
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        let started = Instant::now();
        assert!(names(&s, &token_b).await.contains(&"Бета 1".to_string()));
        assert!(
            started.elapsed() < Duration::from_millis(1500),
            "a read of another base waited for a thread: {:?}",
            started.elapsed()
        );
        assert!(
            RUNNING.load(Ordering::SeqCst) == 1,
            "the long write still runs"
        );
        result(slow.await.unwrap());
        let mut set = 0;
        for l in logins {
            let answer = l.await.unwrap();
            match answer.get("error") {
                None => set += 1,
                Some(e) => assert_eq!(e["data"]["kind"], "PASSWORD_ALREADY_SET", "{answer:#}"),
            }
        }
        assert_eq!(set, 1, "the first one sets the password");
    });
}
