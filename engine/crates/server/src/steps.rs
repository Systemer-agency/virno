//! Runs the steps of the databases' long writes (`engine::platform::steps`) on the server queue
//! (`crate::jobs`). There is a single task abstraction: its truth is `sys_core_jobs` in the
//! database, and the queue job [`StepsRun`] drives it.
//!
//! The call of a job method commits the start of the task under the lease of its message and
//! answers with its ticket. The dispatcher gives the lease back and then
//! ([`crate::rpc::Handled::complete_jobs`]) queues the steps of the database and waits for the task
//! to end ([`wait`]). The response to the call is the result, while every step takes the writer for
//! itself and gives it back, so other users of the database work between the steps.
//!
//! **One queue job per database** (the queue keeps one job of a kind per database): it steps the
//! database's oldest running task as the user who started it, one step per slice, with a permit of
//! heavy work; a database found busy is retried after a pause. When the server stops, the task
//! stays `RUNNING` in its database and continues once the database's steps are queued again (by the
//! next task started there, or by [`resume`] when the database is opened after a server start).

use std::collections::HashMap;
use std::sync::mpsc::{Sender, channel};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::Duration;

use engine::platform::steps;
use engine::platform::storage::tables::JobState;
use engine::{Actor, App, Error};
use serde_json::Value;

use crate::catalog::{self, Catalog};
use crate::jobs::{JobEnv, JobKind, Needs, Progress, Server, ServiceJob};

/// How long a job method call waits for its task to end; after that it answers with the state of
/// the task (`job.get`), and the task continues.
pub const WAIT: Duration = Duration::from_secs(30 * 60);

/// The number of consecutive `job.step` errors (not counting a busy database) after which a
/// database's steps give up until the next start: a task that cannot even be read must not spin the
/// queue.
const ERRORS_IN_A_ROW: u32 = 3;

type Waiter = Sender<Result<Value, Error>>;

/// Callers waiting for a task to end, by database and task.
type Waiters = HashMap<(String, engine::kernel::Id), Vec<Waiter>>;

fn waiters() -> MutexGuard<'static, Waiters> {
    static WAITERS: OnceLock<Mutex<Waiters>> = OnceLock::new();
    WAITERS
        .get_or_init(Mutex::default)
        .lock()
        // saturate: a waiter that panicked left the list unchanged, so it is still usable
        .unwrap_or_else(|p| p.into_inner())
}

/// Tells those waiting for task `job` of database `base` how it ended.
fn notify(base: &str, job: &engine::kernel::Id, outcome: &Result<Value, Error>) {
    let Some(list) = waiters().remove(&(base.to_string(), *job)) else {
        return;
    };
    for w in list {
        // A caller that stopped waiting is gone, so there is nobody to tell.
        if w.send(outcome.clone()).is_err() {
            tracing::debug!(base, %job, "the caller of a task stopped waiting for its end");
        }
    }
}

/// Queues the steps of database `base` (a second request while they are queued is the same job).
pub fn resume(server: &Server, base: &str) {
    if let Some(live) = server.live() {
        live.services().jobs.submit(StepsRun {
            server: server.clone(),
            base: base.to_string(),
            errors: 0,
        });
    }
}

/// Queues the steps of database `base` and waits for task `job` to end (see the module docs).
/// Returns its result, an error with the reason (1006) if it was stopped or cancelled, or, after
/// [`WAIT`], its state.
pub fn wait(
    server: &Server,
    app: &App,
    base: &str,
    job: engine::kernel::Id,
) -> Result<Value, Error> {
    match wait_for(server, base, job, WAIT) {
        Some(outcome) => outcome,
        None => {
            let Some(live) = server.live() else {
                return Err(Error::internal("сервер зупиняється"));
            };
            live.services().with_base_read(app, base, |conn| {
                let view = engine::ReadCtx::new(app, conn)
                    .job_view(&job)?
                    .ok_or_else(|| {
                        Error::not_found("job", job, format!("Задачу {job} не знайдено"))
                    })?;
                Ok(serde_json::to_value(view)?)
            })
        }
    }
}

