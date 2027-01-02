//! Trial runs started by users in the write queue of a database (`engine::platform::trial`,
//! `server::pool`). The closing screen requests several at once (the month preview, the impact of a
//! change on the closed months, the trial repost of documents), and none of them gives way to
//! another: a waiting trial waits for the one under way to end, so without a write none answers
//! 1009. A write that keeps something stops the trial under way and waits for no other: the trials
//! that waited before it give up their turn to it (`writers::most_runs_waited`: one run at most,
//! counted regardless of the machine load). The time a write waits is also bounded, with a margin
//! for a loaded machine, by the longest hold of one trial, not by all the trials that waited.
//!
//! If every trial in the queue counted as a writer to the trial under way, the preview would give
//! way to the impact and the impact to the preview until one answered 1009 `GAVE_WAY`
//! (`closing.impact.start` did so in 96 calls of 103), and the last attempt of the preview would
//! hold the writer while a write waited behind both.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use crate::build_app;
use futures_util::future::join_all;
use rusqlite::Connection;
use serde_json::{Value, json};
use server::OriginPolicy;
use server::app_mode::open_state;
use server::logging::RequestLog;
use server::paths::Layout;
use server::pool::LeaseTimes;

use engine::platform::writers::{most_last_attempts_waited, most_runs_waited, under_way};

use super::app_client::{Client, rpc};

const PORT: u16 = 17385;

/// The last month of the trade demo of these tests (`infobase.create {through}`): the month stays
/// open and has payments to post again on any later day. The months of a demo created by its year
/// alone depend on the day: once the year has passed, all of them are closed.
const STORY_ENDS: &str = "2026-11";

/// How many times each trial runs when nobody writes.
const ROUNDS: usize = 3;
/// How many writes arrive while the trials run, and the pause between them (as measured: a document
/// posted every 300 ms).
const WRITES: usize = 12;
const PAUSE: Duration = Duration::from_millis(300);
/// The room a loaded machine needs over the longest hold of one trial.
const ROOM: Duration = Duration::from_secs(1);

/// A call with the token of `c`, returned with the timings of its database lease.
async fn timed(c: &Client, method: &str, params: Value) -> (Value, LeaseTimes) {
    let body = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
    let caller = server::Caller {
        token: c.token(),
        ..server::Caller::local()
    };
    let mut log = RequestLog::default();
    let (out, _) = c
        .dispatch_with_log(body.to_string(), caller, Some(&mut log))
        .await;
    (out.response.expect("a response"), log.lease_times())
}

/// The calls of one trial client: every response with the timings of its lease.
type Runs = Vec<(Value, LeaseTimes)>;

/// The trade demo database in a server file: the organization with the most closed months, the
/// month after them, and the documents posted in that month.
struct Trade {
    file: std::path::PathBuf,
    org: String,
    period: String,
    posted: Vec<String>,
}

async fn trade(c: &Client, dir: &std::path::Path) -> Trade {
    let created = rpc(
        c,
        "infobase.create",
        json!({"serverPassword": crate::app_client::ADMIN_PASSWORD, "name": "Торгівля",
               "template": "demo_trade", "through": STORY_ENDS}),
    )
    .await;
    assert!(created.get("error").is_none(), "{created:#}");
    let id = created["result"]["id"].as_str().expect("id").to_string();
    let file = dir.join("bases").join(&id).join("oblik.db");
    trade_of(c, dir, &file)
}

/// [`trade`] for the trade demo database at `file`.
fn trade_of(_c: &Client, _dir: &std::path::Path, file: &std::path::Path) -> Trade {
    let file = file.to_path_buf();
    let raw = Connection::open(&file).expect("a raw connection");
    let (org, last): (String, String) = raw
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
    let posted: Vec<String> = raw
        .prepare(
            "SELECT id FROM pri_core_documents
              WHERE org_id = ?1 AND type = 'cash.bank_payment' AND status = 'POSTED'
                AND substr(date, 1, 7) = ?2
              ORDER BY date, seq",
        )
        .and_then(|mut s| {
            s.query_map([&org, &period], |r| r.get(0))?
                .collect::<Result<_, _>>()
        })
        .expect("the payments of the month");
    assert!(posted.len() > 1, "payments posted in {period}");
    Trade {
        file,
        org,
        period,
        posted,
    }
}

