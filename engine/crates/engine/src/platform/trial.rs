//! The trial executor: the single way to run the engine's writing code, show what it would do and
//! keep nothing.
//!
//! **What runs on it.** (а) A [`crate::usecase::Trial`], «подивитися наперед»: the preview of
//! closing a month and of payroll, the impact of a change on closed months, an import preview,
//! checks that rebuild what they check. (в) The dry run of a command (`dryRun: true`,
//! `Command::DRY_RUN`), running the command's own code. Class (б), a probe inside a write
//! (`WriteCtx::probe`), is part of that write and is not a trial run. The same holds for a trial
//! called from write code (`WriteCtx::call_handler`: seeding a demo database takes the rows of
//! `payroll.preview`): its bridge runs it in a probe that does not give way, because a waiting
//! writer stops a trial run, never a write.
//!
//! **Where.** On the database writer, in the call's transaction, always rolled back (the dispatcher
//! answers a dry run with `CallTx::rollback_with`; a trial runs inside a probe). So a trial meets
//! the schema, triggers, `UNIQUE`, `CHECK` and foreign keys of the real write, and by construction
//! it fails exactly where the write would: there is no second executor, no overlay and no second
//! form of the constraints.
//!
//! **It gives way** to a waiter of a higher rank (`writers::Rank`), never to one of its own rank. A
//! preview the user is waiting for (`INTERACTIVE`, a dry run) gives way to a write that keeps
//! something; a computation (`COMPUTATION`) gives way to a write and to a preview, so a preview
//! never waits for a whole computation; a background trial (the server's trial re-closing,
//! `writers::in_background`) gives way to all of them. Two trials of one rank never stop each other
//! (if they gave way to each other, a writer would wait behind their last attempts and a
//! computation would answer 1009). A running trial checks whether such a waiter is waiting for the
//! database ([`crate::platform::writers::look`]: the server's queue for the write permit, a
//! `BEGIN IMMEDIATE` of another connection) when it starts, every [`LOOK_OPS`] instructions of
//! SQLite (a progress watcher on the connection, `store::profile::watch_progress`) and between the
//! steps of a closing ([`yield_point`]). When one is waiting, the trial stops: the statement under
//! way is interrupted (an interrupted write rolls back the whole transaction, but nothing of a
//! trial is kept anyway), every later statement is interrupted at its first check, and the call
//! ends with 1009 `GAVE_WAY`, regardless of what its code did with the interrupt ([`run`]). A
//! writer waits for at most one check of one run (`writers::most_looks_waited`,
//! `writers::most_runs_waited`), ≈ 1 ms in a debug build on x86, not for the whole trial; behind
//! the [`last_attempt`] of a preview, it waits for that one run.
//!
//! **Who repeats it.** Whoever can repeat the call:
//!
//! * the server repeats a message that consists only of trial runs (nothing of it is kept) up to
//!   [`GIVE_WAY_TIMES`] times, each time behind the writers that were waiting, since a database's
//!   write permit queue is FIFO ([`giving_way`] tells the server whether a trial gave way). Then it
//!   runs it once more as the [`last_attempt`]: the trial no longer gives way unless it has held
//!   the writer longer than [`last_limit`] while somebody waits; then it answers 1009 `GAVE_WAY`
//!   with `retryAfterMs`, and the client repeats the call. A computation has no last attempt: it is
//!   repeated beyond those times until its patience ([`computation_patience`]) has passed since it
//!   first gave way, then it answers 1009 `GAVE_WAY`. A message that also keeps something is
//!   not repeated: its trial answers 1009;
//! * the server's trial re-closing loop tries the month again when the database is free
//!   (`closing.trial.step` answers «відкладено»);
//! * an in-process call (a test, a command line) gives way the same way: its caller gets 1009.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

use rusqlite::Connection;

use crate::error::{BusyKind, Error, Result};
use crate::platform::writers::{self, Rank};

/// The instructions of the SQLite VM between two checks a trial makes for waiting writers: ≈ 1,3 ms
/// in a debug build on x86 (1,9 million instructions of `closing.month.preview` on
/// `demo_production` take ≈ 0,25 s), ≈ 3 ms on the Raspberry Pi of the stand. A check locks a map
/// and reads a count (`writers::look`).
pub const LOOK_OPS: u64 = 10_000;

/// How many times the server repeats a message of trial runs that gave way before it runs it as the
/// [`last_attempt`] (K = 3). A computation is repeated at least this many times, and further while
/// its patience lasts ([`computation_patience`]).
pub const GIVE_WAY_TIMES: usize = 3;

/// The pause before a repeat of a computation beyond [`GIVE_WAY_TIMES`]: a writer that waits on
/// another connection (not in the queue of the server, which orders the repeats itself) gets the
/// database in it, and the repeats do not spin while it waits.
pub const REPEAT_PAUSE: Duration = Duration::from_millis(50);

