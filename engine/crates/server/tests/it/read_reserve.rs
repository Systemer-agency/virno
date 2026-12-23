//! The read connection reserved from computations, tested through the dispatcher («Тести»:
//! «Паралельний тест пулу: 4 SlowOnLargeData + 1 Fast → Fast не чекає (readWaitMs = 0)»; the pool
//! alone is tested by `pool::tests::a_reader_is_kept_back_from_the_computations`).
//!
//! A database with four read connections gets four calls of a test read use case of class
//! `SlowOnLargeData` that hold their connection until the test releases them
//! (`test.holdComputation`), then an interactive read (`catalog.list`). Three computations take
//! three connections, the fourth waits for one of them (`readers − 1`), and the interactive read
//! takes the fourth connection immediately. The test judges by the state at the moment the
//! responses arrive, since the computations cannot give a connection back before the test releases
//! them, not by the log's milliseconds, which a loaded machine stretches.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

use engine::prelude::*;
use serde_json::{Value, json};
use server::app_mode::open_state;
use server::paths::Layout;
use server::{AppState, AuthMode, OriginPolicy, PoolLimits};

const PORT: u16 = 17380;

/// How many `test.holdComputation` may end (the test lets them go, [`let_go`]).
static LET_GO: (Mutex<usize>, Condvar) = (Mutex::new(0), Condvar::new());
/// The number of `test.holdComputation` calls running now.
static RUNNING: AtomicUsize = AtomicUsize::new(0);
/// The maximum number of concurrent `test.holdComputation` calls.
static MOST: AtomicUsize = AtomicUsize::new(0);

/// Lets `n` more `test.holdComputation` end.
fn let_go(n: usize) {
    let (left, ended) = &LET_GO;
    *left.lock().unwrap_or_else(|p| p.into_inner()) += n;
    ended.notify_all();
}

/// Lets every computation finish when dropped, so a failed test does not leave them holding (the
/// runtime waits for its blocking threads).
struct LetAllGo;

impl Drop for LetAllGo {
    fn drop(&mut self) {
        let_go(1_000);
    }
}

/// A computation that holds its read connection until the test releases it (like a report over a
/// year).
#[derive(Default)]
struct HoldComputation;

impl Query for HoldComputation {
    const NAME: &'static str = "test.holdComputation";
    const DESCRIPTION: &'static str = "Довге обчислення (тест резерву читача)";
    const ACCESS: engine::usecase::Access = engine::usecase::Access::Public;
    type Speed = engine::usecase::SlowOnLargeData;
    type Input = NoInput;
    type Output = i64;

    fn execute(&self, _: NoInput, ctx: &engine::ReadCtx<'_>) -> engine::Result<i64> {
        let one: i64 = ctx.test_conn().query_row("SELECT 1", [], |r| r.get(0))?;
        let now = RUNNING.fetch_add(1, Ordering::SeqCst) + 1;
        MOST.fetch_max(now, Ordering::SeqCst);
        let (left, ended) = &LET_GO;
        let mut left = left.lock().unwrap_or_else(|p| p.into_inner());
        while *left == 0 {
            left = ended.wait(left).unwrap_or_else(|p| p.into_inner());
        }
        *left -= 1;
        RUNNING.fetch_sub(1, Ordering::SeqCst);
        Ok(one)
    }
}

/// Waits for `done`; the time limit only matters for a broken test (otherwise the event happens
/// immediately).
async fn until(what: &str, mut done: impl FnMut() -> bool) {
    let started = Instant::now();
    while !done() {
        assert!(started.elapsed() < Duration::from_secs(120), "{what}");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

fn state(dir: &std::path::Path) -> AppState {
    let app = crate::app_builder()
        .module(engine::testing::test_module(|m| {
            m.usecase(HoldComputation);
        }))
        .build()
        .expect("app");
    crate::app_client::with_admin(
        open_state(
            app,
            Layout::new(dir),
            None,
            OriginPolicy::own_origin(PORT),
            PORT,
        )
        .expect("app mode state"),
    )
    .with_auth(AuthMode::Required)
    .with_pool_limits(PoolLimits {
        readers: 4,
        ..PoolLimits::default()
    })
}

/// A message posted to `/rpc` through the router, so the log of requests writes its line.
fn posted(
    s: &AppState,
    token: &str,
    method: &'static str,
    params: Value,
) -> tokio::task::JoinHandle<(Value, Instant)> {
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
        let response = server::router(s).oneshot(req).await.unwrap();
        let done = Instant::now();
        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        (serde_json::from_slice(&body).unwrap(), done)
    })
}