/// The trials that the closing screen requests at the same time.
fn trials(t: &Trade) -> Vec<(&'static str, Value)> {
    vec![
        (
            "closing.month.preview",
            json!({"org": t.org, "period": t.period}),
        ),
        ("closing.impact.start", json!({"org": t.org})),
        (
            "integrity.repost.start",
            json!({"org": t.org, "from": format!("{}-01", t.period), "to": format!("{}-10", t.period)}),
        ),
    ]
}

fn ms(d: Duration) -> u128 {
    d.as_millis()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn trials_of_people_wait_for_each_other_and_a_write_waits_for_one_run() {
    let dir = tempfile::Builder::new()
        .prefix("oblik-trial-queue-")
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
    let t = trade(&c, dir.path()).await;
    let trials = trials(&t);
    for (method, params) in &trials {
        let (v, _) = timed(&c, method, params.clone()).await;
        assert!(v.get("error").is_none(), "{method}: {v:#}");
    }

    // Nobody writes: the screen requests all three at the same time, a few times, and every call
    // answers. The two computations wait for each other and also for the preview, which they give
    // way to once.
    let mut alone: Vec<Runs> = vec![Vec::new(); trials.len()];
    for _ in 0..ROUNDS {
        let round = join_all(
            trials
                .iter()
                .map(|(method, params)| timed(&c, method, params.clone())),
        )
        .await;
        for (runs, run) in alone.iter_mut().zip(round) {
            runs.push(run);
        }
    }
    for ((method, _), runs) in trials.iter().zip(&alone) {
        for (v, _) in runs {
            assert!(
                v.get("error").is_none(),
                "{method} did not answer among the trials of the screen: {v:#}"
            );
        }
    }
    let longest = alone
        .iter()
        .flatten()
        .filter_map(|(_, times)| times.write_hold)
        .max()
        .expect("the trials held the writer");

    // The same trials while documents are posted: a write waits only for the run under way.
    let stop = AtomicBool::new(false);
    let loops = join_all(trials.iter().map(|(method, params)| {
        let (c, stop) = (&c, &stop);
        async move {
            let mut runs = Vec::new();
            while !stop.load(Ordering::SeqCst) {
                runs.push(timed(c, method, params.clone()).await);
            }
            runs
        }
    }));
    let writes = async {
        let mut waits = Vec::new();
        for i in 0..WRITES {
            tokio::time::sleep(PAUSE).await;
            let doc = &t.posted[i % t.posted.len()];
            let (v, times) = timed(&c, "doc.post", json!({"id": doc})).await;
            assert!(v.get("error").is_none(), "doc.post: {v:#}");
            waits.push(times.write_wait.unwrap_or_default());
        }
        stop.store(true, Ordering::SeqCst);
        waits
    };
    let (during, waits) = tokio::join!(loops, writes);

    let runs = most_runs_waited(&t.file);
    let waited: Vec<u128> = waits.iter().copied().map(ms).collect();
    let answers: Vec<String> = trials
        .iter()
        .zip(&during)
        .map(|((method, _), runs)| {
            let gave = runs
                .iter()
                .filter(|(v, _)| v["error"]["data"]["kind"] == "GAVE_WAY")
                .count();
            format!("{method}: {} calls, 1009 GAVE_WAY {gave}", runs.len())
        })
        .collect();
    eprintln!(
        "the longest hold of a trial alone {} ms; the waits of the writes {waited:?} ms; \
         the most runs a write waited for {runs}; {answers:?}",
        ms(longest)
    );
    assert!(
        runs <= 1,
        "a write waited for {runs} trial runs: the trials that waited before it did not give their turn"
    );
    let lasts = most_last_attempts_waited(&t.file);
    assert!(lasts <= 1, "a write waited for {lasts} last attempts");
    // A write waits for one look of the run under way and, once the patience of a preview has run
    // out, for one last attempt: its run, or its limit for holding the writer.
    let bound = longest.max(engine::platform::trial::last_limit()) + ROOM;
    assert!(
        waits.iter().all(|w| *w <= bound),
        "a write waited {waited:?} ms, past one trial or last attempt ({} ms) and the room of a \
         loaded machine",
        ms(bound - ROOM)
    );
    // The preview the user is waiting for answers regardless of the writes: its last attempt runs
    // to the end.
    for (v, _) in &during[0] {
        assert!(
            v.get("error").is_none(),
            "closing.month.preview did not answer: {v:#}"
        );
    }
}

/// How long a preview may take while two clients write without a pause: the lease waits (the first,
/// the repeats, the last attempt), each bounded by `trial::last_limit`, plus the last run and a
/// margin for a loaded machine. This is far below the limit of the write queue
/// (`pool::DEFAULT_WRITE_WAIT`, 50 s), beyond which a preview answers 1009 `BUSY`.
const UNDER_WRITES: Duration = Duration::from_secs(25);

/// Two clients post documents one after another without a pause, so a write is always waiting in
/// the queue of the database. A user's trial in the queue gives its turn to waiting writes only
/// while it has waited less than `trial::last_limit`; after that it keeps its turn. So the preview
/// answers, and its last attempt holds the writer for one run at most.
///
/// If every trial lease, the last attempt included, gave the permit back to any write in the queue,
/// then under two writers the permit would never stay with the preview: it would wait up to the
/// queue limit (50 s) and answer 1009 `BUSY`, and so would every repeat by the client.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_preview_answers_while_two_clients_write_without_a_pause() {
    let dir = tempfile::Builder::new()
        .prefix("oblik-trial-queue-writes-")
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
    let t = trade(&c, dir.path()).await;
    let preview = json!({"org": t.org, "period": t.period});
    let (v, _) = timed(&c, "closing.month.preview", preview.clone()).await;
    assert!(v.get("error").is_none(), "closing.month.preview: {v:#}");

    let stop = AtomicBool::new(false);
    let writers = join_all((0..2).map(|w| {
        let (c, stop, posted) = (&c, &stop, &t.posted);
        async move {
            let mut n = 0usize;
            while !stop.load(Ordering::SeqCst) {
                let doc = &posted[(w + 2 * n) % posted.len()];
                let (v, _) = timed(c, "doc.post", json!({"id": doc})).await;
                assert!(v.get("error").is_none(), "doc.post: {v:#}");
                n += 1;
            }
            n
        }
    }));
    let asked = async {
        // The writers are under way: a write waits in the queue whenever the permit is handed on.
        tokio::time::sleep(Duration::from_millis(500)).await;
        let began = std::time::Instant::now();
        let (v, times) = timed(&c, "closing.month.preview", preview.clone()).await;
        let took = began.elapsed();
        stop.store(true, Ordering::SeqCst);
        (v, times, took)
    };
    let (posts, (v, times, took)) = tokio::join!(writers, asked);
    eprintln!(
        "the preview took {} ms (held the writer {:?}); posts meanwhile {posts:?}",
        ms(took),
        times.write_hold
    );
    assert!(
        v.get("error").is_none(),
        "closing.month.preview did not answer under two writers in {} ms: {v:#}",
        ms(took)
    );
    assert!(
        took <= UNDER_WRITES,
        "closing.month.preview took {} ms under two writers",
        ms(took)
    );
    assert!(
        posts.iter().all(|n| *n > 0),
        "the writers wrote meanwhile: {posts:?}"
    );
}

