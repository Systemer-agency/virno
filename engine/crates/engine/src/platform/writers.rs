//! The writers waiting for a database's write lock, keyed by its file (a trial re-closing works
//! without a copy of the database and gives way).
//!
//! A trial run (a preview, a check that rebuilds what it checks, the dry run of a command, the
//! trial re-closing of a closed month) runs on the database writer and gives way to a waiter of a
//! higher [`Rank`] ([`crate::platform::trial`]): it checks here ([`look`]) every few thousand
//! instructions of SQLite and between the steps of a closing and, when one is waiting, stops and
//! rolls back its whole transaction. The waiters by rank, highest first:
//!
//! - [`Rank::Write`]: a write that keeps something; every trial run gives way to it;
//! - [`Rank::Interactive`]: a trial run the user is waiting for on screen
//!   (`x-holdsWriter: INTERACTIVE`: a preview, the dry run of a command); a computation and a
//!   background trial give way to it, so a preview never waits for a whole computation;
//! - [`Rank::Computation`]: a trial run that computes (`COMPUTATION`: the impact of a change on
//!   closed months, a check that rebuilds what it checks); a background trial gives way to it;
//! - [`Rank::Background`]: a background trial run (the server's trial re-closing,
//!   [`in_background`]); nobody gives way to it, and it is not counted.
//!
//! Two trials of one rank never stop each other: the waiting one waits for the other to finish
//! (otherwise two previews, or the impact and the check that one screen requests together, would
//! stop each other until one answers 1009).
//!
//! Writers are counted where they wait: in the server's queue for a database's write permit, which
//! serializes the writers before they reach the engine (`server::pool`, [`waiting_as`]), and in an
//! engine call while its `BEGIN IMMEDIATE` waits for the file lock held by another connection to
//! the database (`api::rpc::tx`, [`waiting_on`]).
//!
//! The trials' checks of a database are counted, as are the trial runs ([`Running`]) and, among
//! them, the last attempts (`trial::last_attempt`: a run that gives way only after it has held the
//! writer past its limit). Every writer records how many checks were made, and how many runs and
//! last attempts were under way or began, while it waited. [`most_looks_waited`],
//! [`most_runs_waited`] (excluding last attempts) and [`most_last_attempts_waited`] give the
//! maximum over all writers of the database. A check sees the waiting writer and stops the trial,
//! so a writer waits for at most one check of one run (for the SQLite instructions between two
//! checks, not for the whole trial) and for at most one last attempt (the server lets one run as
//! the last attempt before a writer, `server::pool`). These are counts, not durations, so tests can
//! check the rule with them regardless of the load of the machine.
//!
//! An in-memory database has no file and no waiters, so nothing gives way there.

use std::cell::Cell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, OnceLock};

use rusqlite::Connection;

use crate::usecase::TrialClass;

/// The ranks of those waiting for a database's write lock, by who gives way to whom (the module
/// doc). Ordered from lowest: a waiter stops the trial runs of a lower rank.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Rank {
    /// A background trial run ([`in_background`]): nobody gives way to it.
    Background,
    /// A trial run that computes (`x-holdsWriter: COMPUTATION`).
    Computation,
    /// A trial run the user is waiting for on screen (`x-holdsWriter: INTERACTIVE`, a dry run).
    Interactive,
    /// A write that keeps something.
    Write,
}

impl Rank {
    /// The rank of a trial run of class `class`.
    pub fn of(class: TrialClass) -> Rank {
        match class {
            TrialClass::Interactive => Rank::Interactive,
            TrialClass::Computation => Rank::Computation,
        }
    }
}

/// What is known about a database file's writers.
#[derive(Debug, Default)]
struct Base {
    /// Writers that keep something and are waiting now ([`Rank::Write`]).
    writes: usize,
    /// Trial runs that users are waiting for and that are waiting now ([`Rank::Interactive`]).
    interactive: usize,
    /// The computations waiting now ([`Rank::Computation`]).
    computations: usize,
    /// The trials' checks on the database ([`look`]).
    looks: u64,
    /// Trial runs begun on the database ([`Running`]), and those under way now.
    runs: u64,
    running: u64,
    /// Last attempts begun on the database, and those under way now.
    lasts: u64,
    lasts_running: u64,
    /// The most looks, runs and last attempts one writer waited for.
    most_waited: u64,
    most_runs: u64,
    most_lasts: u64,
}

