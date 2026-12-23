//! The baseline timing of a call (the threshold that a change to the dispatcher must meet). Three
//! methods (a cheap read, a list and a write in a dry run) go through the dispatcher of the engine
//! (`App::handle_message` as «Система» on a database file), through the dispatcher of the
//! `ledgerd app` server (`AppState::dispatch_blocking` with a session token) and through its
//! asynchronous path without the network (`AppState::dispatch_as`: the plan, the lease of the
//! database, `spawn_blocking`). The test judges nothing, so it is `#[ignore]`, and it refuses a
//! debug build: the layers and typed states cost nothing only when optimized.
//!
//! ```text
//! cargo test --release -p server --test it -- call_bench:: --ignored --nocapture
//! ```
//!
//! The seeding (a database file with [`ITEMS`] counterparties, `infobase.create`, the logins) and a
//! warm-up run come before any timing; every timed run is only the calls, and every response in it
//! is checked. `OBLIK_PERF=1` also prints the spans of the dispatcher (`call`, `call:handler`, …,
//! `store::perf`) of the timed runs of each method and level alone.
//!
//! What can be compared «before and after»: two runs of this test on the same machine one after the
//! other (before: the base commit; after: the change), release builds, a quiet machine (the load
//! average is printed). A change keeps the time if, for every method and level, its median is not
//! above the largest run of the base and not more than 5 % above the median of the base. If the
//! second condition fails, the runs are repeated in the order base → change → base, and both pairs
//! decide.

use std::time::{Duration, Instant};

use crate::build_app;
use serde_json::{Value, json};
use server::app_mode::open_state;
use server::paths::Layout;
use server::{AppState, AuthMode, Caller, OriginPolicy};

const PORT: u16 = 17380;
/// Calls of one run.
const CALLS: usize = 200;
/// Runs of one method on one level (the median is printed).
const RUNS: usize = 5;
/// The number of counterparties in the database, which the list returns.
const ITEMS: usize = 50;

/// The three calls: `(label, method, params)`.
fn calls() -> [(&'static str, &'static str, Value); 3] {
    [
        ("дешеве читання", "system.info.get", json!({})),
        (
            "список",
            "catalog.list",
            json!({"type": "counterparty", "limit": 100}),
        ),
        (
            "запис, пробний запуск",
            "catalog.save",
            json!({"type": "counterparty", "item": {"name": "Пробний контрагент", "data": {}}, "dryRun": true}),
        ),
    ]
}

fn body(method: &str, params: &Value) -> String {
    json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}).to_string()
}

/// Whether an answer is a success.
fn is_ok(response: Option<&Value>) -> bool {
    response.is_some_and(|v| v.get("result").is_some() && v.get("error").is_none())
}

#[track_caller]
fn ok(response: Option<Value>, what: &str) -> Value {
    assert!(is_ok(response.as_ref()), "{what}: {response:#?}");
    response.unwrap_or_default()
}

fn median(mut v: Vec<Duration>) -> Duration {
    v.sort();
    v[v.len() / 2]
}

/// One method on one level: the median, the minimum and the maximum of [`RUNS`] runs, per call,
/// and the spans of the timed runs. `call` answers whether the call succeeded.
struct Measured {
    median: Duration,
    min: Duration,
    max: Duration,
    spans: Option<String>,
}

fn measure(what: &str, mut call: impl FnMut() -> bool) -> Measured {
    // A warm-up run: the caches of the statements and of the access view.
    for _ in 0..CALLS / 4 {
        assert!(call(), "{what}: a call of the warm-up failed");
    }
    // What the seeding and the warm-up gathered is not part of the timed runs.
    if store::perf::enabled() {
        let _ = store::perf::take();
    }
    let mut runs = Vec::new();
    let mut failed = 0;
    for _ in 0..RUNS {
        let start = Instant::now();
        for _ in 0..CALLS {
            if !call() {
                failed += 1;
            }
        }
        runs.push(start.elapsed() / u32::try_from(CALLS).expect("calls"));
    }
    assert_eq!(failed, 0, "{what}: calls failed in the timed runs");
    let spans = store::perf::enabled().then(|| store::perf::take().render(15));
    Measured {
        min: *runs.iter().min().expect("runs"),
        max: *runs.iter().max().expect("runs"),
        median: median(runs),
        spans,
    }
}