/// Test trials (`trialstub`): a computation and a preview the user waits for, each counting `n`
/// rows of a recursive query. A run lasts as long as requested and keeps looking for waiters.
mod stubs {
    use engine::usecase::{Access, Computation, Next, Plan, Trial, TrialClass};
    use engine::{BoundedReads, ReadCtx, WriteCtx};
    use serde::{Deserialize, Serialize};

    engine::input! {
        pub struct RowsInput {
            n: "positive_integer",
        }
    }

    fn count(ctx: &mut WriteCtx<'_>, input: &RowsInput) -> engine::error::Result<i64> {
        rows(ctx, input.n.unwrap_or(1))
    }

    fn rows(ctx: &mut WriteCtx<'_>, n: i64) -> engine::error::Result<i64> {
        Ok(ctx
            .own_tables()
            .prepare_cached(
                "WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM c WHERE x < ?1)
                 SELECT count(*) FROM c",
            )?
            .query_row([n], |r| r.get(0))?)
    }

    engine::input! {
        pub struct PartsInput {
            n: "positive_integer",
            parts: "positive_integer",
        }
    }

    /// Where the next part of [`Parts`] begins and the rows counted so far.
    #[derive(Serialize, Deserialize)]
    pub struct PartsAt {
        done: u64,
        sum: i64,
    }

