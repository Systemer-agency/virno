//! The progress of one call's long closing computation, the dry run of a re-closing in
//! `closing.impact.start` (a minute or more on a full database), for a client that asks for it
//! meanwhile (`closing.impactProgress.get`), so the screen shows «Крок 12 з 41: Перевірка зарплати»
//! instead of a spinner.
//!
//! * The client names the run with its own token (a fresh UUID, the call's `progress`). The call
//!   keeps its progress under the token while it runs ([`Watch`]) and drops it when it ends,
//!   however it ends. An unknown token (not started yet or already finished) reads as `None`.
//! * The progress lives in process memory, not in the database: the call holds the write connection
//!   of its database, and the question arrives on a read connection while the call runs. It is not
//!   a result of the computation, only the month and step the run is at.
//! * Only the user who started the run reads its progress ([`of`] with the asking user): a token of
//!   another user, of this database or of another database on the server, reads as `None`, like an
//!   unknown one.
//! * A step reports itself through [`step`] from the orchestrator's run of the steps; a run without
//!   a watch (a closing, its preview) reports nowhere.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use crate::prelude::*;

/// Where a run is now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "ClosingProgress")]
pub struct Progress {
    /// The month being re-closed.
    pub period: Option<Period>,
    /// Its place among the months of the run (from 1) and how many there are.
    pub month: usize,
    pub months: usize,
    /// The steps of the month done so far and their total.
    pub done: usize,
    pub steps: usize,
    /// The label of the step running now.
    pub label: Option<String>,
}

/// The token a client uses to name its run (a fresh UUID, the call's `progress`): not a database
/// object but a key in process memory, never to be swapped with the user's id.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(transparent)]
#[repr(transparent)]
pub struct Token(pub Id);

/// The runs being watched: token → the user who started the run and its current position.
static RUNS: Mutex<Option<HashMap<Token, (Id, Progress)>>> = Mutex::new(None);

fn with_runs<R>(f: impl FnOnce(&mut HashMap<Token, (Id, Progress)>) -> R) -> R {
    // A panic while the lock was held leaves a map of plain values, so it is used as it is.
    let mut runs = RUNS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    f(runs.get_or_insert_with(HashMap::new))
}

thread_local! {
    /// The token of the run watched on this thread (the call runs on one thread).
    static CURRENT: RefCell<Option<Token>> = const { RefCell::new(None) };
}

/// The progress of the run named `token` for `user`; `None` if there is no such run now or it
/// belongs to another user.
pub fn of(token: Token, user: &Id) -> Option<Progress> {
    with_runs(|runs| {
        runs.get(&token)
            .filter(|(owner, _)| owner == user)
            .map(|(_, p)| p.clone())
    })
}

/// A run watched under a token: its progress is kept while the watch lives, on the thread that
/// made it; dropping the watch forgets it.
pub struct Watch {
    token: Option<Token>,
    outer: Option<Token>,
}

impl Watch {
    /// Watches the run of this call by `user` under `token` (`None`: nobody is asking, so nothing
    /// is kept); the run's months are not known yet ([`Watch::months`]).
    pub fn start(token: Option<Token>, user: Id) -> Watch {
        let outer = CURRENT.with(|c| c.replace(token));
        if let Some(t) = token {
            with_runs(|runs| {
                runs.insert(
                    t,
                    (
                        user,
                        Progress {
                            period: None,
                            month: 0,
                            months: 0,
                            done: 0,
                            steps: 0,
                            label: None,
                        },
                    ),
                )
            });
        }
        Watch { token, outer }
    }

    /// The run has `months` months.
    pub fn months(&self, months: usize) {
        if let Some(t) = self.token {
            with_runs(|runs| {
                if let Some((_, p)) = runs.get_mut(&t) {
                    p.months = months;
                }
            });
        }
    }

    /// The run starts the month `period`, number `month` (from 1).
    pub fn month(&self, period: Period, month: usize) {
        if let Some(t) = self.token {
            with_runs(|runs| {
                if let Some((_, p)) = runs.get_mut(&t) {
                    p.period = Some(period);
                    p.month = month;
                    p.done = 0;
                    p.steps = 0;
                    p.label = None;
                }
            });
        }
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        if let Some(t) = self.token {
            with_runs(|runs| runs.remove(&t));
        }
        let outer = self.outer.take();
        CURRENT.with(|c| *c.borrow_mut() = outer);
    }
}

/// Reports that the run of a month's steps on this thread is at step `done` of `steps` (counting
/// from 0), with step `label` running now (`None`: all done). Does nothing if the run is not
/// watched.
pub(crate) fn step(done: usize, steps: usize, label: Option<&str>) {
    let Some(t) = CURRENT.with(|c| *c.borrow()) else {
        return;
    };
    with_runs(|runs| {
        if let Some((_, p)) = runs.get_mut(&t) {
            p.done = done;
            p.steps = steps;
            p.label = label.map(str::to_string);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_watched_run_tells_its_month_and_step_and_is_forgotten_when_it_ends() {
        let token = Token(Id::from_u128(0x0123_4567_89ab_cdef));
        let (user, other) = (Id::from_u128(1), Id::from_u128(2));
        assert_eq!(of(token, &user), None);
        // A step of an unwatched run reports nowhere.
        step(1, 3, Some("Нарахування амортизації"));
        assert_eq!(of(token, &user), None);
        {
            let watch = Watch::start(Some(token), user);
            assert_eq!(of(token, &user).map(|p| (p.month, p.months)), Some((0, 0)));
            watch.months(2);
            let period = Period::new(2026, 11).expect("period");
            watch.month(period, 1);
            step(4, 41, Some("Перевірка зарплати"));
            assert_eq!(
                of(token, &user),
                Some(Progress {
                    period: Some(period),
                    month: 1,
                    months: 2,
                    done: 4,
                    steps: 41,
                    label: Some("Перевірка зарплати".to_string()),
                })
            );
            // Another user, of this database or another, does not see the run.
            assert_eq!(of(token, &other), None);
            // Another thread has no run of its own.
            std::thread::spawn(|| step(9, 9, None))
                .join()
                .expect("thread");
            assert_eq!(of(token, &user).map(|p| p.done), Some(4));
        }
        assert_eq!(of(token, &user), None);
        // Without a token nothing is kept, and the steps report nowhere.
        let _quiet = Watch::start(None, user);
        step(1, 2, Some("крок"));
        assert_eq!(of(token, &user), None);
    }
}