/// Queues the parts of computation `job` of database `base` (`<name>.start`) and answers with the
/// current state of the task (`job.get`). The caller follows its progress and takes the result from
/// it, while the parts run on the queue (each part is a trial run of computation rank,
/// [`StepsRun`]).
pub fn started(
    server: &Server,
    app: &App,
    base: &str,
    job: engine::kernel::Id,
) -> Result<Value, Error> {
    queue(server, base, job);
    let Some(live) = server.live() else {
        return Err(Error::internal("сервер зупиняється"));
    };
    live.services().with_base_read(app, base, |conn| {
        let view = engine::ReadCtx::new(app, conn)
            .job_view(&job)?
            .ok_or_else(|| Error::not_found("job", job, format!("Задачу {job} не знайдено")))?;
        Ok(serde_json::to_value(view)?)
    })
}

/// Queues the steps of database `base` and waits at most `limit` for task `job` to end: returns its
/// outcome ([`wait`]), or `None` if it is still running (its steps continue on the queue).
pub fn wait_for(
    server: &Server,
    base: &str,
    job: engine::kernel::Id,
    limit: Duration,
) -> Option<Result<Value, Error>> {
    let (tx, rx) = channel();
    waiters()
        .entry((base.to_string(), job))
        .or_default()
        .push(tx);
    queue(server, base, job);
    // saturate: not ended within the limit: the caller answers the ticket
    rx.recv_timeout(limit).ok()
}

/// Queues the steps of database `base` for the started task `job`, writing the hint before its
/// first step, so a server stop right after the start does not lose the task of a database nobody
/// opens afterwards.
fn queue(server: &Server, base: &str, job: engine::kernel::Id) {
    hint(server, base, |c| {
        catalog::jobs::note(c, base, &job.to_string(), true)
    });
    resume(server, base);
}

/// Writes the catalog hint (`sys_server_jobs`). A failure only means a task is resumed later, so it
/// is just a warning.
fn hint(server: &Server, base: &str, write: impl FnOnce(&Catalog) -> Result<(), Error>) {
    let written = server
        .live()
        .ok_or_else(|| Error::internal("сервер зупиняється"))
        .and_then(|live| live.services().bases().and_then(|dir| write(dir.catalog())));
    if let Err(e) = written {
        tracing::warn!(base, "підказку про задачі бази в каталозі не записано: {e}");
    }
}

/// At queue start, queues the steps of the databases that the catalog hints have running tasks:
/// each continues from where its database says, or, if none is running, loses its hint.
pub fn resume_hinted(server: &Server) {
    let hinted = server
        .live()
        .ok_or_else(|| Error::internal("сервер зупиняється"))
        .and_then(|live| {
            live.services()
                .bases()
                .and_then(|dir| catalog::jobs::bases(dir.catalog()))
        });
    match hinted {
        Ok(bases) => {
            for base in bases {
                resume(server, &base);
            }
        }
        Err(e) => tracing::warn!("підказки про задачі баз не прочитано: {e}"),
    }
}

/// The steps of one database's tasks on the queue (see the module docs).
struct StepsRun {
    server: Server,
    base: String,
    errors: u32,
}

/// The database's next task to step and the user who started it: the oldest running long write,
/// else the oldest running computation, so a period check never keeps a year's closing waiting for
/// all its months. `true` means it is a computation.
fn next_task(
    app: &App,
    conn: &mut rusqlite::Connection,
) -> Result<Option<(engine::kernel::Id, Actor, bool)>, Error> {
    let running = steps::with_state(conn, JobState::Running)?;
    let computes = |row: &steps::Row| app.computes(&row.method);
    let Some(row) = running
        .iter()
        .find(|r| !computes(r))
        .or_else(|| running.first())
    else {
        return Ok(None);
    };
    let computation = computes(row);
    let system = Actor::system();
    let actor = if row.started_by == system.user_id {
        system.clone()
    } else {
        let name = engine::ReadCtx::new(app, conn).user_name(Some(&row.started_by))?;
        Actor::user(row.started_by, name)
    };
    Ok(Some((row.id, actor, computation)))
}

/// A task that ended and what its callers get.
type Ended = (engine::kernel::Id, Result<Value, Error>);

