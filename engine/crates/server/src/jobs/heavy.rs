//! `HeavyPermits`: the semaphore for the heavy work of the process. There is a permit for every
//! core but one, which is left for the interactive requests of the accountants. A service job gets
//! a permit only while the free memory can hold one more piece of heavy work ([`HEAVY_MEMORY`]), or
//! when no permit is taken (the work goes on, one at a time); memory never holds back a user's
//! read.
//!
//! Waiters queue **per database**, and permits go **round-robin across the databases**: a database
//! with twenty reports queued does not keep a database with one waiting behind all of them. Within
//! a database they are served in arrival order.
//!
//! **Interactive computations come first.** There are two classes of waiters: users' reads
//! ([`HeavyPermits::acquire`], the pool) and service jobs ([`HeavyPermits::acquire_blocking`], the
//! process queue). A free permit goes to a read first, and the jobs together hold at most
//! `total − 1` permits: on a Raspberry Pi with three permits, re-closing three databases after a
//! release takes two, and a report of any database gets the third. With only one permit in all, the
//! report waits at most one step of a job.
//!
//! Permits are taken by the `Computation` reads of the pool (`crate::pool`: the lease of such a
//! read holds a [`HeavyPermit`], so a computation cannot run without one, since the type of the
//! lease carries it) and by the service jobs that declare `Needs::heavy` (`crate::jobs`: the
//! re-closing after an upgrade, the trial re-closing, the copies). The interactive month closing
//! and the steps of a `Job` take one through the types of their methods.
//!
//! A waiter either blocks a thread ([`HeavyPermits::acquire_blocking`]) or waits without one
//! ([`HeavyPermits::acquire`], a future: the pool waits for a permit before `spawn_blocking`).

use std::collections::{BTreeMap, HashSet, VecDeque};
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::task::{Context, Poll, Waker};
use std::time::Instant;

/// The memory one piece of heavy work holds, in bytes: closing a month of the full manufacturing
/// demo database peaked at 591 MB of resident memory, including the mapped pages of the file.
pub const HEAVY_MEMORY: u64 = 512 * 1024 * 1024;

/// The memory available to the process now, in bytes (`None` if the system does not report it).
pub type MemoryProbe = Arc<dyn Fn() -> Option<u64> + Send + Sync>;

/// The heavy-work semaphore of the process. Cloning shares it.
#[derive(Clone)]
pub struct HeavyPermits {
    inner: Arc<Inner>,
}

impl std::fmt::Debug for HeavyPermits {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let st = self.inner.state();
        f.debug_struct("HeavyPermits")
            .field("total", &self.inner.total)
            .field("in_use", &st.in_use)
            .finish_non_exhaustive()
    }
}

struct Inner {
    total: usize,
    memory: MemoryProbe,
    state: Mutex<State>,
    changed: Condvar,
}

#[derive(Default)]
struct State {
    in_use: usize,
    /// Of them held by the service jobs.
    jobs_in_use: usize,
    /// The users' reads waiting, per database, in arrival order.
    queues: BTreeMap<String, VecDeque<u64>>,
    /// The same for service jobs.
    job_queues: BTreeMap<String, VecDeque<u64>>,
    /// The database that got the last job permit.
    served_job: Option<String>,
    /// Tickets granted a permit that has not been picked up yet.
    granted: HashSet<u64>,
    /// The wakers of the waiters that block no thread.
    wakers: BTreeMap<u64, Waker>,
    /// The database that got the last permit: the next one goes to the database after it.
    served: Option<String>,
    next_ticket: u64,
    /// Permits granted since startup, and how many waited for memory (`/health`).
    given: u64,
    held_back_by_memory: u64,
}

/// A heavy-work permit, returned when dropped.
#[must_use = "the heavy work runs only while the permit is held"]
pub struct HeavyPermit {
    inner: Arc<Inner>,
    base: String,
    /// Held by a service job.
    job: bool,
}

impl std::fmt::Debug for HeavyPermit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HeavyPermit")
            .field("base", &self.base)
            .finish()
    }
}

impl HeavyPermit {
    /// The database the permit was granted for.
    pub fn base(&self) -> &str {
        &self.base
    }
}

impl Drop for HeavyPermit {
    fn drop(&mut self) {
        let mut st = self.inner.state();
        st.in_use = st.in_use.saturating_sub(1);
        if self.job {
            st.jobs_in_use = st.jobs_in_use.saturating_sub(1);
        }
        self.inner.dispatch(&mut st);
    }
}

/// What `/health` tells of the permits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HeavyHealth {
    pub total: usize,
    pub in_use: usize,
    pub waiting: usize,
    pub given: u64,
    pub held_back_by_memory: u64,
}

