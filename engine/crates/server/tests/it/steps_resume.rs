//! A long write interrupted by a server stop resumes after the next start. The task is stored in
//! the database (`sys_core_jobs`, with the cursor written at every step). The server catalog hints
//! which databases have one (`sys_server_jobs`); the hint is written when the steps are queued,
//! before the first step. At the next start, maintenance queues the steps for the hinted databases.

use std::time::{Duration, Instant};

use crate::build_app;
use rusqlite::Connection;
use serde_json::json;
use server::app_mode::open_state;
use server::jobs::maintenance::Schedule;
use server::paths::Layout;
use server::{AppState, OriginPolicy};

use super::app_client::{Client, rpc};

const PORT: u16 = 17383;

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

/// The state of task `job`, read from the file of database `id`, bypassing the server.
fn state_of(dir: &std::path::Path, id: &str, job: &str) -> String {
    let file = dir.join("bases").join(id).join("oblik.db");
    Connection::open(file)
        .expect("a raw connection")
        .query_row(
            "SELECT state FROM sys_core_jobs WHERE id = ?1",
            [job],
            |r| r.get(0),
        )
        .expect("the task in the base")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_task_left_by_a_stop_goes_on_after_the_next_start() {
    let dir = tempfile::Builder::new()
        .prefix("oblik-steps-resume-")
        .tempdir()
        .expect("a data directory");
    let c = Client::new(start(dir.path()));
    let created = rpc(
        &c,
        "infobase.create",
        json!({"serverPassword": crate::app_client::ADMIN_PASSWORD, "name": "Торгівля",
               "template": "demo_trade", "year": 2025}),
    )
    .await;
    let id = created["result"]["id"].as_str().expect("id").to_string();
    let app = c.app();
    // The repost of the year starts (one short transaction) and its steps are queued, so the hint
    // is in the catalog before any step. The server then stops immediately.
    let job = c
        .with_base(&id, |conn| {
            let org = engine::ReadCtx::new(app, conn).organizations()?[0].id;
            // The demo closes its year, so the lock date is moved back before it, as the accountant
            // would to repost a closed year (otherwise every document is «Період закрито»).
            app.call_as(
                conn,
                engine::Actor::system(),
                "period.lock.set",
                json!({"org": org, "date": "2024-12-31"}),
            )?;
            let called = app.call_as_later(
                conn,
                engine::Actor::system(),
                "doc.repost",
                json!({"org": org, "from": "2025-01-01", "to": "2025-12-31"}),
            )?;
            Ok(engine::platform::steps::pending(&called.answer).expect("a task"))
        })
        .expect("the start of the repost");
    let server = c.services().job_server().expect("the queue of the server");
    assert!(server::steps::wait_for(&server, &id, job, Duration::ZERO).is_none());
    let hinted = server::catalog::jobs::bases(c.services().bases().unwrap().catalog()).unwrap();
    assert_eq!(hinted, vec![id.clone()], "the hint before the first step");
    drop(server);
    drop(c);
    assert_eq!(
        state_of(dir.path(), &id, &job.to_string()),
        "RUNNING",
        "the repost ended before the stop: the test needs a larger year"
    );

    // At the next start nobody opens the database, and maintenance queues its steps from the hint.
    let s = start(dir.path());
    let mut schedule = Schedule::new(s.job_server());
    schedule.tick(&s.live(), chrono::Local::now().naive_local());
    let began = Instant::now();
    while state_of(dir.path(), &id, &job.to_string()) == "RUNNING" {
        assert!(
            began.elapsed() < Duration::from_secs(600),
            "the task did not go on after the start"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(state_of(dir.path(), &id, &job.to_string()), "DONE");
    let view = s
        .with_base(&id, |conn| {
            Ok(s.app()
                .call_as(conn, engine::Actor::system(), "job.get", json!({"id": job}))?
                .0)
        })
        .expect("job.get");
    assert!(
        view["result"]["reposted"].as_i64().unwrap_or(0) > 0,
        "{view:#}"
    );
    assert!(
        view["result"]["errors"].as_array().unwrap().is_empty(),
        "{view:#}"
    );
    // The database has no running task: the hint disappears with the last step.
    let began = Instant::now();
    while !server::catalog::jobs::bases(s.services().bases().unwrap().catalog())
        .unwrap()
        .is_empty()
    {
        assert!(began.elapsed() < Duration::from_secs(30), "the hint stays");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}
