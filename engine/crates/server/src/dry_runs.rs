//! Limits on the trial runs of a key (all trial runs).
//!
//! A trial run is a [`engine::usecase::Trial`] (a preview, a check that rebuilds what it checks) or
//! the dry run of a command (`dryRun: true`). It runs on the writer of its database and rolls
//! everything back (`engine::platform::trial`); it gives way to every waiting writer, so it never
//! holds up a user's writer for longer than one check for waiting writers. Still, each one takes
//! the write queue of its database for a moment, so the dispatcher limits the trial runs of every
//! agent token by its key before the plan and the queue ([`crate::rpc::limit_dry_runs`]). A message
//! past one of the limits is answered immediately: nothing runs, no database, no queue. A user is
//! not limited: a user's trial run gives way to every waiting writer, and the closing screens
//! request several at once. A `READ` token may dry-run only saving and posting a document (the
//! core's closed list, `x-dryRun: READ`, `engine::platform::api::access::authorize`), and the size
//! and «alone in its message» limit it as well.
//!
//! 1. **The size of the call** ([`DryRunLimit::max_bytes`], `OBLIK_AGENT_DRY_RUN_KB`, 512 KB): a
//!    document the assistant prepares or checks is small; a bigger one gets 1001 on `dryRun` before
//!    the document is read. This limits how long one dry run holds the queue (≈ 1 s).
//! 2. **One at a time** ([`Refusal::Running`]): a second dry run of the same key while the first is
//!    running gets 1009 `BUSY` immediately, so twenty simultaneous ones do not queue together.
//! 3. **The count** ([`DryRunLimit::per_minute`], `OBLIK_AGENT_DRY_RUNS`, 20 a minute).
//! 4. **The time in the queue** ([`DryRunLimit::budget`], `OBLIK_AGENT_DRY_RUN_SECONDS`, 5 s a
//!    minute): the dispatcher measures how long a message of dry runs held the write queue, from
//!    entering its write lease to its end ([`Ticket::hold`]). A key whose total over the last
//!    minute has reached the budget gets 1009 `BUSY` until enough of it leaves the window.
//!
//! The key belongs to the user, not to the token text: a delegated token is counted by the login
//! session it names (a new token of the same session does not start a new count), a stored token by
//! its id.
//!
//! The counts are kept in process memory, one map per database ([`KEYS_PER_BASE`] keys at most). A
//! key whose window has passed and that runs nothing is forgotten, and a full database forgets its
//! oldest idle key instead of refusing, so one database never takes the space of another. Nothing
//! is written to a database.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// The dry runs a token of reading may make in a minute without `OBLIK_AGENT_DRY_RUNS`. A check
/// of a document by the assistant is one dry run.
pub const PER_MINUTE: usize = 20;

/// The most `OBLIK_AGENT_DRY_RUNS` may set: ten a second.
pub const MAX_PER_MINUTE: usize = 600;

/// The size limit of the params of one dry run by a read token without `OBLIK_AGENT_DRY_RUN_KB`:
/// 512 KB. The assistant service limits the body of a form to 200 000 characters; a manual
/// operation of 512 KB is ≈ 6 000 rows, ≈ 1 s in the queue.
pub const DRY_RUN_KB: usize = 512;

/// The most `OBLIK_AGENT_DRY_RUN_KB` may set: the bound of a body with a session (32 MB).
pub const DRY_RUN_KB_MAX: usize = 32 * 1024;

/// How many seconds a minute the dry runs of a key may hold the write queue without
/// `OBLIK_AGENT_DRY_RUN_SECONDS`.
pub const BUDGET_SECONDS: u64 = 5;

/// The most `OBLIK_AGENT_DRY_RUN_SECONDS` may set: the whole window.
pub const MAX_BUDGET_SECONDS: u64 = 60;

/// The counting window, in seconds.
pub const WINDOW_SECONDS: u64 = 60;

/// The most keys remembered for one database; a full database forgets its oldest idle key.
pub const KEYS_PER_BASE: usize = 1024;

/// How long a client is told to wait when the key has a dry run in progress, ms.
pub const RUNNING_RETRY_MS: u64 = 1_000;

