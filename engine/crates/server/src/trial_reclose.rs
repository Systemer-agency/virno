//! The trial re-closing that runs in the background while a database is free (on the database
//! itself, not a copy, giving way to writers).
//!
//! If the accountant changed data in a closed month, the month «потребує перезакриття». Most such
//! changes do not affect the closing, and the program checks that itself: in the transaction of one
//! call on the database, the engine re-closes the organization's first stale closed month as a dry
//! run and compares the results row by row (`closing.trial.step`, `engine::closing::trial`). The
//! call gives way to a writer at every boundary between closing steps: a writer waiting for the
//! database makes the run roll back completely and answer `DEFERRED`.
//!
//! This loop (a job of the process queue, `crate::jobs`, priority `Background`, with no thread of
//! its own; a pass over a database takes a permit of the process's heavy work) decides **when** to
//! make that call:
//!
//! * **after a client write**: the pool counts the write leases of client messages for every open
//!   database ([`crate::pool::BasePool::write_activity`]); a database whose count has changed since
//!   its last check (or that has not been checked since server start) is due for a check;
//! * **only while the database is free**: nobody holds or waits for its write connection, and the
//!   last client write ended at least [`TrialConfig::idle`] ago; a database that server start is
//!   upgrading or re-closing (`crate::upgrade`) waits for that;
//! * one month per call, as «Система», on the pool's write connection through its ordinary queue,
//!   with [`TrialConfig::pause`] between calls, each made only while the database is still free:
//!   * `KEPT`: the month is current again; on to the next one;
//!   * `DEFERRED`: a client wrote meanwhile; the run wrote nothing, and the database is retried
//!     when it is next free;
//!   * `DIFFERS`: the closing would change. The month stays «потребує перезакриття» with the causes
//!     the trial kept (`pri_core_closing_periods.trial`: «зміна програми» (the versions of the
//!     steps) or the accountant's data; `closing.month.list`, `closing.impact.start`, the closing
//!     plan). **The loop never re-closes anything**: a re-closing is a whole month in one write
//!     call, so a writer would wait for the month, not for a step. Months the program changed are
//!     re-closed by the closing plan (`closing.plan.step`, one month per call) or by the re-closing
//!     after an upgrade at server start (`crate::upgrade`);
//!   * `NOTHING`: on to the next organization.
//!
//! An organization whose closing plan is running (`closing.plan.step`: the journal
//! `closing.plan.<org>` in `sys_core_base_meta`) is left alone, because the plan reopens and closes
//! its months itself. The journal is read on the call's write connection, so no plan step can come
//! between that read and the trial, and no separate lock is needed.
//!
//! A writer waits at most for one closing step in progress (`engine::closing::trial`); how long a
//! step takes is measured on the stand. The same holds for a trial run the user is waiting for (a
//! preview, a check, a dry run): the pass is background work
//! (`engine::platform::writers::Rank::Background`), and its run gives way to them too.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use engine::closing::usecases::{TrialDid, TrialStep};
use engine::kernel::Id;
use engine::{App, Error};
use serde_json::{Value, json};

use crate::AppState;
use crate::jobs::{JobEnv, JobKind, Live, Progress, ServiceJob};
use crate::upgrade::UpgradeState;

/// When the loop calls the trial.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TrialConfig {
    /// How long a database must go without a client write before a call (the accountant may be
    /// entering documents one after another, so the trial waits for a pause).
    pub idle: Duration,
    /// How often the open databases are checked.
    pub tick: Duration,
    /// The pause between two calls on one database.
    pub pause: Duration,
}

impl Default for TrialConfig {
    fn default() -> TrialConfig {
        TrialConfig {
            idle: Duration::from_secs(10),
            tick: Duration::from_secs(1),
            pause: Duration::from_millis(500),
        }
    }
}

/// The loop of a server ([`start`]): stopped with [`TrialLoop::stop`] or the shutdown of the pool.
#[derive(Clone, Default)]
pub struct TrialLoop {
    inner: Arc<Inner>,
}