/// The awaited tasks of database `base` that no longer run although no queue step ended them
/// (cancelled by `job.cancel`, or ended when a newer build started a task), with their outcomes, so
/// their callers are told immediately rather than after [`WAIT`].
fn settled(app: &App, conn: &mut rusqlite::Connection, base: &str) -> Result<Vec<Ended>, Error> {
    let waited: Vec<engine::kernel::Id> = waiters()
        .keys()
        .filter(|(b, _)| b == base)
        .map(|(_, job)| *job)
        .collect();
    let read = engine::ReadCtx::new(app, conn);
    let mut ended = Vec::new();
    for job in waited {
        let outcome = match read.job_view(&job)? {
            Some(view) => outcome_of(&serde_json::to_value(view)?),
            None => Some(Err(Error::not_found(
                "job",
                job,
                format!("Задачу {job} не знайдено"),
            ))),
        };
        if let Some(outcome) = outcome {
            ended.push((job, outcome));
        }
    }
    Ok(ended)
}

/// A task's outcome as its caller receives it; `None` if it is still running.
fn outcome_of(view: &Value) -> Option<Result<Value, Error>> {
    match view.get("state").and_then(Value::as_str) {
        Some(s) if s == JobState::Running.code() => None,
        Some(s) if s == JobState::Done.code() => {
            // saturate: a job with empty output answers null
            Some(Ok(view.get("result").cloned().unwrap_or(Value::Null)))
        }
        _ => Some(Err(Error::business(
            view.get("reason")
                .and_then(Value::as_str)
                // saturate: a stop is always written with its reason; the text is for a row of an older build
                .unwrap_or("Задачу не завершено")
                .to_string(),
        ))),
    }
}

impl ServiceJob for StepsRun {
    fn kind(&self) -> JobKind {
        JobKind::Steps
    }

    fn base(&self) -> Option<String> {
        Some(self.base.clone())
    }

    fn needs(&self) -> Needs {
        Needs {
            heavy: true,
            disk: None,
        }
    }

    fn run(&mut self, env: &JobEnv<'_>) -> Progress {
        let Some(live) = self.server.live() else {
            return Progress::Done;
        };
        if env.stopping() {
            // The task stays running in its database and continues after the next start.
            return Progress::Done;
        }
        let app = live.app();
        let sv = live.services();
        let task = sv.with_base_background(app, &self.base, |conn| {
            Ok((settled(app, conn, &self.base)?, next_task(app, conn)?))
        });
        let task = task.map(|(ended, next)| {
            for (job, outcome) in ended {
                notify(&self.base, &job, &outcome);
            }
            next
        });
        let (job, actor, computation) = match task {
            Ok(Some(t)) => t,
            Ok(None) => {
                // The database has no running task, so it keeps no hint (queue start would resume
                // it for nothing).
                hint(&self.server, &self.base, |c| {
                    catalog::jobs::forget(c, &self.base)
                });
                return Progress::Done;
            }
            Err(Error::Busy { .. }) => return Progress::Again(steps::BUSY_PAUSE),
            Err(e) => {
                tracing::warn!(base = %self.base, "задачі бази не прочитано: {e}");
                return Progress::Done;
            }
        };
        // A part of a computation waits for the writer at computation rank: writes and previews the
        // user is waiting for go first, and a running part gives way to them.
        let step = || {
            sv.with_base_background(app, &self.base, |conn| {
                Ok(steps::drive_step(app, conn, &actor, &job)?.0)
            })
        };
        let stepped = if computation {
            crate::pool::with_write_rank(engine::platform::writers::Rank::Computation, step)
        } else {
            step()
        };
        match stepped {
            Ok(view) => {
                self.errors = 0;
                // After the step commits, the catalog hint follows the database.
                let running = outcome_of(&view).is_none();
                hint(&self.server, &self.base, |c| {
                    catalog::jobs::note(c, &self.base, &job.to_string(), running)
                });
                if let Some(outcome) = outcome_of(&view) {
                    notify(&self.base, &job, &outcome);
                }
                Progress::Again(Duration::ZERO)
            }
            Err(Error::Busy { .. }) => Progress::Again(steps::BUSY_PAUSE),
            Err(e) => {
                self.errors += 1;
                tracing::warn!(base = %self.base, job = %job, "крок задачі не виконано: {e}");
                if self.errors >= ERRORS_IN_A_ROW {
                    notify(&self.base, &job, &Err(e));
                    return Progress::Done;
                }
                Progress::Again(steps::BUSY_PAUSE)
            }
        }
    }
}
