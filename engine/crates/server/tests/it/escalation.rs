//! The two phases of a read of remembered verdicts through the dispatcher
//! (`engine::verdict::escalation`): «Закриття» and a document form are interactive reads while
//! their verdicts hold, and a computation only when a verdict must be recomputed.
//!
//! A test query `FAST_OR_COMPUTES` stands in for a verdict: it is «stale» until a run computes it.
//! Its bounded phase answers `NeedsComputation`, and the computation runs in the second phase. A
//! database with two read connections has one computation permit (`readers − 1`); a
//! `SLOW_ON_LARGE_DATA` query (`test.holdBusy`) holds it until the test releases it.
//!
//! * The first read after a change runs twice (the first phase refuses the computation, the second
//!   computes), a repeat only once.
//! * A read whose verdict holds is answered while the computation permit is held, because the first
//!   phase is interactive. A read that must compute waits for the permit (its second phase is a
//!   computation) and is answered once the permit is released.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

use engine::prelude::*;
use serde_json::{Value, json};
use server::app_mode::open_state;
use server::paths::Layout;
use server::{AppState, AuthMode, OriginPolicy, PoolLimits};

const PORT: u16 = 17381;

/// Whether the verdict of `test.verdictRead` is stale (a run computes it).
static STALE: AtomicBool = AtomicBool::new(true);
/// The runs of `test.verdictRead` (both phases).
static RUNS: AtomicUsize = AtomicUsize::new(0);
/// The runs of `test.verdictRead` that computed.
static COMPUTED: AtomicUsize = AtomicUsize::new(0);
/// How many `test.holdBusy` may end.
static LET_GO: (Mutex<usize>, Condvar) = (Mutex::new(0), Condvar::new());
/// Whether a `test.holdBusy` runs.
static HOLDING: AtomicBool = AtomicBool::new(false);

fn let_go(n: usize) {
    let (left, ended) = &LET_GO;
    *left.lock().unwrap_or_else(|p| p.into_inner()) += n;
    ended.notify_all();
}

/// Lets every computation finish when dropped, so a failed test does not leave one holding the
/// permit.
struct LetAllGo;

impl Drop for LetAllGo {
    fn drop(&mut self) {
        let_go(1_000);
    }
}

/// A read of a remembered verdict: computed when stale, kept after.
#[derive(Default)]
struct VerdictRead;

impl Query for VerdictRead {
    const NAME: &'static str = "test.verdictRead";
    const DESCRIPTION: &'static str = "Читання збереженого вердикту (тест двох фаз)";
    const ACCESS: engine::usecase::Access = engine::usecase::Access::Public;
    type Speed = engine::usecase::FastOrComputes;
    type Input = NoInput;
    type Output = usize;

    fn execute<'c>(
        &self,
        _: NoInput,
        phase: &'c engine::usecase::Phase<'c>,
    ) -> engine::Result<engine::usecase::FastOrComputesAnswer<usize>> {
        RUNS.fetch_add(1, Ordering::SeqCst);
        if STALE.load(Ordering::SeqCst) {
            if phase.scan().is_none() {
                return Ok(engine::usecase::FastOrComputesAnswer::NeedsComputation);
            }
            COMPUTED.fetch_add(1, Ordering::SeqCst);
            STALE.store(false, Ordering::SeqCst);
        }
        Ok(engine::usecase::FastOrComputesAnswer::Done(
            COMPUTED.load(Ordering::SeqCst),
        ))
    }
}

/// A computation that holds the computation permit until the test releases it.
#[derive(Default)]
struct HoldBusy;

impl Query for HoldBusy {
    const NAME: &'static str = "test.holdBusy";
    const DESCRIPTION: &'static str = "Довге обчислення (тест двох фаз)";
    const ACCESS: engine::usecase::Access = engine::usecase::Access::Public;
    type Speed = engine::usecase::SlowOnLargeData;
    type Input = NoInput;
    type Output = i64;