/// How long the [`last_attempt`] of a trial may hold the database writer while somebody waits, on
/// the x86 machine of the budgets (2 s, 4,4 s on the Pi).
pub const LAST_LIMIT: Duration = Duration::from_secs(2);

/// [`LAST_LIMIT`] on this machine (`OBLIK_HOLD_SLOWER`: ×2,2 on the Raspberry Pi of the stand).
pub fn last_limit() -> Duration {
    LAST_LIMIT.mul_f64(crate::platform::steps::holds::slower())
}

/// How long a computation (`TrialClass::Computation`) keeps giving way to writes and users'
/// previews before it answers 1009 `GAVE_WAY`, on the x86 machine of the budgets: in the queue for
/// a database's write permit it hands the permit back (`server::pool`), and stopped under way it
/// runs again (`server::TrialAgain`). The lease of each repeat counts its own time in the queue, so
/// the answer may come later than one patience. It is longer than the patience of a preview
/// ([`LAST_LIMIT`]): nobody waits for a computation to finish immediately (the screen shows its
/// progress, and the client waits 5 min for `closing.impact.start`), and a short burst of
/// colleagues' writes (a document saved and posted, a few steps of a long write) must not give the
/// accountant 1009. It is also well below the queue limit (50 s on x86, 22 s ×2,2 on the Pi), so a
/// database that stays busy for a long time answers `GAVE_WAY` with `retryAfterMs`, not `BUSY` at
/// the limit. Handing the permit back costs the writes nothing: the computation holds nothing
/// meanwhile.
pub const COMPUTATION_PATIENCE: Duration = Duration::from_secs(10);

/// [`COMPUTATION_PATIENCE`] on this machine (`OBLIK_HOLD_SLOWER`).
pub fn computation_patience() -> Duration {
    COMPUTATION_PATIENCE.mul_f64(crate::platform::steps::holds::slower())
}

/// How a trial of this thread treats a writer that waits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    /// It stops immediately (the default).
    GiveWay,
    /// It stops only after it held the writer `limit` ([`last_attempt`]).
    Last { limit: Duration },
}

/// A trial under way on this thread.
#[derive(Debug)]
struct Run {
    /// The database file of the run; `None` for an in-memory database, where nobody can wait.
    base: Option<PathBuf>,
    /// It gives way to waiters of a higher rank (`writers::Rank`).
    rank: Rank,
    started: Instant,
    mode: Mode,
    /// Set once it has stopped for a waiting writer: every later check stops it again.
    stopped: Cell<bool>,
    /// Counts the run as under way on its database while it runs (for the runs a writer waited
    /// for).
    _running: Option<writers::Running>,
}

impl Run {
    /// Checks for writers waiting for its database (the module doc): whether the trial stops now.
    fn stops(&self) -> bool {
        if self.stopped.get() {
            return true;
        }
        let waits = if AT_ONCE.with(Cell::get) {
            true
        } else {
            let Some(base) = &self.base else {
                return false;
            };
            writers::look(base, self.rank)
        };
        let stop = match self.mode {
            Mode::GiveWay => waits,
            Mode::Last { limit } => waits && self.started.elapsed() > limit,
        };
        if stop {
            self.stopped.set(true);
            GAVE_WAY.with(|g| g.set(true));
        }
        stop
    }
}

thread_local! {
    static MODE: Cell<Mode> = const { Cell::new(Mode::GiveWay) };
    /// The trial under way on this thread (one: a trial inside a trial is a part of it).
    static RUN: RefCell<Option<Rc<Run>>> = const { RefCell::new(None) };
    /// Whether a trial on this thread gave way since [`giving_way`] began.
    static GAVE_WAY: Cell<bool> = const { Cell::new(false) };
    /// The trials of this thread give way at their first look ([`give_way_at_once`]).
    static AT_ONCE: Cell<bool> = const { Cell::new(false) };
}

/// The run of a trial on this thread until dropped (also when its code panics).
struct Under(Option<store::profile::ProgressWatch>);

impl Drop for Under {
    fn drop(&mut self) {
        self.0.take();
        RUN.with(|r| r.borrow_mut().take());
    }
}