#[test]
fn an_interactive_read_does_not_wait_behind_four_computations() {
    let dir = tempfile::Builder::new()
        .prefix("oblik-read-reserve-")
        .tempdir()
        .expect("temporary data directory");
    let s = state(dir.path());
    let (base, token) = {
        let rt = crate::without_session::runtime();
        let body = json!({"jsonrpc": "2.0", "id": 1, "method": "infobase.create", "params": {
            "serverPassword": crate::app_client::ADMIN_PASSWORD, "name": "Альфа",
            "template": "empty",
            "firstUser": {"name": "Анна Коваль", "password": crate::app_client::PASSWORD}}});
        let r = rt
            .block_on(s.dispatch_as(body.to_string(), server::Caller::local()))
            .response
            .expect("a response");
        assert!(r.get("error").is_none(), "{r:#}");
        let token = r["result"]["token"].as_str().unwrap().to_string();
        let base = r["result"]["id"].as_str().unwrap().to_string();
        // A call to the engine opens the database in the pool with its read connections (a database
        // not open yet reads on its write connection).
        let body = json!({"jsonrpc": "2.0", "id": 2, "method": "catalog.list",
                          "params": {"type": "counterparty"}});
        let caller = server::Caller {
            token: Some(token.clone()),
            ..server::Caller::local()
        };
        let r = rt
            .block_on(s.dispatch_as(body.to_string(), caller))
            .response
            .expect("a response");
        assert!(r.get("error").is_none(), "{r:#}");
        (base, token)
    };
    // How long the fourth computation is kept waiting at least after it is seen in the queue: a
    // lower bound of its readWaitMs (a pause only lengthens it on a loaded machine).
    let pause = Duration::from_millis(200);
    // Switched on, never off: other tests of the binary log their requests too.
    server::logging::set_request_log(true);
    let ((read_done, holds_done, fourth_after), lines) = crate::dry_run_review::captured(|rt| {
        let _let_all_go = LetAllGo;
        rt.block_on(async {
            // Three computations take three connections and hold them.
            let mut holds: Vec<_> = (0..3)
                .map(|_| posted(&s, &token, "test.holdComputation", json!({})))
                .collect();
            until("the computations did not start", || {
                // A computation that answered before it was let go failed (its answer below).
                holds.iter().any(|h| h.is_finished()) || RUNNING.load(Ordering::SeqCst) == 3
            })
            .await;
            if let Some(i) = holds.iter().position(|h| h.is_finished()) {
                let (answer, _) = holds.swap_remove(i).await.unwrap();
                panic!("a computation answered before it was let go: {answer:#}");
            }
            // The fourth waits for one of them (readers − 1): it is queued, not running.
            holds.push(posted(&s, &token, "test.holdComputation", json!({})));
            until("the fourth computation is not in the queue", || {
                assert!(
                    RUNNING.load(Ordering::SeqCst) <= 3,
                    "a computation past readers − 1 runs"
                );
                s.services().pool.reads_waiting(&base) == Some(1)
            })
            .await;
            assert_eq!(
                RUNNING.load(Ordering::SeqCst),
                3,
                "a computation past readers − 1 runs"
            );
            server::logging::set_request_log(true);
            let (answer, read_done) =
                posted(&s, &token, "catalog.list", json!({"type": "counterparty"}))
                    .await
                    .unwrap();
            assert!(answer.get("error").is_none(), "{answer:#}");
            // The interactive read was answered while the three computations held their connections
            // (none can end before it is let go) and the fourth still waited.
            assert_eq!(
                RUNNING.load(Ordering::SeqCst),
                3,
                "the interactive read waited for a computation"
            );
            assert_eq!(
                s.services().pool.reads_waiting(&base),
                Some(1),
                "the fourth computation is not waiting"
            );
            tokio::time::sleep(pause).await;
            // One computation ends, and the fourth takes its connection.
            let fourth_after = Instant::now();
            let_go(1);
            until("the fourth computation did not start", || {
                s.services().pool.reads_waiting(&base) == Some(0)
            })
            .await;
            let_go(3);
            let mut holds_done = Vec::new();
            for job in holds {
                let (answer, done) = job.await.unwrap();
                assert_eq!(answer["result"], 1, "{answer:#}");
                holds_done.push(done);
            }
            (read_done, holds_done, fourth_after)
        })
    });
    assert_eq!(
        MOST.load(Ordering::SeqCst),
        3,
        "more computations than readers − 1 at once"
    );
    assert!(
        holds_done.iter().all(|done| *done > read_done),
        "the interactive read came after a computation"
    );
    assert!(
        holds_done.iter().all(|done| *done > fourth_after),
        "a computation ended before it was let go"
    );
    let of = |method: &str| -> Vec<Value> {
        lines
            .iter()
            .filter(|l| l["target"] == "oblik::rpc" && l["method"] == method)
            .cloned()
            .collect()
    };
    let ms = |l: &Value, f: &str| l[f].as_u64().unwrap_or_else(|| panic!("{f}: {l}"));
    let read = of("catalog.list");
    assert_eq!(read.len(), 1, "{lines:#?}");
    // The log tells the wait of the interactive read (its value is the time of the machine: the
    // order above is the verdict).
    let read_wait = ms(&read[0], "readWaitMs");
    // The log shows that the fourth computation waited at least the length of the pause for one of
    // the three.
    let holds = of("test.holdComputation");
    assert_eq!(holds.len(), 4, "{lines:#?}");
    let mut waits: Vec<u64> = holds.iter().map(|l| ms(l, "readWaitMs")).collect();
    waits.sort_unstable();
    eprintln!("readWaitMs: the interactive read {read_wait}, the computations {waits:?}");
    let pause_ms = u64::try_from(pause.as_millis()).expect("ms");
    assert!(waits[3] >= pause_ms, "{waits:?}");
}