/// Why a dry run is refused before it runs (`crate::rpc::limit_dry_runs` makes the answer).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// The count of the minute is reached; a slot frees up in that many seconds.
    Count { bound: usize, seconds: u64 },
    /// A dry run of the key is in progress.
    Running,
    /// The queue time of the minute is used up; enough of it leaves the window in that many
    /// seconds.
    Budget { budget_ms: u64, seconds: u64 },
    /// Every remembered key of the database has a dry run in progress.
    Full,
}

impl Refusal {
    /// The pause before a repeat, ms.
    pub fn retry_after_ms(self) -> u64 {
        match self {
            Refusal::Count { seconds, .. } | Refusal::Budget { seconds, .. } => {
                seconds.saturating_mul(1000)
            }
            Refusal::Running => RUNNING_RETRY_MS,
            Refusal::Full => WINDOW_SECONDS * 1000,
        }
    }

    /// The reason code for the log.
    pub fn reason(self) -> &'static str {
        match self {
            Refusal::Count { .. } => "count",
            Refusal::Running => "running",
            Refusal::Budget { .. } => "budget",
            Refusal::Full => "full",
        }
    }
}

/// What is remembered of one key.
#[derive(Debug, Default)]
struct Counts {
    /// The times of its dry runs in the window, in seconds.
    runs: Vec<u64>,
    /// The time each message of its dry runs held the queue of the writes: (when it started,
    /// seconds; how long, ms).
    held: Vec<(u64, u64)>,
    /// A message with its dry runs is in progress.
    running: bool,
    /// The time of its last dry run, in seconds: a full database forgets its oldest idle key first.
    last: u64,
}

impl Counts {
    /// Forgets what left the window.
    fn prune(&mut self, since: u64) {
        self.runs.retain(|t| *t > since);
        self.held.retain(|(t, _)| *t > since);
    }

    fn idle(&self) -> bool {
        !self.running && self.runs.is_empty() && self.held.is_empty()
    }

    fn held_ms(&self) -> u64 {
        self.held.iter().map(|(_, ms)| *ms).sum()
    }
}

/// The keys of each database, and when the whole map was last swept.
#[derive(Debug, Default)]
struct Keys {
    bases: HashMap<String, HashMap<String, Counts>>,
    swept: u64,
}

/// The dry-run limits of read tokens (see the module docs).
#[derive(Debug)]
pub struct DryRunLimit {
    per_minute: AtomicUsize,
    max_bytes: AtomicUsize,
    budget_ms: AtomicU64,
    keys: Arc<Mutex<Keys>>,
}

impl Default for DryRunLimit {
    fn default() -> Self {
        DryRunLimit::new(PER_MINUTE, DRY_RUN_KB, BUDGET_SECONDS)
    }
}

/// An admitted dry run: its key stays marked as running until the ticket is dropped, and the time
/// the message held the write queue ([`Ticket::hold`]) counts against the budget of the key.
#[derive(Debug)]
pub struct Ticket {
    keys: Arc<Mutex<Keys>>,
    base: String,
    key: String,
    at: u64,
    holding: Option<Instant>,
}

impl Ticket {
    /// The message enters the write queue and holds it (its write lease, or the run of its calls):
    /// the time from now until the ticket is dropped is counted.
    pub fn hold(&mut self) {
        self.holding = Some(Instant::now());
    }
}

impl Drop for Ticket {
    fn drop(&mut self) {
        let held = self.holding.map(|h| h.elapsed());
        let mut keys = self.keys.lock().unwrap_or_else(|p| p.into_inner());
        let Some(k) = keys
            .bases
            .get_mut(&self.base)
            .and_then(|b| b.get_mut(&self.key))
        else {
            return;
        };
        k.running = false;
        if let Some(d) = held {
            k.held.push((self.at, millis(d)));
        }
    }
}

impl DryRunLimit {
    /// Limits of `per_minute` dry runs a minute, `max_kb` KB of params per dry run and
    /// `budget_seconds` of write queue time a minute (each at least one).
    pub fn new(per_minute: usize, max_kb: usize, budget_seconds: u64) -> DryRunLimit {
        DryRunLimit {
            per_minute: AtomicUsize::new(per_minute.max(1)),
            max_bytes: AtomicUsize::new(max_kb.max(1).saturating_mul(1024)),
            budget_ms: AtomicU64::new(budget_seconds.max(1).saturating_mul(1000)),
            keys: Arc::new(Mutex::new(Keys::default())),
        }
    }