/// Runs `f` as a trial of `rank` ([`writers::Rank::of`] its class; of the background inside
/// `writers::in_background`) on the connection `conn` of its call (the module doc). `f` gives way
/// to a waiter of a higher rank, and then the answer is 1009 `GAVE_WAY`, regardless of what `f`
/// returned. `f` itself keeps nothing: the caller runs it inside a probe or a call that is rolled
/// back. A trial inside a trial is part of the outer one.
pub(crate) fn run<R>(conn: &Connection, rank: Rank, f: impl FnOnce() -> Result<R>) -> Result<R> {
    if RUN.with(|r| r.borrow().is_some()) {
        return f();
    }
    let base = writers::base_file(conn);
    let mode = MODE.with(Cell::get);
    let last = matches!(mode, Mode::Last { .. });
    let run = Rc::new(Run {
        _running: base.as_deref().map(|b| writers::Running::begin(b, last)),
        base,
        rank: writers::rank_here(rank),
        started: Instant::now(),
        mode,
        stopped: Cell::new(false),
    });
    RUN.with(|r| *r.borrow_mut() = Some(Rc::clone(&run)));
    let at_once = AT_ONCE.with(Cell::get);
    let watch = (run.base.is_some() || at_once).then(|| {
        let looking = Rc::clone(&run);
        store::profile::watch_progress(conn, LOOK_OPS, move || looking.stops())
    });
    let under = Under(watch);
    // A writer is already waiting: give way before any work (except in the runner's check, which
    // wants the run interrupted while under way, [`give_way_at_once`]).
    if !at_once && run.stops() {
        drop(under);
        return Err(Error::busy(BusyKind::GaveWay));
    }
    let result = f();
    if at_once {
        // A trial too short for a look of the progress handler looks at its end.
        run.stops();
    }
    drop(under);
    if run.stopped.get() {
        return Err(Error::busy(BusyKind::GaveWay));
    }
    result
}

/// A boundary between steps of a long trial (the steps of a closing, `orchestrator::run_steps`): a
/// trial under way on this thread stops here if a writer is waiting, with 1009 `GAVE_WAY` and
/// nothing interrupted. Does nothing outside a trial.
pub(crate) fn yield_point() -> Result<()> {
    let run = RUN.with(|r| r.borrow().clone());
    match run {
        Some(run) if run.stops() => Err(Error::busy(BusyKind::GaveWay)),
        _ => Ok(()),
    }
}

/// Whether the trial under way on this thread stopped for a writer: an interrupt of SQLite is its
/// 1009 `GAVE_WAY` then (`impl From<rusqlite::Error> for Error`).
pub(crate) fn stopped() -> bool {
    RUN.with(|r| r.borrow().as_ref().is_some_and(|r| r.stopped.get()))
}

/// Runs `f` and tells whether a trial of it gave way to a writer (the server repeats such a message
/// of trial runs only, the module doc).
pub fn giving_way<T>(f: impl FnOnce() -> T) -> (T, bool) {
    let outer = GAVE_WAY.with(|g| g.replace(false));
    let out = f();
    let gave = GAVE_WAY.with(|g| g.replace(outer || g.get()));
    (out, gave)
}

/// Runs `f` with every trial in it giving way at its first check, as if a writer were always
/// waiting for its database: midway if the trial runs long enough for the progress handler to
/// check, otherwise at its end. It is for the tests of the property «пробний прогін = відкат»: a
/// trial that gave way keeps nothing of what it wrote, either in the database or in the memory of
/// the process.
pub fn give_way_at_once<T>(f: impl FnOnce() -> T) -> T {
    #[repr(transparent)]
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            AT_ONCE.with(|a| a.set(self.0));
        }
    }
    let _restore = Restore(AT_ONCE.with(|a| a.replace(true)));
    f()
}

/// Runs `f` as the last attempt of a message of trial runs (the module doc): its trials give way
/// only after they held the writer `limit` while somebody waits.
pub fn last_attempt<T>(limit: Duration, f: impl FnOnce() -> T) -> T {
    #[repr(transparent)]
    struct Restore(Mode);
    impl Drop for Restore {
        fn drop(&mut self) {
            MODE.with(|m| m.set(self.0));
        }
    }
    let _restore = Restore(MODE.with(|m| m.replace(Mode::Last { limit })));
    f()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A trial on an in-memory database never gives way: nobody can wait for it.
    #[test]
    fn a_trial_in_memory_runs_to_its_end() {
        let conn = store::profile::open_in_memory().unwrap();
        let (out, gave) = giving_way(|| {
            run(&conn, Rank::Interactive, || {
                assert!(RUN.with(|r| r.borrow().is_some()));
                assert!(yield_point().is_ok());
                Ok(7)
            })
        });
        assert_eq!(out.unwrap(), 7);
        assert!(!gave);
        // forced: it gives way at its end, so the answer is 1009 `GAVE_WAY` regardless of what it
        // returned
        let (out, gave) =
            giving_way(|| give_way_at_once(|| run(&conn, Rank::Interactive, || Ok(7))));
        assert_eq!(out.unwrap_err().code(), 1009);
        assert!(gave);
        assert!(RUN.with(|r| r.borrow().is_none()));
    }
}