impl Base {
    /// The current number of waiters of `rank`.
    fn count(&mut self, rank: Rank) -> Option<&mut usize> {
        match rank {
            Rank::Write => Some(&mut self.writes),
            Rank::Interactive => Some(&mut self.interactive),
            Rank::Computation => Some(&mut self.computations),
            Rank::Background => None,
        }
    }

    /// Whether a waiter of a higher rank than `rank` is waiting now.
    fn above(&self, rank: Rank) -> bool {
        match rank {
            Rank::Background => self.writes + self.interactive + self.computations > 0,
            Rank::Computation => self.writes + self.interactive > 0,
            Rank::Interactive => self.writes > 0,
            Rank::Write => false,
        }
    }
}

fn bases() -> MutexGuard<'static, HashMap<PathBuf, Base>> {
    static BASES: OnceLock<Mutex<HashMap<PathBuf, Base>>> = OnceLock::new();
    // A count is changed in one statement under the lock: a poisoned map is still whole.
    BASES
        .get_or_init(Mutex::default)
        .lock()
        .unwrap_or_else(|p| p.into_inner())
}

/// The key of a database file: its canonical path (the server and SQLite may name one file in two
/// ways), or the path itself if the file does not exist.
fn key(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// The database file of a connection: `None` for an in-memory database.
pub fn base_file(conn: &Connection) -> Option<PathBuf> {
    conn.path()
        .filter(|p| !p.is_empty())
        .map(|p| key(Path::new(p)))
}

thread_local! {
    /// Whether the work of this thread is background work ([`in_background`]).
    static BACKGROUND: Cell<bool> = const { Cell::new(false) };
}

/// Runs `f` as background work (the server's trial re-closing): its trial runs have
/// [`Rank::Background`], so they give way to users' trials too, and its waits for the write lock do
/// not count as waiters ([`rank_here`]).
pub fn in_background<T>(f: impl FnOnce() -> T) -> T {
    #[repr(transparent)]
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            BACKGROUND.with(|b| b.set(self.0));
        }
    }
    let _restore = Restore(BACKGROUND.with(|b| b.replace(true)));
    f()
}

/// `rank` on this thread: [`Rank::Background`] inside [`in_background`], `rank` elsewhere.
pub fn rank_here(rank: Rank) -> Rank {
    if BACKGROUND.with(Cell::get) {
        Rank::Background
    } else {
        rank
    }
}

/// A writer waiting for a database's write lock: counted until dropped.
#[derive(Debug)]
#[must_use = "the writer is counted as waiting only while the guard lives"]
pub struct Waiting(Option<Waiter>);

/// The file a writer waits for, its rank, and the database's counts of checks, runs and last
/// attempts when it began to wait.
#[derive(Debug)]
struct Waiter {
    file: PathBuf,
    rank: Rank,
    looks: u64,
    /// The runs begun before it waited, less those still under way: a run under way is one it
    /// waits for. So the last attempts.
    runs: u64,
    lasts: u64,
}

fn begin_waiting(file: PathBuf, rank: Rank) -> Waiting {
    if rank == Rank::Background {
        return Waiting(None);
    }
    let mut bases = bases();
    let base = bases.entry(file.clone()).or_default();
    if let Some(n) = base.count(rank) {
        *n += 1;
    }
    let looks = base.looks;
    let runs = base.runs.saturating_sub(base.running);
    let lasts = base.lasts.saturating_sub(base.lasts_running);
    Waiting(Some(Waiter {
        file,
        rank,
        looks,
        runs,
        lasts,
    }))
}

/// A writer that keeps something begins to wait for the write lock of the database at `path`.
pub fn waiting(path: &Path) -> Waiting {
    waiting_as(path, Rank::Write)
}

/// A waiter of `rank` begins to wait for the write lock of the database at `path` (does nothing for
/// [`Rank::Background`]).
pub fn waiting_as(path: &Path, rank: Rank) -> Waiting {
    begin_waiting(key(path), rank)
}

