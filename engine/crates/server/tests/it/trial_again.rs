//! When a trial run gives way to a writer, the server repeats its message (`server::TrialAgain`,
//! `engine::platform::trial`) up to `GIVE_WAY_TIMES` times, each time behind the writers it gave
//! way to. An interactive trial then runs once more as the last attempt, which gives way only after
//! holding the writer for longer than `trial::last_limit()`, so the preview of a month answers even
//! while a writer is always waiting. A computation is repeated further until its patience
//! (`trial::computation_patience`) has passed, then answers 1009 `GAVE_WAY` with `retryAfterMs`, and
//! the client repeats it. Nothing from any run is kept.
//!
//! The writer here waits from before the call until it ends (`writers::waiting`). Every run that
//! gives way does so at its first look, so the number of looks made while the writer waited
//! (`writers::most_looks_waited`) counts the runs of the message.

use crate::build_app;
use rusqlite::Connection;
use serde_json::{Value, json};
use server::OriginPolicy;
use server::app_mode::open_state;
use server::paths::Layout;

use engine::platform::trial::{GIVE_WAY_TIMES, REPEAT_PAUSE, computation_patience};
use engine::platform::writers::{most_looks_waited, waiting};

use super::app_client::{Client, call, rpc};

const PORT: u16 = 17383;

fn result(v: Value) -> Value {
    assert!(v.get("error").is_none(), "unexpected error: {v:#}");
    v["result"].clone()
}

/// The response without the parts that differ between two runs of the same trial: the identifiers
/// it created (numbered by order of appearance) and a «now» timestamp.
fn masked(v: &Value) -> Value {
    fn walk(v: &Value, seen: &mut Vec<String>) -> Value {
        match v {
            Value::String(s) if engine::kernel::Id::parse(s).is_ok() => {
                let n = seen.iter().position(|x| x == s).unwrap_or_else(|| {
                    seen.push(s.clone());
                    seen.len() - 1
                });
                json!(format!("<id {n}>"))
            }
            Value::String(s) if chrono::DateTime::parse_from_rfc3339(s).is_ok() => json!("<now>"),
            Value::Array(a) => Value::Array(a.iter().map(|x| walk(x, seen)).collect()),
            Value::Object(o) => o.iter().map(|(k, x)| (k.clone(), walk(x, seen))).collect(),
            other => other.clone(),
        }
    }
    walk(v, &mut Vec::new())
}

/// Every row of every table in the database, in order.
fn content(file: &std::path::Path) -> Vec<String> {
    let raw = Connection::open(file).expect("a raw connection");
    let tables: Vec<String> = raw
        .prepare("SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY name")
        .and_then(|mut s| s.query_map([], |r| r.get(0))?.collect())
        .expect("the tables");
    let mut rows = Vec::new();
    for t in tables {
        let mut s = raw
            .prepare(&format!("SELECT * FROM \"{t}\" ORDER BY rowid"))
            .or_else(|_| raw.prepare(&format!("SELECT * FROM \"{t}\"")))
            .expect("a select");
        let n = s.column_count();
        let mut q = s.query([]).expect("the rows");
        while let Some(r) = q.next().expect("a row") {
            let cells: Vec<String> = (0..n)
                .map(|i| format!("{:?}", r.get_ref(i).expect("a cell")))
                .collect();
            rows.push(format!("{t}: {}", cells.join(" | ")));
        }
    }
    rows
}

/// The production demo database in a server: the client, the directory of the server (kept while
/// the test runs), the file, and the organization with the month after its last closed one.
struct Production {
    c: Client,
    _dir: tempfile::TempDir,
    file: std::path::PathBuf,
    org: String,
    period: String,
}