impl HeavyPermits {
    /// The permits of this machine: one for every core but one (at least one), with the memory of
    /// the system and of the container (`crate::jobs::available_memory`).
    pub fn of_machine() -> HeavyPermits {
        // saturate: the system does not tell its cores: one permit
        let cores = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
        // the tests start four computations at once, also on a machine with two cores
        #[cfg(feature = "test-clock")]
        let cores = cores.max(8);
        HeavyPermits::new(
            cores.saturating_sub(1).max(1),
            Arc::new(super::available_memory),
        )
    }

    /// `total` permits (at least one), with the available memory reported by `memory`.
    pub fn new(total: usize, memory: MemoryProbe) -> HeavyPermits {
        HeavyPermits {
            inner: Arc::new(Inner {
                total: total.max(1),
                memory,
                state: Mutex::new(State::default()),
                changed: Condvar::new(),
            }),
        }
    }

    /// How many permits there are.
    pub fn total(&self) -> usize {
        self.inner.total
    }

    /// The figures for `/health`.
    pub fn health(&self) -> HeavyHealth {
        let st = self.inner.state();
        HeavyHealth {
            total: self.inner.total,
            in_use: st.in_use,
            waiting: st
                .queues
                .values()
                .chain(st.job_queues.values())
                .map(VecDeque::len)
                .sum(),
            given: st.given,
            held_back_by_memory: st.held_back_by_memory,
        }
    }

    /// The most permits the service jobs hold together: all but one (at least one).
    pub fn job_cap(&self) -> usize {
        self.inner.job_cap()
    }

    /// Whether a service job would get a permit now (the queue does not start a heavy job that
    /// would only keep a worker waiting).
    pub fn job_available(&self) -> bool {
        let st = self.inner.state();
        st.job_queues.is_empty()
            && st.queues.is_empty()
            && st.in_use < self.inner.total
            && st.jobs_in_use < self.inner.job_cap()
    }

    /// A permit for a service job of database `base`, waiting on this thread until `deadline`
    /// (`None`: the deadline passed and the place in the queue was given up). Users' reads come
    /// first, and the jobs together hold at most [`Self::job_cap`] permits.
    pub fn acquire_blocking(&self, base: &str, deadline: Instant) -> Option<HeavyPermit> {
        let mut st = self.inner.state();
        let ticket = self.inner.enqueue(&mut st, base, true);
        loop {
            if st.granted.remove(&ticket) {
                return Some(self.permit(base, true));
            }
            let now = Instant::now();
            if now >= deadline {
                self.inner.leave(&mut st, base, ticket, true);
                return None;
            }
            st = match self.inner.changed.wait_timeout(st, deadline - now) {
                Ok((g, _)) => g,
                Err(p) => p.into_inner().0,
            };
        }
    }

    /// A permit for a user's read of database `base` (a computation of the pool), awaited without
    /// blocking a thread, ahead of service jobs. Dropping the future gives up the place in the
    /// queue (and returns a permit granted in the meantime).
    pub fn acquire(&self, base: &str) -> Acquire {
        Acquire {
            permits: self.clone(),
            base: base.to_string(),
            ticket: None,
            done: false,
        }
    }

    fn permit(&self, base: &str, job: bool) -> HeavyPermit {
        HeavyPermit {
            inner: self.inner.clone(),
            base: base.to_string(),
            job,
        }
    }
}

impl Inner {
    fn state(&self) -> MutexGuard<'_, State> {
        // The state is changed in whole statements under the lock: a poisoned one is whole.
        self.state.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn job_cap(&self) -> usize {
        self.total.saturating_sub(1).max(1)
    }

    fn enqueue(&self, st: &mut State, base: &str, job: bool) -> u64 {
        let ticket = st.next_ticket;
        st.next_ticket += 1;
        let queues = if job {
            &mut st.job_queues
        } else {
            &mut st.queues
        };
        queues
            .entry(base.to_string())
            .or_default()
            .push_back(ticket);
        self.dispatch(st);
        ticket
    }

    /// Gives up the place in the queue: a ticket still waiting leaves its queue; one granted in the
    /// meantime returns its permit.
    fn leave(&self, st: &mut State, base: &str, ticket: u64, job: bool) {
        st.wakers.remove(&ticket);
        if st.granted.remove(&ticket) {
            st.in_use = st.in_use.saturating_sub(1);
            if job {
                st.jobs_in_use = st.jobs_in_use.saturating_sub(1);
            }
            self.dispatch(st);
            return;
        }
        let queues = if job {
            &mut st.job_queues
        } else {
            &mut st.queues
        };
        if let Some(q) = queues.get_mut(base) {
            q.retain(|t| *t != ticket);
            if q.is_empty() {
                queues.remove(base);
            }
        }
    }

