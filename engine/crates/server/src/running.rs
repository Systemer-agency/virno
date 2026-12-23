//! The requests the server is running now, which a bug report shows besides the tail of the log:
//! the log has a line only for a finished request, and «довго думає» is exactly one that has not
//! finished. A message is listed from its plan to its answer, including the wait for its database;
//! only its methods, database, route and running time are kept, never its params.

use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use serde::Serialize;

use crate::pool::Route;

/// One running message.
#[derive(Debug, Clone)]
struct Entry {
    base: Option<String>,
    methods: Vec<String>,
    route: Route,
    started: Instant,
}

/// What a bug report says about a running message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RunningRequest {
    pub methods: Vec<String>,
    /// `READ` or `WRITE`: which database connection it waits for or holds.
    pub route: &'static str,
    pub running_ms: u64,
}

/// The messages the server is running now ([`Running::enter`]).
#[derive(Debug, Default)]
pub struct Running {
    next: AtomicU64,
    entries: Mutex<HashMap<u64, Entry>>,
}

impl Running {
    /// Records a message calling `methods` on `base` by `route` as running until the returned guard
    /// is dropped.
    pub fn enter(
        &self,
        base: Option<String>,
        methods: Vec<String>,
        route: Route,
    ) -> RunningGuard<'_> {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        self.lock().insert(
            id,
            Entry {
                base,
                methods,
                route,
                started: Instant::now(),
            },
        );
        RunningGuard { running: self, id }
    }

    /// The running messages of database `base`, longest first, excluding those calling the methods
    /// in `except` (the report itself).
    pub fn of_base(&self, base: &str, except: &[&str]) -> Vec<RunningRequest> {
        let mut out: Vec<(Instant, RunningRequest)> = self
            .lock()
            .values()
            .filter(|e| e.base.as_deref() == Some(base))
            .filter(|e| !e.methods.iter().any(|m| except.contains(&m.as_str())))
            .map(|e| {
                (
                    e.started,
                    RunningRequest {
                        methods: e.methods.clone(),
                        route: match e.route {
                            Route::Read => "READ",
                            Route::Write => "WRITE",
                        },
                        running_ms: millis(e.started.elapsed()),
                    },
                )
            })
            .collect();
        out.sort_by_key(|(started, _)| *started);
        out.into_iter().map(|(_, r)| r).collect()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<u64, Entry>> {
        self.entries
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

/// Whole milliseconds of `d`, saturating (a request does not run 584 million years).
fn millis(d: std::time::Duration) -> u64 {
    d.as_secs()
        .saturating_mul(1000)
        .saturating_add(u64::from(d.subsec_millis()))
}

/// A message running until dropped ([`Running::enter`]).
pub struct RunningGuard<'a> {
    running: &'a Running,
    id: u64,
}

impl Drop for RunningGuard<'_> {
    fn drop(&mut self) {
        self.running.lock().remove(&self.id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A bug report sees still-running requests on the same database, never those on another, nor
    /// itself; a finished request is gone.
    #[test]
    fn the_running_requests_of_a_base() {
        let running = Running::default();
        let slow = running.enter(Some("a".into()), vec!["doc.get".into()], Route::Read);
        let _other = running.enter(Some("b".into()), vec!["report.run".into()], Route::Read);
        let _report = running.enter(Some("a".into()), vec!["bug.report".into()], Route::Read);
        let seen = running.of_base("a", &["bug.report"]);
        assert_eq!(seen.len(), 1, "{seen:?}");
        assert_eq!(seen[0].methods, ["doc.get"]);
        assert_eq!(seen[0].route, "READ");
        drop(slow);
        assert!(running.of_base("a", &["bug.report"]).is_empty());
    }
}