async fn production() -> Production {
    let dir = tempfile::Builder::new()
        .prefix("oblik-trial-again-")
        .tempdir()
        .expect("a data directory");
    let c = Client::new(
        open_state(
            build_app(None).expect("app"),
            Layout::new(dir.path()),
            None,
            OriginPolicy::own_origin(PORT),
            PORT,
        )
        .expect("app mode state"),
    );
    let created = result(
        rpc(
            &c,
            "infobase.create",
            json!({"serverPassword": crate::app_client::ADMIN_PASSWORD, "name": "Виробництво",
                   "template": "demo_production", "year": 2026}),
        )
        .await,
    );
    let id = created["id"].as_str().expect("id").to_string();
    let file = dir.path().join("bases").join(&id).join("oblik.db");
    let (org, last): (String, String) = Connection::open(&file)
        .expect("a raw connection")
        .query_row(
            "SELECT org_id, MAX(period) FROM pri_core_closing_periods
              WHERE state = 'CLOSED' GROUP BY org_id ORDER BY COUNT(*) DESC LIMIT 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .expect("closed months of the demo base");
    let period = last
        .parse::<engine::kernel::Period>()
        .expect("a period")
        .next()
        .to_string();
    Production {
        c,
        _dir: dir,
        file,
        org,
        period,
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_computation_that_gave_way_runs_again_until_its_patience_has_passed() {
    let Production {
        c, _dir, file, org, ..
    } = production().await;
    // A computation that is still a trial: the impact report and the checks of a period are tasks
    // in parts, while the cost recalculation is a single run.
    let costing = json!({"org": org});
    // It answers with nobody waiting.
    result(call(&c, "inventory.costing.check", costing.clone()).await);
    let before = content(&file);

    // A computation (`x-holdsWriter: COMPUTATION`): the first run and its repeats give way, each at
    // its first look, until its patience has passed; then 1009 `GAVE_WAY` to the client, which
    // repeats it later. The repeats beyond `GIVE_WAY_TIMES` do not spin: a pause before each.
    let began = std::time::Instant::now();
    {
        let _writer = waiting(&file);
        let gave = call(&c, "inventory.costing.check", costing.clone()).await;
        assert_eq!(gave["error"]["code"], 1009, "{gave:#}");
        assert_eq!(
            gave["error"]["data"],
            json!({"kind": "GAVE_WAY", "retryAfterMs": 1000}),
            "{gave:#}"
        );
    }
    let took = began.elapsed();
    let patience = computation_patience();
    assert!(
        took >= patience,
        "the computation gave way after {} ms, before its patience of {} ms",
        took.as_millis(),
        patience.as_millis()
    );
    let runs = most_looks_waited(&file);
    let paused = took.as_millis() / REPEAT_PAUSE.as_millis();
    assert!(
        runs > 1 + GIVE_WAY_TIMES as u64 && u128::from(runs) <= 1 + GIVE_WAY_TIMES as u128 + paused,
        "the computation ran {runs} times in {} ms",
        took.as_millis()
    );

    assert!(
        content(&file) == before,
        "a trial of the server kept something"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_preview_that_gave_way_runs_again_and_answers_at_its_last_attempt() {
    let Production {
        c,
        _dir,
        file,
        org,
        period,
    } = production().await;
    let preview = json!({"org": org, "period": period});
    // The answer with nobody waiting.
    let free = result(call(&c, "closing.month.preview", preview.clone()).await);
    let before = content(&file);

    // An interactive trial (`INTERACTIVE`): the first run and `GIVE_WAY_TIMES` repeats give way,
    // each at its first look, then the last attempt runs. Within its limit it runs to the end while
    // the writer still waits, and answers like a run with nobody waiting.
    {
        let _writer = waiting(&file);
        let answered = result(call(&c, "closing.month.preview", preview.clone()).await);
        assert_eq!(
            masked(&answered),
            masked(&free),
            "the last attempt answers as a run with nobody waiting"
        );
    }
    let looks = most_looks_waited(&file);
    assert!(
        looks > 1 + GIVE_WAY_TIMES as u64,
        "{looks} looks: the runs that gave way and the last attempt, which looked and went on"
    );

    assert!(
        content(&file) == before,
        "a trial of the server kept something"
    );
}