    /// A computation in parts: `parts` parts of `n` rows each; the result is their sum.
    pub struct Parts;

    impl Computation for Parts {
        const NAME: &'static str = "trialstub.parts.start";
        const DESCRIPTION: &'static str = "Тестове обчислення частинами заданої тривалості";
        const ACCESS: Access = Access::Public;
        type Input = PartsInput;
        type Cursor = PartsAt;
        type Output = i64;

        fn plan(
            &self,
            input: &PartsInput,
            _ctx: &ReadCtx<'_>,
        ) -> engine::error::Result<Plan<PartsAt>> {
            Ok(Plan {
                total: u64::try_from(input.parts.unwrap_or(1)).unwrap_or(1),
                start: PartsAt { done: 0, sum: 0 },
            })
        }

        fn part(
            &self,
            input: &PartsInput,
            mut at: PartsAt,
            ctx: &mut WriteCtx<'_>,
        ) -> engine::error::Result<Next<PartsAt, i64>> {
            at.sum += rows(ctx, input.n.unwrap_or(1))?;
            at.done += 1;
            if at.done >= u64::try_from(input.parts.unwrap_or(1)).unwrap_or(1) {
                return Ok(Next::Done(at.sum));
            }
            Ok(Next::More(at))
        }

        fn progress(&self, at: &PartsAt) -> Option<u64> {
            Some(at.done)
        }
    }

    pub struct Count;

    impl Trial for Count {
        const NAME: &'static str = "trialstub.count";
        const DESCRIPTION: &'static str = "Тестове обчислення заданої тривалості";
        const ACCESS: Access = Access::Public;
        const CLASS: TrialClass = TrialClass::Computation;
        type Input = RowsInput;
        type Output = i64;

        fn execute(&self, input: RowsInput, ctx: &mut WriteCtx<'_>) -> engine::error::Result<i64> {
            count(ctx, &input)
        }
    }

    pub struct Preview;

    impl Trial for Preview {
        const NAME: &'static str = "trialstub.preview";
        const DESCRIPTION: &'static str = "Тестовий перегляд заданої тривалості";
        const ACCESS: Access = Access::Public;
        const CLASS: TrialClass = TrialClass::Interactive;
        type Input = RowsInput;
        type Output = i64;

        fn execute(&self, input: RowsInput, ctx: &mut WriteCtx<'_>) -> engine::error::Result<i64> {
            count(ctx, &input)
        }
    }

    pub struct Module;

    impl engine::Module for Module {
        fn manifest(&self) -> engine::Manifest {
            engine::Manifest::new("trialstub", "trialstub")
                .applies_to_all("тестова реєстрація")
                .version("0.1.0")
                .summary("Тестові пробні методи заданої тривалості")
                .without_guide("тестовий модуль черги записувача; шлях — api.module trialstub")
        }
        fn register(&self, m: &mut engine::ModuleBuilder<'_>) {
            m.usecase(Count);
            m.usecase(Preview);
            m.computation(Parts);
        }
    }
}