fn load() -> String {
    let avg = std::fs::read_to_string("/proc/loadavg").unwrap_or_default();
    let cpus = std::thread::available_parallelism().map_or(0, std::num::NonZero::get);
    format!(
        "load average {} ({cpus} потоків)",
        avg.split_whitespace().take(3).collect::<Vec<_>>().join(" ")
    )
}

fn us(d: Duration) -> String {
    d.as_micros().to_string()
}

fn cell(m: &Measured) -> String {
    format!("{} ({}–{})", us(m.median), us(m.min), us(m.max))
}

#[test]
#[ignore = "a measurement: prints the time of a call, run with --release --ignored --nocapture"]
fn the_time_of_a_call() {
    if cfg!(debug_assertions) {
        panic!(
            "the measurement is taken in a release build: cargo test --release -p server --test it -- call_bench:: --ignored --nocapture"
        );
    }
    let dir = tempfile::Builder::new()
        .prefix("oblik-call-bench-")
        .tempdir()
        .expect("directory");

    // The engine: a database file, as «Система».
    let engine = build_app(None).expect("app");
    let mut conn = engine.open(dir.path().join("engine.db")).expect("base");
    for i in 0..ITEMS {
        let save = body(
            "catalog.save",
            &json!({"type": "counterparty", "item": {"name": format!("Контрагент {i:03}"), "data": {}}}),
        );
        ok(
            engine.handle_message(&mut conn, &save).response,
            "seed engine",
        );
    }

    // The `ledgerd app` server: a database in the data directory and a session token.
    let data = dir.path().join("data");
    let app: AppState = crate::app_client::with_admin(
        open_state(
            build_app(None).expect("app"),
            Layout::new(&data),
            None,
            OriginPolicy::own_origin(PORT),
            PORT,
        )
        .expect("app mode"),
    )
    .with_auth(AuthMode::Required);
    let created = ok(
        app.dispatch_blocking(
            &body(
                "infobase.create",
                &json!({"serverPassword": crate::app_client::ADMIN_PASSWORD, "name": "Замір", "template": "empty",
                    "firstUser": {"name": "Анна Коваль", "password": crate::app_client::PASSWORD}}),
            ),
            &Caller::local(),
        )
        .response,
        "infobase.create",
    );
    let caller = Caller {
        token: created["result"]["token"].as_str().map(str::to_string),
        ..Caller::local()
    };
    for i in 0..ITEMS {
        let save = body(
            "catalog.save",
            &json!({"type": "counterparty", "item": {"name": format!("Контрагент {i:03}"), "data": {}}}),
        );
        ok(app.dispatch_blocking(&save, &caller).response, "seed app");
    }
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("runtime");

    let before = load();
    let mut lines = Vec::new();
    let mut spans = Vec::new();
    for (label, method, params) in calls() {
        let text = body(method, &params);
        let e = measure(&format!("{method} engine"), || {
            is_ok(engine.handle_message(&mut conn, &text).response.as_ref())
        });
        let s = measure(&format!("{method} server"), || {
            is_ok(app.dispatch_blocking(&text, &caller).response.as_ref())
        });
        let a = measure(&format!("{method} dispatch_as"), || {
            let out = runtime.block_on(app.dispatch_as(text.clone(), caller.clone()));
            is_ok(out.response.as_ref())
        });
        let over = s.median.saturating_sub(e.median);
        lines.push(format!(
            "| {label} | `{method}` | {} | {} | {} | {} |",
            cell(&e),
            cell(&s),
            us(over),
            cell(&a)
        ));
        for (level, m) in [("рушій", &e), ("сервер", &s), ("dispatch_as", &a)] {
            if let Some(text) = &m.spans {
                spans.push(format!("--- {method}, {level}\n{text}"));
            }
        }
    }
    println!("Час виклику, мкс: медіана {RUNS} прогонів по {CALLS} викликів (мінімум–максимум)");
    println!("до заміру: {before}; після: {}", load());
    println!(
        "| виклик | метод | рушій | сервер (app, сеанс) | сервер − рушій | сервер через dispatch_as |"
    );
    println!("|---|---|---|---|---|---|");
    for l in lines {
        println!("{l}");
    }
    for s in spans {
        println!("{s}");
    }
}