    /// The limits set at startup (`OBLIK_AGENT_DRY_RUNS`, `OBLIK_AGENT_DRY_RUN_KB`,
    /// `OBLIK_AGENT_DRY_RUN_SECONDS`, else the defaults). A value that cannot be accepted is logged
    /// as an error and the default is used (`ledgerd app` and `serve` stop on it earlier,
    /// `crate::config::check_environment`).
    pub fn of_environment() -> DryRunLimit {
        let env = &crate::config::process_env;
        let n = crate::config::agent_dry_runs(env).unwrap_or_else(|e| {
            tracing::error!("{e}; пробних запусків токена читання за хвилину — {PER_MINUTE}");
            PER_MINUTE
        });
        let kb = crate::config::agent_dry_run_kb(env).unwrap_or_else(|e| {
            tracing::error!("{e}; пробний запуск токена читання — до {DRY_RUN_KB} КБ");
            DRY_RUN_KB
        });
        let seconds = crate::config::agent_dry_run_seconds(env).unwrap_or_else(|e| {
            tracing::error!(
                "{e}; черга запису для пробних запусків токена читання — {BUDGET_SECONDS} с за хвилину"
            );
            BUDGET_SECONDS
        });
        DryRunLimit::new(n, kb, seconds)
    }

    /// The dry runs a key may make in a minute.
    pub fn per_minute(&self) -> usize {
        self.per_minute.load(Ordering::Relaxed)
    }

    /// The maximum size of the params of one dry run, in bytes.
    pub fn max_bytes(&self) -> usize {
        self.max_bytes.load(Ordering::Relaxed)
    }

    /// How long a minute the dry runs of a key may hold the write queue.
    pub fn budget(&self) -> Duration {
        Duration::from_millis(self.budget_ms.load(Ordering::Relaxed))
    }

    /// Sets the count (a test; the start reads it from the environment).
    pub fn set_per_minute(&self, n: usize) {
        self.per_minute.store(n.max(1), Ordering::Relaxed);
    }

    /// Sets the size in KB (a test).
    pub fn set_max_kb(&self, kb: usize) {
        self.max_bytes
            .store(kb.max(1).saturating_mul(1024), Ordering::Relaxed);
    }

    /// Sets the budget (a test).
    pub fn set_budget(&self, budget: Duration) {
        self.budget_ms.store(millis(budget), Ordering::Relaxed);
    }

    /// Takes `n` dry runs of `key` of `base` at `now` (seconds of the Unix epoch), all of them or
    /// none. `Ok(None)`: nothing to take (`n` is 0). `Ok(Some(ticket))`: taken, and the key is
    /// running until the ticket is dropped. `Err`: the first limit hit (one at a time, the count,
    /// the time in the queue).
    pub fn take(
        &self,
        base: &str,
        key: &str,
        n: usize,
        now: u64,
    ) -> Result<Option<Ticket>, Refusal> {
        if n == 0 {
            return Ok(None);
        }
        let bound = self.per_minute();
        let budget = self.budget_ms.load(Ordering::Relaxed);
        let since = now.saturating_sub(WINDOW_SECONDS);
        let mut keys = self.keys.lock().unwrap_or_else(|p| p.into_inner());
        if now >= keys.swept.saturating_add(WINDOW_SECONDS) {
            sweep(&mut keys, since);
            keys.swept = now;
        }
        let of_base = keys.bases.entry(base.to_string()).or_default();
        if !of_base.contains_key(key) && of_base.len() >= KEYS_PER_BASE {
            make_room(of_base, since)?;
        }
        let k = of_base.entry(key.to_string()).or_default();
        k.prune(since);
        if k.running {
            return Err(Refusal::Running);
        }
        if k.runs.len().saturating_add(n) > bound {
            return Err(Refusal::Count {
                bound,
                seconds: count_wait(&k.runs, n, bound, now),
            });
        }
        if k.held_ms() >= budget {
            return Err(Refusal::Budget {
                budget_ms: budget,
                seconds: budget_wait(&k.held, budget, now),
            });
        }
        k.runs.extend(std::iter::repeat_n(now, n));
        k.running = true;
        k.last = now;
        Ok(Some(Ticket {
            keys: Arc::clone(&self.keys),
            base: base.to_string(),
            key: key.to_string(),
            at: now,
            holding: None,
        }))
    }
}