/// A server with the test trials, its data directory, a client in a new database created from
/// `template`, and the database file.
async fn with_stubs(
    prefix: &str,
    template: &str,
) -> (Client, tempfile::TempDir, String, std::path::PathBuf) {
    let dir = tempfile::Builder::new()
        .prefix(prefix)
        .tempdir()
        .expect("a data directory");
    let app = crate::app_builder()
        .module(stubs::Module)
        .build()
        .expect("the app with the trials of the tests");
    let c = Client::new(
        open_state(
            app,
            Layout::new(dir.path()),
            None,
            OriginPolicy::own_origin(PORT),
            PORT,
        )
        .expect("app mode state"),
    );
    let mut base = json!({"serverPassword": crate::app_client::ADMIN_PASSWORD, "name": "Черга",
                          "template": template});
    // An empty database has no story to end.
    if template != "empty" {
        base["through"] = json!(STORY_ENDS);
    }
    let created = rpc(&c, "infobase.create", base).await;
    assert!(created.get("error").is_none(), "{created:#}");
    let id = created["result"]["id"].as_str().expect("id").to_string();
    let file = dir.path().join("bases").join(&id).join("oblik.db");
    (c, dir, id, file)
}

/// The rows of `trialstub.count` that hold the writer a second at least, and how long alone.
async fn long_rows(c: &Client) -> (i64, Duration) {
    let mut n: i64 = 250_000;
    loop {
        let began = std::time::Instant::now();
        let (v, _) = timed(c, "trialstub.count", json!({"n": n})).await;
        let took = began.elapsed();
        assert_eq!(v["result"], n, "{v:#}");
        if took >= Duration::from_secs(1) {
            return (n, took);
        }
        n *= 2;
    }
}

/// Waits until a trial is under way on the database at `file`.
async fn until_under_way(file: &std::path::Path) {
    let began = std::time::Instant::now();
    while !under_way(file) {
        assert!(
            began.elapsed() < Duration::from_secs(30),
            "no trial under way"
        );
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    // past its first look
    tokio::time::sleep(Duration::from_millis(50)).await;
}

/// A preview the user is waiting for does not wait for a whole computation: the running computation
/// gives way to it at a look and runs again after it.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_preview_does_not_wait_for_a_computation() {
    let (c, _dir, _, file) = with_stubs("oblik-trial-ranks-", "empty").await;
    let (n, alone) = long_rows(&c).await;
    let computation = timed(&c, "trialstub.count", json!({"n": n}));
    let preview = async {
        until_under_way(&file).await;
        let began = std::time::Instant::now();
        let (v, _) = timed(&c, "trialstub.preview", json!({"n": 1000})).await;
        (v, began.elapsed())
    };
    let ((computed, _), (previewed, took)) = tokio::join!(computation, preview);
    eprintln!(
        "the computation alone {} ms; the preview during it {} ms",
        ms(alone),
        ms(took)
    );
    assert_eq!(previewed["result"], 1000, "{previewed:#}");
    assert_eq!(
        computed["result"], n,
        "the computation ran again: {computed:#}"
    );
    assert!(
        took <= alone / 2,
        "the preview waited {} ms for a computation of {} ms",
        ms(took),
        ms(alone)
    );
}

/// The background trial (the trial re-closing of the server) waits in the server queue as nobody
/// and gives way to a user's computation (otherwise only an engine test catches the mutation «the
/// background of the rank of a person»).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_trial_of_the_background_gives_way_to_a_computation_of_a_person() {
    let (c, _dir, id, file) = with_stubs("oblik-trial-background-", "empty").await;
    let (n, alone) = long_rows(&c).await;
    let state: server::AppState = (*c).clone();
    let background = tokio::task::spawn_blocking(move || {
        engine::platform::writers::in_background(|| {
            let app = state.app();
            state.services().with_base_background(app, &id, |conn| {
                app.call_as(
                    conn,
                    engine::Actor::system(),
                    "trialstub.count",
                    json!({"n": n}),
                )
                .map(|(v, _)| v)
            })
        })
    });
    let person = async {
        until_under_way(&file).await;
        let began = std::time::Instant::now();
        let (v, _) = timed(&c, "trialstub.count", json!({"n": 1000})).await;
        (v, began.elapsed())
    };
    let (background, (counted, took)) = tokio::join!(background, person);
    eprintln!(
        "the background alone {} ms; the computation of a person during it {} ms",
        ms(alone),
        ms(took)
    );
    assert_eq!(counted["result"], 1000, "{counted:#}");
    let e = background
        .expect("the thread of the background")
        .expect_err("the background gave way");
    assert_eq!(e.data()["kind"], "GAVE_WAY", "{e} {}", e.data());
    assert!(
        took <= alone / 2,
        "the computation of a person waited {} ms for the background of {} ms",
        ms(took),
        ms(alone)
    );
}