    /// Hands the free permits to the waiters, one database after another: users' reads first, then
    /// jobs while they hold fewer than [`Self::job_cap`].
    fn dispatch(&self, st: &mut State) {
        let mut woke = false;
        while st.in_use < self.total {
            let read = !st.queues.is_empty();
            let job = !read && !st.job_queues.is_empty() && st.jobs_in_use < self.job_cap();
            if !read && !job {
                break;
            }
            // Low memory holds back a job, never a user's read (a report does not get `Busy`
            // because of a closing step running next to it).
            if job && st.in_use > 0 && !(self.memory)().is_none_or(|m| m >= HEAVY_MEMORY) {
                st.held_back_by_memory += 1;
                break;
            }
            let (queues, served) = if read {
                (&mut st.queues, &mut st.served)
            } else {
                (&mut st.job_queues, &mut st.served_job)
            };
            let Some(base) = next_base(queues, served.as_deref()) else {
                break;
            };
            let Some(q) = queues.get_mut(&base) else {
                break;
            };
            let Some(ticket) = q.pop_front() else {
                queues.remove(&base);
                continue;
            };
            if q.is_empty() {
                queues.remove(&base);
            }
            *served = Some(base);
            st.in_use += 1;
            if job {
                st.jobs_in_use += 1;
            }
            st.given += 1;
            st.granted.insert(ticket);
            if let Some(w) = st.wakers.remove(&ticket) {
                w.wake();
            }
            woke = true;
        }
        if woke {
            self.changed.notify_all();
        }
    }
}

/// The next database after `served` among those with waiters, wrapping around (the first one after
/// the last).
fn next_base(queues: &BTreeMap<String, VecDeque<u64>>, served: Option<&str>) -> Option<String> {
    let after = served.and_then(|s| {
        queues
            .range::<str, _>((std::ops::Bound::Excluded(s), std::ops::Bound::Unbounded))
            .next()
    });
    after
        .or_else(|| queues.iter().next())
        .map(|(b, _)| b.clone())
}

/// The wait for a permit without a thread ([`HeavyPermits::acquire`]).
pub struct Acquire {
    permits: HeavyPermits,
    base: String,
    ticket: Option<u64>,
    done: bool,
}

impl Future for Acquire {
    type Output = HeavyPermit;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<HeavyPermit> {
        let me = self.get_mut();
        let inner = me.permits.inner.clone();
        let mut st = inner.state();
        let ticket = match me.ticket {
            Some(t) => t,
            None => {
                let t = inner.enqueue(&mut st, &me.base, false);
                me.ticket = Some(t);
                t
            }
        };
        if st.granted.remove(&ticket) {
            me.done = true;
            drop(st);
            return Poll::Ready(me.permits.permit(&me.base, false));
        }
        st.wakers.insert(ticket, cx.waker().clone());
        Poll::Pending
    }
}