#[derive(Default)]
struct Inner {
    stop: AtomicBool,
    /// A call `closing.trial.step` is under way.
    trying: AtomicBool,
    kept: AtomicU64,
    deferred: AtomicU64,
    differs: AtomicU64,
    /// Whether the loop's job has ended (stopped, or the server is gone).
    ended: AtomicBool,
    /// The client write count at which each database was last checked.
    checked: std::sync::Mutex<HashMap<String, u64>>,
}

/// What the loop did since its start ([`TrialLoop::stats`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TrialStats {
    /// Whether a trial call is in progress.
    pub trying: bool,
    /// Months found current again (`KEPT`).
    pub kept: u64,
    /// Trials that gave way to a write of a client (`DEFERRED`).
    pub deferred: u64,
    /// Months whose closing would change (`DIFFERS`).
    pub differs: u64,
}

impl TrialLoop {
    /// Asks the loop to stop; it ends after the current call.
    pub fn stop(&self) {
        self.inner.stop.store(true, Ordering::SeqCst);
    }

    fn stopped(&self) -> bool {
        self.inner.stop.load(Ordering::SeqCst)
    }

    fn checked(&self) -> std::sync::MutexGuard<'_, HashMap<String, u64>> {
        // Whole statements under the lock: a poisoned map is whole.
        self.inner.checked.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Waits for the loop to end after [`Self::stop`], including the pass in progress; `false`
    /// after `timeout`.
    pub fn wait_ended(&self, timeout: Duration) -> bool {
        let deadline = std::time::Instant::now() + timeout;
        while !self.inner.ended.load(Ordering::SeqCst) {
            if std::time::Instant::now() >= deadline {
                return false;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        true
    }

    /// What the loop did since its start.
    pub fn stats(&self) -> TrialStats {
        let i = &self.inner;
        TrialStats {
            trying: i.trying.load(Ordering::SeqCst),
            kept: i.kept.load(Ordering::SeqCst),
            deferred: i.deferred.load(Ordering::SeqCst),
            differs: i.differs.load(Ordering::SeqCst),
        }
    }
}

/// Marks a trial call as in progress until dropped.
struct Trying<'a>(&'a AtomicBool);

impl<'a> Trying<'a> {
    fn begin(flag: &'a AtomicBool) -> Trying<'a> {
        flag.store(true, Ordering::SeqCst);
        Trying(flag)
    }
}

impl Drop for Trying<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

/// What one pass over a database did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pass {
    /// Every organization was tried: nothing stale remains that the program could judge.
    Done,
    /// A client wrote meanwhile (`DEFERRED`, or the database stopped being free between calls): try
    /// again when it is next free.
    Interrupted,
}

/// Starts the loop as a job of the process queue; the handle stops it ([`TrialLoop::stop`]) and
/// reports what it did.
pub fn start(state: &AppState, config: TrialConfig) -> TrialLoop {
    let handle = TrialLoop::default();
    let queued = state.services().jobs.submit(TrialJob {
        server: state.job_server(),
        looping: handle.clone(),
        config,
    });
    if !queued {
        handle.inner.ended.store(true, Ordering::SeqCst);
    }
    handle
}

/// The loop's job, which is light: each slice, [`TrialConfig::tick`] apart, it looks over the open
/// databases and queues a pass for each one that is free and was written to since its last check
/// ([`TrialPass`] is a heavy job, a dry closing, with a permit of heavy work and its own heavy
/// worker).
struct TrialJob {
    server: crate::jobs::Server,
    looping: TrialLoop,
    config: TrialConfig,
}

impl ServiceJob for TrialJob {
    fn kind(&self) -> JobKind {
        JobKind::TrialReclose
    }
    fn base(&self) -> Option<String> {
        None
    }
    fn run(&mut self, env: &JobEnv<'_>) -> Progress {
        let live = self.server.live();
        let Some(live) = live.filter(|_| !self.looping.stopped() && !env.stopping()) else {
            self.looping.inner.ended.store(true, Ordering::SeqCst);
            return Progress::Done;
        };
        round(&live, &self.server, &self.looping, self.config);
        Progress::Again(self.config.tick)
    }
}

/// One look over the open databases: queues the pass of each database that is due (only once: a
/// database's pass waits in the queue at most once).
fn round(state: &Live, server: &crate::jobs::Server, looping: &TrialLoop, config: TrialConfig) {
    let services = state.services();
    let open = services.pool.open_bases();
    let due: Vec<(String, u64)> = {
        let mut checked = looping.checked();
        checked.retain(|id, _| open.contains(id));
        open.into_iter()
            .filter_map(|id| {
                let activity = services.pool.write_activity(&id)?;
                (checked.get(&id) != Some(&activity.writes)).then_some((id, activity.writes))
            })
            .collect()
    };
    for (id, writes) in due {
        if looping.stopped() {
            return;
        }
        if !free(state, &id, config) {
            continue;
        }
        services.jobs.submit(TrialPass {
            server: server.clone(),
            looping: looping.clone(),
            config,
            id,
            writes,
        });
    }
}

/// The trial of one database's stale closed months ([`pass`]), a heavy job.
struct TrialPass {
    server: crate::jobs::Server,
    looping: TrialLoop,
    config: TrialConfig,
    id: String,
    /// The client write count at which the pass checks the database.
    writes: u64,
}

impl ServiceJob for TrialPass {
    fn kind(&self) -> JobKind {
        JobKind::TrialPass
    }
    fn base(&self) -> Option<String> {
        Some(self.id.clone())
    }
    fn needs(&self) -> crate::jobs::Needs {
        crate::jobs::Needs {
            heavy: true,
            disk: None,
        }
    }
    fn run(&mut self, env: &JobEnv<'_>) -> Progress {
        let Some(live) = self.server.live() else {
            return Progress::Done;
        };
        // The database may have stopped being free while the pass waited in the queue.
        if self.looping.stopped() || env.stopping() || !free(&live, &self.id, self.config) {
            return Progress::Done;
        }
        let checked = match pass(&live, &self.id, self.config, &self.looping) {
            Ok(Pass::Done) => true,
            Ok(Pass::Interrupted) => false,
            Err(e) => {
                // Not tried again until a client writes: the error would repeat.
                tracing::warn!(base = %self.id, "пробне перезакриття не виконано: {e}");
                true
            }
        };
        if checked {
            self.looping.checked().insert(self.id.clone(), self.writes);
        }
        Progress::Done
    }
}

/// Whether database `id` is free for a trial now: it is open, nobody holds or waits for its write
/// connection, no client has written for [`TrialConfig::idle`], and server start is not upgrading
/// it or re-closing its months.
pub fn free(state: &Live, id: &str, config: TrialConfig) -> bool {
    let services = state.services();
    let Some(a) = services.pool.write_activity(id) else {
        return false;
    };
    let upgrading = services.upgrades.of(id).is_some_and(|b| {
        matches!(
            b.state,
            UpgradeState::Waiting | UpgradeState::Upgrading | UpgradeState::Reclosing
        )
    });
    !a.busy && !upgrading && a.since_last.is_none_or(|t| t >= config.idle)
}

/// The key prefix in `sys_core_base_meta` under which the run of an organization's closing plan is
/// kept (`closing.plan.step`: `closing::plan::KEY_PREFIX`).
const PLAN_KEY_PREFIX: &str = "closing.plan.";

/// Whether a closing plan of `org` is running (or stopped halfway): its months then belong to the
/// plan, and the loop leaves the organization alone. Read on the write connection, so no plan step
/// comes between this check and the call.
fn plan_runs(conn: &rusqlite::Connection, org: &Id) -> Result<bool, Error> {
    Ok(conn
        .prepare_cached("SELECT EXISTS (SELECT 1 FROM sys_core_base_meta WHERE key = ?1)")?
        .query_row([format!("{PLAN_KEY_PREFIX}{org}")], |r| r.get(0))?)
}

/// What one call of the loop came to ([`call`]).
enum Called {
    /// The method's response.
    Answer(Value),
    /// A closing plan of the organization runs ([`plan_runs`]): its months are the plan's.
    Plan,
    /// A client write ended while the call waited in the pool queue, so the database has no longer
    /// been free for [`TrialConfig::idle`]; nothing was called.
    NotIdle,
}

/// One call on database `id` for organization `org` as «Система» on its write connection, through
/// the pool queue. [`free`] is checked before the call joins the queue. If a client takes the write
/// connection meanwhile, the call waits behind it, and the pause after that write is checked again
/// once the call holds the connection (the end of a client write is counted before its connection
/// is given back, [`crate::pool::Lease`]).
fn call(
    state: &Live,
    id: &str,
    org: &Id,
    config: TrialConfig,
    method: &str,
    params: Value,
) -> Result<Called, Error> {
    let app: &App = state.app();
    let services = state.services();
    services.with_base_background(app, id, |conn| {
        let idle = services
            .pool
            .write_activity(id)
            .is_some_and(|a| a.since_last.is_none_or(|t| t >= config.idle));
        if !idle {
            return Ok(Called::NotIdle);
        }
        if plan_runs(conn, org)? {
            return Ok(Called::Plan);
        }
        Ok(Called::Answer(
            app.call_as(conn, engine::Actor::system(), method, params)?
                .0,
        ))
    })
}

/// Tries the stale closed months of every organization in database `id` (see the module doc) while
/// the database stays free, as background work (`engine::platform::writers::in_background`): its
/// trial runs give way to user trial runs too, not only to writes, and its waiting for the write
/// connection makes nobody else give way.
pub fn pass(
    state: &Live,
    id: &str,
    config: TrialConfig,
    looping: &TrialLoop,
) -> Result<Pass, Error> {
    engine::platform::writers::in_background(|| pass_in(state, id, config, looping))
}

/// [`pass`] on the thread of the background.
fn pass_in(
    state: &Live,
    id: &str,
    config: TrialConfig,
    looping: &TrialLoop,
) -> Result<Pass, Error> {
    let counts = &looping.inner;
    let app = state.app();
    let orgs = state.services().with_base_background(app, id, |conn| {
        engine::closing::after_update::organizations(&engine::ReadCtx::new(app, conn))
    })?;
    let mut first = true;
    for org in orgs {
        loop {
            if !first {
                std::thread::sleep(config.pause);
            }
            first = false;
            if looping.stopped() || !free(state, id, config) {
                return Ok(Pass::Interrupted);
            }
            let answer = {
                let _trying = Trying::begin(&counts.trying);
                call(
                    state,
                    id,
                    &org,
                    config,
                    "closing.trial.step",
                    json!({ "org": org }),
                )
            };
            let step: TrialStep = match answer {
                Ok(Called::Answer(v)) => serde_json::from_value(v)?,
                // A closing plan of the organization runs: its months are the plan's.
                Ok(Called::Plan) => break,
                Ok(Called::NotIdle) => return Ok(Pass::Interrupted),
                // The run gave way to a client that came to write (`engine::platform::trial`):
                // nothing is written, and the month is retried when the database is free.
                Err(Error::Busy {
                    kind: engine::error::BusyKind::GaveWay,
                    ..
                }) => {
                    counts.deferred.fetch_add(1, Ordering::SeqCst);
                    return Ok(Pass::Interrupted);
                }
                // The database queue did not let the call in on time: a client is writing.
                Err(Error::Busy { .. }) => return Ok(Pass::Interrupted),
                Err(e) => return Err(e),
            };
            match step.did {
                TrialDid::Nothing => break,
                TrialDid::Kept => {
                    counts.kept.fetch_add(1, Ordering::SeqCst);
                    tracing::info!(
                        base = id,
                        org = %org,
                        period = ?step.period,
                        "пробне перезакриття: зміни не впливають на закриття"
                    );
                }
                TrialDid::Differs => {
                    // The trial kept the causes with the month; nothing is re-closed here.
                    counts.differs.fetch_add(1, Ordering::SeqCst);
                    tracing::info!(
                        base = id,
                        org = %org,
                        period = ?step.period,
                        program = step.program,
                        "пробне перезакриття: закриття зміниться, місяць лишено «потребує перезакриття» з причиною"
                    );
                    break;
                }
            }
            if !step.more {
                break;
            }
        }
    }
    Ok(Pass::Done)
}
