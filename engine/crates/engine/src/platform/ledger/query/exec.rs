//! Running a plan with limits: a watchdog thread interrupts a statement that runs past the deadline
//! (`Connection::get_interrupt_handle`; on PostgreSQL, `statement_timeout`), and the interruption
//! gives [`QueryError::Deadline`]; more rows than allowed gives [`QueryError::TooManyRows`]. The
//! caller decides what to tell the user.

use std::sync::mpsc;
use std::time::Instant;

use rusqlite::Connection;
use rusqlite::types::Value as SqlValue;

use crate::error::Error;

use super::plan::{KeyVal, QueryPlan, Row};
use super::sql::{Analytics, render};
use super::{Limits, QueryError};

fn is_interrupt(e: &rusqlite::Error) -> bool {
    e.sqlite_error_code() == Some(rusqlite::ErrorCode::OperationInterrupted)
}

/// Runs `f` with a watchdog that interrupts the statements of `conn` at `deadline`.
pub(super) fn with_deadline<T>(
    conn: &Connection,
    deadline: Instant,
    f: impl FnOnce() -> rusqlite::Result<T>,
) -> Result<T, QueryError> {
    let remaining = deadline.saturating_duration_since(Instant::now());
    if remaining.is_zero() {
        return Err(QueryError::Deadline);
    }
    let handle = conn.get_interrupt_handle();
    let (done, wait) = mpsc::channel::<()>();
    let watchdog = std::thread::spawn(move || {
        if let Err(mpsc::RecvTimeoutError::Timeout) = wait.recv_timeout(remaining) {
            handle.interrupt();
        }
    });
    let result = f();
    drop(done);
    #[expect(
        clippy::let_underscore_must_use,
        reason = "the watchdog only interrupts the query: its panic changes nothing in the result of the query, which is returned"
    )]
    let _ = watchdog.join();
    result.map_err(|e| {
        if is_interrupt(&e) {
            QueryError::Deadline
        } else {
            QueryError::Failed(Error::from(e))
        }
    })
}

fn key_val(v: SqlValue) -> KeyVal {
    match v {
        SqlValue::Null => KeyVal::Null,
        SqlValue::Integer(i) => KeyVal::Int(i),
        SqlValue::Text(s) => KeyVal::Text(s),
        SqlValue::Real(r) => KeyVal::Text(r.to_string()),
        SqlValue::Blob(_) => KeyVal::Null,
    }
}

/// Runs a checked plan: `keys.len()` key columns, then `aggs.len()` integer aggregates (`NULL`
/// sums are zero).
pub(super) fn grouped(
    conn: &Connection,
    plan: &QueryPlan,
    analytics: &Analytics,
    folds: Option<&crate::platform::ledger::folds::Folds<'_>>,
    limits: Limits,
) -> Result<Vec<Row>, QueryError> {
    let (sql, params) = render(plan, analytics, folds);
    #[cfg(any(test, feature = "test-stubs"))]
    super::trace::push(&sql, &params);
    let nk = plan.keys.len();
    let na = plan.aggs.len();
    let max_rows = limits.max_rows;
    let rows = with_deadline(conn, limits.deadline, || {
        let mut stmt = conn.prepare(&sql)?;
        let refs = params.refs();
        let mut rows = stmt.query(refs.as_slice())?;
        let mut out = Vec::new();
        while let Some(r) = rows.next()? {
            let mut keys = Vec::with_capacity(nk);
            for i in 0..nk {
                keys.push(key_val(r.get::<_, SqlValue>(i)?));
            }
            let mut vals = Vec::with_capacity(na);
            for i in 0..na {
                // saturate: SQL returns NULL for a sum over no values, and the sum of nothing is
                // zero
                vals.push(r.get::<_, Option<i64>>(nk + i)?.unwrap_or(0));
            }
            out.push(Row { keys, vals });
            if out.len() > max_rows {
                // Stop reading: the caller reports the limit.
                break;
            }
        }
        Ok(out)
    })?;
    if rows.len() > max_rows {
        return Err(QueryError::TooManyRows);
    }
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn a_long_query_is_interrupted_at_the_deadline() {
        let conn = Connection::open_in_memory().unwrap();
        let deadline = Instant::now() + Duration::from_millis(50);
        let started = Instant::now();
        let err = with_deadline(&conn, deadline, || {
            conn.query_row(
                "WITH RECURSIVE n(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM n) \
                 SELECT COUNT(*) FROM n",
                [],
                |r| r.get::<_, i64>(0),
            )
        })
        .unwrap_err();
        assert!(matches!(err, QueryError::Deadline), "{err:?}");
        assert!(started.elapsed() < Duration::from_secs(10));
        // The connection is usable afterwards.
        let one: i64 = conn
            .prepare_cached("SELECT 1")
            .unwrap()
            .query_row([], |r| r.get(0))
            .unwrap();
        assert_eq!(one, 1);
        // A deadline in the past fails immediately.
        let err = with_deadline(&conn, Instant::now(), || Ok(())).unwrap_err();
        assert!(matches!(err, QueryError::Deadline), "{err:?}");
    }
}