impl Drop for Acquire {
    fn drop(&mut self) {
        if self.done {
            return;
        }
        if let Some(ticket) = self.ticket {
            let mut st = self.permits.inner.state();
            self.permits.inner.leave(&mut st, &self.base, ticket, false);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::Duration;

    use super::*;

    /// The permit a read gets on its first poll (`None` if it would wait).
    fn at_once(p: &HeavyPermits, base: &str) -> Option<HeavyPermit> {
        let mut wait = Box::pin(p.acquire(base));
        match wait.as_mut().poll(&mut Context::from_waker(Waker::noop())) {
            Poll::Ready(h) => Some(h),
            Poll::Pending => None,
        }
    }

    fn plenty() -> MemoryProbe {
        Arc::new(|| Some(u64::MAX))
    }

    fn soon() -> Instant {
        Instant::now() + Duration::from_millis(200)
    }

    #[test]
    fn permits_are_counted_and_given_back() {
        let p = HeavyPermits::new(3, plenty());
        assert_eq!(p.job_cap(), 2);
        let a = p.acquire_blocking("a", soon()).unwrap();
        let b = p.acquire_blocking("a", soon()).unwrap();
        assert!(
            p.acquire_blocking("a", soon()).is_none(),
            "the jobs never take the last permit"
        );
        assert_eq!(p.health().in_use, 2);
        assert_eq!(p.health().waiting, 0, "a waiter past its deadline left");
        drop(a);
        let c = p.acquire_blocking("b", soon()).unwrap();
        drop((b, c));
        assert_eq!(p.health().in_use, 0);
    }

    /// Re-closing three databases after a release (the jobs) does not take every permit of a
    /// Raspberry Pi: a report of another database gets one immediately, and a read waiting
    /// alongside jobs goes ahead of them.
    #[test]
    fn a_report_gets_a_permit_while_the_jobs_hold_theirs() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let p = HeavyPermits::new(3, plenty());
        let jobs: Vec<_> = ["a", "b"]
            .iter()
            .map(|b| p.acquire_blocking(b, soon()).unwrap())
            .collect();
        // A third database waits to be re-closed.
        let waiting = {
            let p = p.clone();
            std::thread::spawn(move || {
                p.acquire_blocking("c", Instant::now() + Duration::from_secs(5))
                    .map(|h| h.base().to_string())
            })
        };
        while p.health().waiting < 1 {
            std::thread::sleep(Duration::from_millis(1));
        }
        let report = at_once(&p, "d").expect("the report is not kept waiting by the jobs");
        assert_eq!(report.base(), "d");
        // The permits the jobs give back go to the job that waits.
        drop(jobs);
        assert_eq!(waiting.join().unwrap().as_deref(), Some("c"));
        drop(report);
        let one = HeavyPermits::new(1, plenty());
        let job = one.acquire_blocking("a", soon()).unwrap();
        let queued_job = {
            let one = one.clone();
            std::thread::spawn(move || {
                one.acquire_blocking("b", Instant::now() + Duration::from_secs(5))
                    .is_some()
            })
        };
        while one.health().waiting < 1 {
            std::thread::sleep(Duration::from_millis(1));
        }
        let read = {
            let one = one.clone();
            rt.block_on(async move {
                let wait = tokio::spawn(async move { one.acquire("r").await });
                tokio::time::sleep(Duration::from_millis(20)).await;
                drop(job);
                wait.await.unwrap()
            })
        };
        assert_eq!(
            read.base(),
            "r",
            "the read before the job that waited longer"
        );
        drop(read);
        assert!(queued_job.join().unwrap());
    }

    #[test]
    fn permits_go_round_the_bases() {
        // One permit for jobs: database «a» has queued three, database «b» one, and «b» is not
        // served last.
        let p = HeavyPermits::new(2, plenty());
        let first = p.acquire_blocking("a", soon()).unwrap();
        let order = Arc::new(Mutex::new(Vec::new()));
        let mut threads = Vec::new();
        for base in ["a", "a", "a", "b"] {
            let (q, order) = (p.clone(), order.clone());
            threads.push(std::thread::spawn(move || {
                let deadline = Instant::now() + Duration::from_secs(10);
                let permit = q.acquire_blocking(base, deadline).unwrap();
                order.lock().unwrap().push(base);
                std::thread::sleep(Duration::from_millis(5));
                drop(permit);
            }));
            // queued in this order
            while p.health().waiting < threads.len() {
                std::thread::sleep(Duration::from_millis(1));
            }
        }
        drop(first);
        for t in threads {
            t.join().unwrap();
        }
        let order = order.lock().unwrap().clone();
        assert_eq!(order, ["b", "a", "a", "a"], "the base after «a» first");
    }

    /// Low memory holds back jobs, not reports: with less free memory than one piece of heavy work
    /// and a job holding its permit, a user's read still gets the next one immediately.
    #[test]
    fn low_memory_holds_back_a_job_but_not_a_report() {
        let p = HeavyPermits::new(3, Arc::new(|| Some(HEAVY_MEMORY / 4)));
        let job = p.acquire_blocking("a", soon()).unwrap();
        assert!(
            p.acquire_blocking("b", soon()).is_none(),
            "a second job waits for the memory"
        );
        let report = at_once(&p, "c").expect("a report is not held back by the memory");
        drop((job, report));
    }

    #[test]
    fn low_memory_holds_a_second_permit_back_but_never_the_first() {
        let free = Arc::new(AtomicU64::new(HEAVY_MEMORY / 2));
        let probe = {
            let free = free.clone();
            Arc::new(move || Some(free.load(Ordering::SeqCst))) as MemoryProbe
        };
        let p = HeavyPermits::new(4, probe);
        let first = p.acquire_blocking("a", soon()).unwrap();
        assert!(p.acquire_blocking("b", soon()).is_none());
        assert!(p.health().held_back_by_memory > 0);
        free.store(HEAVY_MEMORY * 4, Ordering::SeqCst);
        let second = p.acquire_blocking("b", soon()).unwrap();
        drop((first, second));
    }

    #[test]
    fn a_future_waits_without_a_thread_and_gives_its_place_up_when_dropped() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let p = HeavyPermits::new(1, plenty());
        let held = p.acquire_blocking("a", soon()).unwrap();
        rt.block_on(async {
            let waited = tokio::time::timeout(Duration::from_millis(30), p.acquire("b")).await;
            assert!(waited.is_err());
        });
        assert_eq!(p.health().waiting, 0, "the dropped future left the queue");
        let p2 = p.clone();
        let got = rt.block_on(async move {
            let wait = tokio::spawn(async move { p2.acquire("b").await });
            tokio::time::sleep(Duration::from_millis(10)).await;
            drop(held);
            wait.await.unwrap()
        });
        assert_eq!(got.base(), "b");
    }
}