/// A waiter of `rank` ([`rank_here`]: none in background work) begins to wait for the write lock of
/// the database of `conn` (does nothing for an in-memory database).
pub fn waiting_on(conn: &Connection, rank: Rank) -> Waiting {
    match base_file(conn) {
        Some(file) => begin_waiting(file, rank_here(rank)),
        None => Waiting(None),
    }
}

impl Drop for Waiting {
    fn drop(&mut self) {
        if let Some(w) = self.0.take()
            && let Some(base) = bases().get_mut(&w.file)
        {
            if let Some(n) = base.count(w.rank) {
                *n = n.saturating_sub(1);
            }
            // The guarantee covers writes only; a user's trial waits for however many runs it has
            // to.
            if w.rank == Rank::Write {
                base.most_waited = base.most_waited.max(base.looks.saturating_sub(w.looks));
                let runs = base.runs.saturating_sub(w.runs);
                let lasts = base.lasts.saturating_sub(w.lasts);
                base.most_runs = base.most_runs.max(runs.saturating_sub(lasts));
                base.most_lasts = base.most_lasts.max(lasts);
            }
        }
    }
}

/// Whether a writer that keeps something is waiting for the write lock of the database at `file`
/// ([`base_file`]).
pub fn any_waiting(file: &Path) -> bool {
    bases().get(file).is_some_and(|b| b.writes > 0)
}

/// Whether a waiter of `rank` is waiting for the write lock of the database at `file`
/// ([`base_file`]).
pub fn any_waiting_of(file: &Path, rank: Rank) -> bool {
    bases()
        .get_mut(file)
        .is_some_and(|b| b.count(rank).is_some_and(|n| *n > 0))
}

/// Whether a trial run is under way on the database at `path` ([`Running`]).
pub fn under_way(path: &Path) -> bool {
    bases().get(&key(path)).is_some_and(|b| b.running > 0)
}

/// A trial run of `rank` checks whether a waiter of a higher rank is waiting for the write lock of
/// the database at `file` ([`base_file`]; [`crate::platform::trial`]). The check is counted, and
/// the result is `true` if one is waiting.
pub fn look(file: &Path, rank: Rank) -> bool {
    let mut bases = bases();
    let base = bases.entry(file.to_path_buf()).or_default();
    base.looks += 1;
    base.above(rank)
}

/// A trial run under way on a database, counted from its start until dropped (for the runs and last
/// attempts a writer waited for: [`most_runs_waited`], [`most_last_attempts_waited`]).
#[derive(Debug)]
#[must_use = "the run is counted as under way only while the guard lives"]
pub struct Running {
    file: PathBuf,
    last: bool,
}

impl Running {
    /// Begins a trial run on the database at `file` ([`base_file`]); `last` means it is a last
    /// attempt.
    pub fn begin(file: &Path, last: bool) -> Running {
        let mut bases = bases();
        let base = bases.entry(file.to_path_buf()).or_default();
        base.runs += 1;
        base.running += 1;
        if last {
            base.lasts += 1;
            base.lasts_running += 1;
        }
        Running {
            file: file.to_path_buf(),
            last,
        }
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        if let Some(base) = bases().get_mut(&self.file) {
            base.running = base.running.saturating_sub(1);
            if self.last {
                base.lasts_running = base.lasts_running.saturating_sub(1);
            }
        }
    }
}

/// The maximum number of trial checks on the database at `path` made while one of its writers that
/// keep something waited for the write lock, over all writers that have stopped waiting (the module
/// doc).
pub fn most_looks_waited(path: &Path) -> u64 {
    bases().entry(key(path)).or_default().most_waited
}

/// The maximum number of trial runs on the database at `path`, excluding last attempts, that were
/// under way when one of its writers that keep something began to wait, or began while it waited,
/// over all writers that have stopped waiting (the module doc): at most one.
pub fn most_runs_waited(path: &Path) -> u64 {
    bases().entry(key(path)).or_default().most_runs
}