/// Under writes without a pause, previews that are past their patience hold the place of the last
/// attempt one at a time, and a write waits for one last attempt at most: a script that asks for a
/// few previews at once never makes a write wait for a few last attempts.
#[tokio::test(flavor = "multi_thread", worker_threads = 6)]
async fn a_write_waits_for_one_last_attempt_however_many_previews_lost_patience() {
    let (c, dir, _, file) = with_stubs("oblik-trial-place-", "demo_trade").await;
    let t = trade_of(&c, dir.path(), &file);
    let (n, _) = long_rows(&c).await;
    // A preview of about a third of a second.
    let rows = json!({"n": (n / 3).max(1)});
    let stop = AtomicBool::new(false);
    let writers = join_all((0..2).map(|w| {
        let (c, stop, posted) = (&c, &stop, &t.posted);
        async move {
            let mut n = 0usize;
            while !stop.load(Ordering::SeqCst) {
                let doc = &posted[(w + 2 * n) % posted.len()];
                let (v, _) = timed(c, "doc.post", json!({"id": doc})).await;
                assert!(v.get("error").is_none(), "doc.post: {v:#}");
                n += 1;
            }
            n
        }
    }));
    let previews = join_all((0..3).map(|_| {
        let (c, rows) = (&c, rows.clone());
        async move {
            let (v, _) = timed(c, "trialstub.preview", rows).await;
            v
        }
    }));
    let asked = async {
        tokio::time::sleep(Duration::from_millis(300)).await;
        let answers = previews.await;
        stop.store(true, Ordering::SeqCst);
        answers
    };
    let (posts, answers) = tokio::join!(writers, asked);
    let lasts = most_last_attempts_waited(&file);
    let runs = most_runs_waited(&file);
    eprintln!("posts {posts:?}; a write waited for {runs} runs and {lasts} last attempts at most");
    for v in &answers {
        assert!(v.get("error").is_none(), "a preview did not answer: {v:#}");
    }
    assert!(lasts <= 1, "a write waited for {lasts} last attempts");
    assert!(runs <= 1, "a write waited for {runs} runs");
}

/// A computation that waited behind another computation of the closing screen (equal ranks wait for
/// each other) has given way to nobody, so the wait does not use up its patience. The screen
/// requests the impact and the check of the repost at the same time. On a large database the first
/// runs for seconds (`closing.impact.start` takes 7–10 s on x86, ×2,2 on the Pi), and when a
/// colleague's write stops it, the permit passes to the second one first, in queue order. The
/// second one gives it back to the write and runs after it. It must not answer 1009 `GAVE_WAY`
/// immediately without running, as it would if its wait behind the first counted as patience lost
/// to the writes.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_computation_behind_a_computation_keeps_its_patience_for_the_writes() {
    let (c, dir, _, file) = with_stubs("oblik-trial-patience-", "demo_trade").await;
    let t = trade_of(&c, dir.path(), &file);
    let (n, alone) = long_rows(&c).await;
    // The first computation runs longer than the patience of the one behind it, even the patience
    // of a computation.
    let limit = engine::platform::trial::computation_patience();
    let first_for = limit + Duration::from_secs(1);
    let rows = i64::try_from(
        u128::from(n.unsigned_abs()) * first_for.as_millis() / alone.as_millis().max(1) + 1,
    )
    .expect("rows of a few seconds");
    let began = std::time::Instant::now();
    let first = timed(&c, "trialstub.count", json!({"n": rows}));
    let second = async {
        until_under_way(&file).await;
        tokio::time::sleep(Duration::from_millis(100)).await;
        timed(&c, "trialstub.count", json!({"n": 1000})).await
    };
    let write = async {
        until_under_way(&file).await;
        // The second one has waited behind the first longer than its patience.
        tokio::time::sleep(limit + Duration::from_millis(400)).await;
        let (v, _) = timed(&c, "doc.post", json!({"id": t.posted[0]})).await;
        (v, began.elapsed())
    };
    let ((first, _), (second, _), (posted, at)) = tokio::join!(first, second, write);
    eprintln!(
        "the first computation of {rows} rows ≈ {} ms alone; the write at {} ms",
        ms(first_for),
        ms(at)
    );
    assert!(posted.get("error").is_none(), "doc.post: {posted:#}");
    assert_eq!(
        second["result"], 1000,
        "the second computation lost its patience behind the first: {second:#}"
    );
    assert_eq!(first["result"], rows, "the first ran again: {first:#}");
}