/// A duration in whole milliseconds, at least one (a dry run that held the queue held it).
fn millis(d: Duration) -> u64 {
    d.as_secs()
        .saturating_mul(1000)
        .saturating_add(u64::from(d.subsec_millis()))
        .max(1)
}

/// Forgets the keys whose window has passed and that run nothing, and the databases left without
/// keys.
fn sweep(keys: &mut Keys, since: u64) {
    for of_base in keys.bases.values_mut() {
        of_base.retain(|_, k| {
            k.prune(since);
            !k.idle()
        });
    }
    keys.bases.retain(|_, of_base| !of_base.is_empty());
}

/// Makes room for a new key in a full database: the idle keys are removed, then the oldest key that
/// runs nothing. If every key is running, returns [`Refusal::Full`] (for this database only).
fn make_room(of_base: &mut HashMap<String, Counts>, since: u64) -> Result<(), Refusal> {
    of_base.retain(|_, k| {
        k.prune(since);
        !k.idle()
    });
    if of_base.len() < KEYS_PER_BASE {
        return Ok(());
    }
    let oldest = of_base
        .iter()
        .filter(|(_, k)| !k.running)
        .min_by_key(|(_, k)| k.last)
        .map(|(name, _)| name.clone());
    match oldest {
        Some(name) => {
            of_base.remove(&name);
            Ok(())
        }
        None => Err(Refusal::Full),
    }
}

/// The seconds until `n` more runs fit the count. The oldest kept runs leave the window first; more
/// than the limit at once never fits, so the result is the whole window.
fn count_wait(runs: &[u64], n: usize, bound: usize, now: u64) -> u64 {
    let wait = match runs.len().saturating_add(n).checked_sub(bound + 1) {
        Some(i) if n <= bound => match runs.get(i) {
            Some(t) => t + WINDOW_SECONDS - now,
            // `i` < the kept runs whenever `n` fits the bound
            None => WINDOW_SECONDS,
        },
        Some(_) | None => WINDOW_SECONDS,
    };
    wait.max(1)
}

