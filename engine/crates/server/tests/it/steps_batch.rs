//! A long write started by an element of a batch that writes: the batch holds no lease for its
//! elements, each takes the writer for itself, and the steps of the task it started must still give
//! the writer back between them, as those of a single call do. A write by another user outside the
//! area of the task goes through while the task runs.

use std::time::{Duration, Instant};

use crate::build_app;
use serde_json::{Value, json};
use server::app_mode::open_state;
use server::paths::Layout;
use server::{AppState, OriginPolicy};

use super::app_client::{Client, call, rpc};

const PORT: u16 = 17384;

fn start(dir: &std::path::Path) -> AppState {
    open_state(
        build_app(None).expect("app"),
        Layout::new(dir),
        None,
        OriginPolicy::own_origin(PORT),
        PORT,
    )
    .expect("app mode state")
}

async fn dispatch(c: &Client, body: Value) -> Value {
    let caller = server::Caller {
        token: c.token(),
        ..server::Caller::local()
    };
    c.dispatch_as(body.to_string(), caller)
        .await
        .response
        .expect("a response")
}

/// The state of the repost in the file of database `id`, read behind the server's back (with WAL a
/// read waits for no writer).
fn repost_state(dir: &std::path::Path, id: &str) -> Option<String> {
    let file = dir.join("bases").join(id).join("oblik.db");
    rusqlite::Connection::open(file)
        .expect("a raw connection")
        .query_row(
            "SELECT state FROM sys_core_jobs WHERE method = 'doc.repost'",
            [],
            |r| r.get(0),
        )
        .ok()
}

/// Starts a repost of a year as one request (`single`) or as an element of a batch that also reads.
/// Once it runs, the same user writes the lock date of the year before it, outside the task's area,
/// and this returns the repost state at the moment that write is answered. The writer is free
/// between the steps exactly when the write is answered while the repost still runs (a task that
/// held the writer from its first step to its last would let the write in only at its end).
async fn the_repost_when_a_write_is_answered(single: bool) -> String {
    let dir = tempfile::Builder::new()
        .prefix("oblik-steps-batch-")
        .tempdir()
        .expect("a data directory");
    let c = std::sync::Arc::new(Client::new(start(dir.path())));
    let created = rpc(
        &c,
        "infobase.create",
        json!({"serverPassword": crate::app_client::ADMIN_PASSWORD, "name": "Торгівля",
               "template": "demo_trade", "year": 2025}),
    )
    .await;
    assert!(created.get("error").is_none(), "{created:#}");
    let id = created["result"]["id"].as_str().expect("id").to_string();
    let app = c.app();
    let org = c
        .with_base(&id, |conn| {
            Ok(engine::ReadCtx::new(app, conn).organizations()?[0].id)
        })
        .expect("the organization")
        .to_string();
    let lock = call(
        &c,
        "period.lock.set",
        json!({"org": org, "date": "2024-12-31"}),
    )
    .await;
    assert!(lock.get("error").is_none(), "{lock:#}");
    let repost = json!({"jsonrpc": "2.0", "id": 1, "method": "doc.repost", "params": {"org": org, "from": "2025-01-01", "to": "2025-12-31"}});
    let body = if single {
        repost
    } else {
        json!([repost, {"jsonrpc": "2.0", "id": 2, "method": "job.list", "params": {}}])
    };
    let task = {
        let c = c.clone();
        tokio::spawn(async move { dispatch(&c, body).await })
    };
    let began = Instant::now();
    while repost_state(dir.path(), &id).as_deref() != Some("RUNNING") {
        assert!(
            began.elapsed() < Duration::from_secs(60),
            "the repost did not start: {:?}",
            repost_state(dir.path(), &id)
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    // A step or two of the repost.
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(
        repost_state(dir.path(), &id).as_deref(),
        Some("RUNNING"),
        "the repost ended before the write: the test needs a larger year"
    );
    let other = call(
        &c,
        "period.lock.set",
        json!({"org": org, "date": "2024-11-30"}),
    )
    .await;
    assert!(other.get("error").is_none(), "{other:#}");
    let state = repost_state(dir.path(), &id).expect("the task");
    let answer = task.await.expect("the repost");
    assert!(answer.to_string().contains("reposted"), "{answer:#}");
    state
}

/// A single call: the steps run on the queue, the writer is free between them.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_write_goes_between_the_steps_of_a_repost_started_by_a_call() {
    assert_eq!(the_repost_when_a_write_is_answered(true).await, "RUNNING");
}

/// A write goes between the steps of a repost started by an element of a batch, which holds no
/// lease of the message.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_write_goes_between_the_steps_of_a_repost_started_in_a_batch() {
    assert_eq!(the_repost_when_a_write_is_answered(false).await, "RUNNING");
}

/// When `job.cancel` cancels a task while its method is waiting for it, the caller learns of the
/// cancellation immediately, not after the wait of a call (`server::steps::WAIT`, 30 min).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_caller_of_a_cancelled_task_is_answered_at_once() {
    let dir = tempfile::Builder::new()
        .prefix("oblik-steps-cancel-")
        .tempdir()
        .expect("a data directory");
    let c = std::sync::Arc::new(Client::new(start(dir.path())));
    let created = rpc(
        &c,
        "infobase.create",
        json!({"serverPassword": crate::app_client::ADMIN_PASSWORD, "name": "Торгівля",
               "template": "demo_trade", "year": 2025}),
    )
    .await;
    let id = created["result"]["id"].as_str().expect("id").to_string();
    let app = c.app();
    let org = c
        .with_base(&id, |conn| {
            Ok(engine::ReadCtx::new(app, conn).organizations()?[0].id)
        })
        .expect("the organization")
        .to_string();
    let lock = call(
        &c,
        "period.lock.set",
        json!({"org": org, "date": "2024-12-31"}),
    )
    .await;
    assert!(lock.get("error").is_none(), "{lock:#}");
    let task = {
        let c = c.clone();
        let org = org.clone();
        tokio::spawn(async move {
            call(
                &c,
                "doc.repost",
                json!({"org": org, "from": "2025-01-01", "to": "2025-12-31"}),
            )
            .await
        })
    };
    tokio::time::sleep(Duration::from_millis(1500)).await;
    let list = call(&c, "job.list", json!({})).await;
    let job = list["result"]
        .as_array()
        .or_else(|| list["result"]["items"].as_array())
        .and_then(|l| l.iter().find(|j| j["state"] == "RUNNING"))
        .unwrap_or_else(|| panic!("the repost runs: {list:#}"))["id"]
        .clone();
    let cancelled = call(&c, "job.cancel", json!({"id": job})).await;
    assert!(cancelled.get("error").is_none(), "{cancelled:#}");
    let answered = tokio::time::timeout(Duration::from_secs(60), task).await;
    let answer = answered
        .expect("the caller of the cancelled task is still waiting a minute after the cancel")
        .expect("the repost");
    assert!(
        answer["error"]["message"]
            .as_str()
            .is_some_and(|m| m.contains("Скасовано")),
        "{answer:#}"
    );
}