/// Under writes without a pause, a computation gives the permit back for as long as its patience
/// lasts and then answers 1009 `GAVE_WAY` from the queue, holding nothing. This reports a database
/// that stays busy for long before the queue limit (`BUSY` at 50 s). Its patience
/// (`trial::computation_patience`) is longer than a preview's, so that a short burst of colleagues'
/// writes does not give the accountant 1009.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_computation_under_writes_gives_way_after_its_patience() {
    let (c, dir, _, file) = with_stubs("oblik-trial-computation-patience-", "demo_trade").await;
    let t = trade_of(&c, dir.path(), &file);
    // The computation takes a second: a short one could end between two writes of a slow machine.
    let (n, _) = long_rows(&c).await;
    let stop = AtomicBool::new(false);
    // Four of them: with two, on a loaded machine both were at times between their calls, the
    // queue was empty, and the computation rightly answered instead of giving way.
    const WRITERS: usize = 4;
    let writers = join_all((0..WRITERS).map(|w| {
        let (c, stop, posted) = (&c, &stop, &t.posted);
        async move {
            let mut done = 0usize;
            while !stop.load(Ordering::SeqCst) {
                let doc = &posted[(w + WRITERS * done) % posted.len()];
                let (v, _) = timed(c, "doc.post", json!({"id": doc})).await;
                assert!(v.get("error").is_none(), "doc.post: {v:#}");
                done += 1;
            }
            done
        }
    }));
    let asked = async {
        tokio::time::sleep(Duration::from_millis(500)).await;
        let began = std::time::Instant::now();
        let (v, _) = timed(&c, "trialstub.count", json!({"n": n})).await;
        let took = began.elapsed();
        stop.store(true, Ordering::SeqCst);
        (v, took)
    };
    let (posts, (v, took)) = tokio::join!(writers, asked);
    eprintln!(
        "the computation answered in {} ms; posts {posts:?}",
        ms(took)
    );
    let patience = engine::platform::trial::computation_patience();
    assert_eq!(v["error"]["data"]["kind"], "GAVE_WAY", "{v:#}");
    assert!(
        took >= patience,
        "the computation gave way after {} ms, before its patience of {} ms",
        ms(took),
        ms(patience)
    );
    assert!(
        took < server::pool::DEFAULT_WRITE_WAIT,
        "the computation waited {} ms, to the limit of the queue",
        ms(took)
    );
}