/// [`most_runs_waited`] of the last attempts: one at most (the module doc).
pub fn most_last_attempts_waited(path: &Path) -> u64 {
    bases().entry(key(path)).or_default().most_lasts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_waiter_is_counted_while_its_guard_lives() {
        let dir = std::env::temp_dir().join(format!("writers-{}", std::process::id()));
        let file = dir.join("base.db");
        assert!(!any_waiting(&key(&file)));
        let a = waiting(&file);
        let b = waiting(&file);
        assert!(any_waiting(&key(&file)));
        drop(a);
        assert!(any_waiting(&key(&file)));
        drop(b);
        assert!(!any_waiting(&key(&file)));
    }

    /// A writer records the checks made while it waited; the database keeps the maximum.
    #[test]
    fn a_writer_counts_the_looks_it_waited_for() {
        let dir = std::env::temp_dir().join(format!("writers-looks-{}", std::process::id()));
        let file = key(&dir.join("base.db"));
        assert!(!look(&file, Rank::Interactive), "nobody waits");
        assert_eq!(most_looks_waited(&file), 0, "nobody waited");
        let a = waiting(&file);
        assert!(look(&file, Rank::Interactive));
        let b = waiting(&file);
        assert!(look(&file, Rank::Interactive));
        assert!(look(&file, Rank::Interactive));
        drop(b);
        assert_eq!(most_looks_waited(&file), 2);
        drop(a);
        assert_eq!(most_looks_waited(&file), 3);
        let c = waiting(&file);
        drop(c);
        assert_eq!(most_looks_waited(&file), 3, "the most stays");
    }

    /// A trial gives way only to a waiter of a higher rank: a computation to a preview, a preview
    /// to a write, the background to all of them; never to another of the same rank, and nobody to
    /// the background.
    #[test]
    fn a_trial_gives_way_to_a_waiter_of_a_higher_rank_only() {
        let dir = std::env::temp_dir().join(format!("writers-ranks-{}", std::process::id()));
        let file = key(&dir.join("base.db"));
        let all = [
            Rank::Background,
            Rank::Computation,
            Rank::Interactive,
            Rank::Write,
        ];
        for waiter in all {
            let waits = waiting_as(&file, waiter);
            for runner in all {
                assert_eq!(
                    look(&file, runner),
                    runner < waiter && waiter != Rank::Background,
                    "a run of {runner:?} with a waiter of {waiter:?}"
                );
            }
            assert_eq!(
                any_waiting_of(&file, waiter),
                waiter != Rank::Background,
                "{waiter:?}"
            );
            drop(waits);
            assert!(!any_waiting_of(&file, waiter));
        }
        // Background waits count for nobody, regardless of the rank they would have.
        let background = in_background(|| waiting_as(&file, rank_here(Rank::Write)));
        assert!(
            !look(&file, Rank::Background),
            "nobody waits for the background"
        );
        drop(background);
    }

    /// A writer counts the trial runs it waited for (the one under way when it began to wait and
    /// every one begun while it waited), with last attempts counted separately.
    #[test]
    fn a_writer_counts_the_runs_and_the_last_attempts_it_waited_for() {
        let dir = std::env::temp_dir().join(format!("writers-runs-{}", std::process::id()));
        let file = key(&dir.join("base.db"));
        let under_way = Running::begin(&file, false);
        let a = waiting(&file);
        drop(under_way);
        drop(a);
        assert_eq!(most_runs_waited(&file), 1, "the run under way");
        assert_eq!(most_last_attempts_waited(&file), 0);
        let b = waiting(&file);
        drop(b);
        assert_eq!(most_runs_waited(&file), 1, "none: the most stays");
        let c = waiting(&file);
        drop(Running::begin(&file, false));
        drop(Running::begin(&file, true));
        drop(c);
        assert_eq!(most_runs_waited(&file), 1, "a run and a last attempt");
        assert_eq!(most_last_attempts_waited(&file), 1);
        let d = waiting(&file);
        drop(Running::begin(&file, false));
        drop(Running::begin(&file, false));
        drop(Running::begin(&file, true));
        drop(Running::begin(&file, true));
        drop(d);
        assert_eq!(most_runs_waited(&file), 2);
        assert_eq!(most_last_attempts_waited(&file), 2);
        // A user's trial that waited is not counted: the guarantee covers writes only.
        let trial = waiting_as(&file, Rank::Interactive);
        for last in [false, false, true, true, true] {
            drop(Running::begin(&file, last));
        }
        drop(trial);
        assert_eq!(most_runs_waited(&file), 2);
        assert_eq!(most_last_attempts_waited(&file), 2);
    }
}