    fn execute<'c>(&self, _: NoInput, _ctx: &'c engine::ReadCtx<'c>) -> engine::Result<i64> {
        HOLDING.store(true, Ordering::SeqCst);
        let (left, ended) = &LET_GO;
        let mut left = left.lock().unwrap_or_else(|p| p.into_inner());
        while *left == 0 {
            left = ended.wait(left).unwrap_or_else(|p| p.into_inner());
        }
        *left -= 1;
        HOLDING.store(false, Ordering::SeqCst);
        Ok(1)
    }
}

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
            m.usecase(VerdictRead);
            m.usecase(HoldBusy);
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
        readers: 2,
        ..PoolLimits::default()
    })
}

fn posted(s: &AppState, token: &str, method: &'static str) -> tokio::task::JoinHandle<Value> {
    let (s, t) = (s.clone(), token.to_string());
    tokio::spawn(async move {
        use tower::ServiceExt;
        let body = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": {}}).to_string();
        let req = axum::http::Request::builder()
            .method("POST")
            .uri("/rpc")
            .header("host", format!("127.0.0.1:{PORT}"))
            .header("content-type", "application/json")
            .header("authorization", format!("Bearer {t}"))
            .body(axum::body::Body::from(body))
            .unwrap();
        let response = server::router(s).oneshot(req).await.unwrap();
        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        serde_json::from_slice(&body).unwrap()
    })
}

#[test]
fn a_read_of_remembered_verdicts_is_a_computation_only_when_one_is_computed() {
    let dir = tempfile::Builder::new()
        .prefix("oblik-escalation-")
        .tempdir()
        .expect("temporary data directory");
    let s = state(dir.path());
    let rt = crate::without_session::runtime();
    let (base, token) = {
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
        // The pool opens the database with its read connections.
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
    let _let_all_go = LetAllGo;
    rt.block_on(async {
        // The first read after a change runs two phases; the response is from the second.
        let answer = posted(&s, &token, "test.verdictRead").await.unwrap();
        assert_eq!(answer["result"], json!(1), "{answer:#}");
        assert_eq!(
            RUNS.load(Ordering::SeqCst),
            2,
            "the first phase and the second"
        );
        // On a repeat the verdict holds, so there is one phase.
        let answer = posted(&s, &token, "test.verdictRead").await.unwrap();
        assert_eq!(answer["result"], json!(1), "{answer:#}");
        assert_eq!(
            RUNS.load(Ordering::SeqCst),
            3,
            "one phase of a kept verdict"
        );

        // Now the computation permit is held (readers − 1 = 1).
        let hold = posted(&s, &token, "test.holdBusy");
        until("the computation did not start", || {
            hold.is_finished() || HOLDING.load(Ordering::SeqCst)
        })
        .await;
        assert!(
            !hold.is_finished(),
            "the computation answered before it was let go"
        );
        // A kept verdict is an interactive read, so it is answered while the computation holds the
        // permit.
        let answer = posted(&s, &token, "test.verdictRead").await.unwrap();
        assert_eq!(answer["result"], json!(1), "{answer:#}");
        assert!(
            HOLDING.load(Ordering::SeqCst),
            "the kept verdict waited for the computation"
        );
        // After a change the next read must compute, so its second phase waits for the permit.
        STALE.store(true, Ordering::SeqCst);
        let runs = RUNS.load(Ordering::SeqCst);
        let read = posted(&s, &token, "test.verdictRead");
        until("the first phase did not run", || {
            read.is_finished() || RUNS.load(Ordering::SeqCst) > runs
        })
        .await;
        until(
            "the second phase does not wait for the permit of the computations",
            || read.is_finished() || s.services().pool.reads_waiting(&base) == Some(1),
        )
        .await;
        assert!(
            !read.is_finished(),
            "the second phase ran beside the held computation: not a computation"
        );
        assert_eq!(
            COMPUTED.load(Ordering::SeqCst),
            1,
            "computed in the first phase"
        );
        let_go(1);
        let answer = read.await.unwrap();
        assert_eq!(answer["result"], json!(2), "{answer:#}");
        assert_eq!(RUNS.load(Ordering::SeqCst), runs + 2, "two phases");
        let held = hold.await.unwrap();
        assert!(held.get("error").is_none(), "{held:#}");
    });
}