/// A short burst of a colleague's writes with pauses between them does not give the accountant 1009:
/// the computation starts in every pause and the next write stops it, more times than the server
/// repeats a preview (`trial::GIVE_WAY_TIMES`), but it is repeated for as long as its patience lasts,
/// so it answers once the burst is over.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_computation_outlasts_a_burst_of_writes_shorter_than_its_patience() {
    let (c, dir, _, file) = with_stubs("oblik-trial-burst-", "demo_trade").await;
    let t = trade_of(&c, dir.path(), &file);
    let (n, alone) = long_rows(&c).await;
    let burst = engine::platform::trial::computation_patience() / 3;
    let writes = async {
        until_under_way(&file).await;
        let began = std::time::Instant::now();
        let mut done = 0usize;
        while began.elapsed() < burst {
            let doc = &t.posted[done % t.posted.len()];
            let (v, _) = timed(&c, "doc.post", json!({"id": doc})).await;
            assert!(v.get("error").is_none(), "doc.post: {v:#}");
            done += 1;
            tokio::time::sleep(PAUSE).await;
        }
        done
    };
    let began = std::time::Instant::now();
    let computation = async {
        let (v, _) = timed(&c, "trialstub.count", json!({"n": n})).await;
        (v, began.elapsed())
    };
    let (posts, (v, took)) = tokio::join!(writes, computation);
    eprintln!(
        "{posts} posts in a burst of {} ms; the computation of {} ms answered in {} ms",
        ms(burst),
        ms(alone),
        ms(took)
    );
    assert_eq!(
        v["result"], n,
        "a burst shorter than the patience of the computation stopped it: {v:#}"
    );
}

/// A computation in parts: its start returns the task immediately, every part runs on the server
/// queue as a trial of computation rank, and the task ends with the sum of all its parts, as one
/// run would. A user's preview and a write requested during a part wait for one look of it, not for
/// the whole part (the part gives way and is tried again).
#[tokio::test(flavor = "multi_thread", worker_threads = 6)]
async fn a_computation_in_parts_answers_at_once_and_its_parts_wait_for_previews_and_writes() {
    let (c, dir, _, file) = with_stubs("oblik-trial-parts-", "demo_trade").await;
    let t = trade_of(&c, dir.path(), &file);
    let (n, alone) = long_rows(&c).await;
    let began = std::time::Instant::now();
    let (started, _) = timed(&c, "trialstub.parts.start", json!({"n": n, "parts": 3})).await;
    let answered = began.elapsed();
    assert_eq!(started["result"]["state"], "RUNNING", "{started:#}");
    assert_eq!(started["result"]["total"], 3, "{started:#}");
    let id = started["result"]["id"]
        .as_str()
        .expect("the task")
        .to_string();
    assert!(
        answered < alone / 2,
        "the start waited {} ms: a part takes {} ms",
        ms(answered),
        ms(alone)
    );
    // A user's preview runs during a part.
    until_under_way(&file).await;
    let began = std::time::Instant::now();
    let (previewed, _) = timed(&c, "trialstub.preview", json!({"n": 1000})).await;
    let preview_took = began.elapsed();
    assert_eq!(previewed["result"], 1000, "{previewed:#}");
    // A write during a part.
    until_under_way(&file).await;
    let began = std::time::Instant::now();
    let (posted, _) = timed(&c, "doc.post", json!({"id": t.posted[0]})).await;
    let write_took = began.elapsed();
    assert!(posted.get("error").is_none(), "doc.post: {posted:#}");
    eprintln!(
        "a part alone {} ms; the start answered in {} ms; a preview during a part {} ms, a write {} ms",
        ms(alone),
        ms(answered),
        ms(preview_took),
        ms(write_took)
    );
    assert!(
        preview_took <= alone / 2,
        "the preview waited {} ms for a part of {} ms",
        ms(preview_took),
        ms(alone)
    );
    assert!(
        write_took <= alone / 2,
        "the write waited {} ms for a part of {} ms",
        ms(write_took),
        ms(alone)
    );
    // The task continues and ends with every part counted once.
    let deadline = std::time::Instant::now() + Duration::from_secs(120);
    let done = loop {
        let (v, _) = timed(&c, "job.get", json!({"id": id})).await;
        if v["result"]["state"] != "RUNNING" {
            break v;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "the parts did not end: {v:#}"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    };
    assert_eq!(done["result"]["state"], "DONE", "{done:#}");
    assert_eq!(done["result"]["done"], 3, "{done:#}");
    assert_eq!(done["result"]["result"], 3 * n, "{done:#}");
}