/// The seconds until the time held in the window is below `budget`: the oldest leave first.
fn budget_wait(held: &[(u64, u64)], budget: u64, now: u64) -> u64 {
    let mut sorted = held.to_vec();
    sorted.sort_unstable();
    let mut left: u64 = sorted.iter().map(|(_, ms)| *ms).sum();
    for (at, ms) in sorted {
        left = left.saturating_sub(ms);
        if left < budget {
            return (at + WINDOW_SECONDS).saturating_sub(now).max(1);
        }
    }
    WINDOW_SECONDS
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How many keys of `base` `l` remembers.
    fn keys_of(l: &DryRunLimit, base: &str) -> usize {
        let keys = l.keys.lock().unwrap();
        keys.bases.get(base).into_iter().map(HashMap::len).sum()
    }

    fn limit(per_minute: usize) -> DryRunLimit {
        DryRunLimit::new(per_minute, DRY_RUN_KB, BUDGET_SECONDS)
    }

    /// Takes and releases immediately (the run has ended), holding nothing.
    fn run(l: &DryRunLimit, key: &str, n: usize, now: u64) -> Result<(), Refusal> {
        l.take("b", key, n, now).map(drop)
    }

    /// The count covers the last minute of each key: past it comes a rejection with the seconds
    /// until a slot frees up; another key is counted separately; a minute later the key may run
    /// again; a batch is taken whole or not at all.
    #[test]
    fn the_count_is_of_the_last_minute_of_each_key() {
        let l = limit(3);
        let count = |seconds| Err(Refusal::Count { bound: 3, seconds });
        assert_eq!(run(&l, "a", 1, 1_000), Ok(()));
        assert_eq!(run(&l, "a", 1, 1_010), Ok(()));
        assert_eq!(run(&l, "a", 1, 1_020), Ok(()));
        // The oldest (1 000) leaves the window at 1 060.
        assert_eq!(run(&l, "a", 1, 1_030), count(30));
        assert_eq!(run(&l, "b", 3, 1_030), Ok(()), "another key");
        assert_eq!(run(&l, "a", 1, 1_060), Ok(()), "a minute after the first");
        // kept: 1 010, 1 020, 1 060; a batch of two needs the slots of 1 010 and 1 020, free at
        // 1 080; none is taken meanwhile
        assert_eq!(run(&l, "a", 2, 1_065), count(15));
        assert_eq!(
            run(&l, "a", 1, 1_065),
            count(5),
            "the refused batch took nothing"
        );
        assert_eq!(run(&l, "a", 2, 1_080), Ok(()));
        // More than the bound at once never fits: a minute.
        assert_eq!(run(&l, "c", 4, 1_080), count(WINDOW_SECONDS));
        assert!(matches!(l.take("b", "c", 0, 1_080), Ok(None)));
        l.set_per_minute(0);
        assert_eq!(l.per_minute(), 1, "at least one");
        assert_eq!(Refusal::Running.retry_after_ms(), RUNNING_RETRY_MS);
    }

    /// One at a time: while a ticket of a key lives, the key is rejected with `Running`; another
    /// key, and the same key of another database, are not. Dropping the ticket frees the key.
    #[test]
    fn one_dry_run_of_a_key_at_a_time() {
        let l = limit(20);
        let first = l.take("b", "a", 1, 1_000).unwrap().unwrap();
        assert!(matches!(l.take("b", "a", 1, 1_000), Err(Refusal::Running)));
        assert!(l.take("b", "z", 1, 1_000).unwrap().is_some(), "another key");
        assert!(
            l.take("other", "a", 1, 1_000).unwrap().is_some(),
            "another base"
        );
        drop(first);
        assert!(l.take("b", "a", 1, 1_001).unwrap().is_some());
    }

    /// The queue budget: the time the tickets held the queue counts. Once it is reached, the key is
    /// rejected with `Budget` until enough of it leaves the window; a ticket that never held counts
    /// nothing.
    #[test]
    fn the_time_in_the_queue_is_bounded() {
        let l = limit(20);
        l.set_budget(Duration::from_millis(50));
        assert_eq!(l.budget(), Duration::from_millis(50));
        // A ticket that waited in vain for the queue holds nothing.
        drop(l.take("b", "a", 1, 1_000).unwrap());
        assert!(l.take("b", "a", 1, 1_001).is_ok_and(|t| t.is_some()));
        let mut t = l.take("b", "a", 1, 1_002).unwrap().unwrap();
        t.hold();
        std::thread::sleep(Duration::from_millis(60));
        drop(t);
        // 60 ms held at 1 002 ≥ 50 ms: until 1 062
        assert_eq!(
            run(&l, "a", 1, 1_010),
            Err(Refusal::Budget {
                budget_ms: 50,
                seconds: 52
            })
        );
        assert_eq!(run(&l, "z", 1, 1_010), Ok(()), "another key");
        assert_eq!(run(&l, "a", 1, 1_062), Ok(()), "the window passed");
    }

    /// After the window, a key that runs nothing is forgotten; a full database forgets its oldest
    /// idle key instead of refusing; it never causes a rejection in another database; a database
    /// whose keys are all running rejects a new key with `Full`.
    #[test]
    fn a_full_base_makes_room_and_never_refuses_another() {
        let l = limit(5);
        let mut tickets = Vec::new();
        for i in 0..KEYS_PER_BASE {
            tickets.push(l.take("full", &format!("k{i}"), 1, 2_000).unwrap().unwrap());
        }
        assert_eq!(l.take("full", "new", 1, 2_001).err(), Some(Refusal::Full));
        assert!(
            l.take("other", "new", 1, 2_001).unwrap().is_some(),
            "another base"
        );
        // The oldest idle key goes.
        drop(tickets.remove(0));
        assert!(l.take("full", "new", 1, 2_002).unwrap().is_some());
        assert_eq!(keys_of(&l, "full"), KEYS_PER_BASE);
        drop(tickets);
        // A minute later the idle keys are forgotten by the sweep.
        assert!(l.take("full", "late", 1, 2_100).unwrap().is_some());
        assert!(keys_of(&l, "full") <= 2, "{}", keys_of(&l, "full"));
    }
}
