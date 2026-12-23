//! Records the queries that plans render to (tests only: `cfg(test)` or the feature `test-stubs`):
//! the SQL text and its parameters, in the order they reach the database. A golden file of queries
//! is written from this log, so a change in the query layer that alters even a byte of a query is
//! noticed.

use std::cell::{Cell, RefCell};

use rusqlite::ToSql;
use rusqlite::types::{ToSqlOutput, ValueRef};

use crate::platform::ledger::registers::SqlParams;

/// A query sent to the database: its text and its parameters (`NULL`, a number, a quoted text).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Traced {
    pub sql: String,
    pub params: Vec<String>,
}

thread_local! {
    /// Whether a recording is on.
    static ON: Cell<bool> = const { Cell::new(false) };
    static LOG: RefCell<Vec<Traced>> = const { RefCell::new(Vec::new()) };
}

/// Runs `f` and returns the queries it sent on this thread.
pub fn record<R>(f: impl FnOnce() -> R) -> (R, Vec<Traced>) {
    let was_on = ON.with(|on| on.replace(true));
    let outer = LOG.with(|l| l.replace(Vec::new()));
    let r = f();
    let log = LOG.with(|l| l.replace(outer));
    ON.with(|on| on.set(was_on));
    (r, log)
}

/// The SQL text of a plan and the number of its parameters, without running it: the property tests
/// of a caller compare the texts of the plans it makes. The analytics is left unresolved: no
/// account has a type at a position, and none derives it.
pub fn rendered(plan: &super::QueryPlan) -> (String, usize) {
    let (sql, params) = super::sql::render(plan, &super::sql::Analytics::default(), None);
    (sql, params.values.len())
}

/// Records a query when a recording is on.
pub(crate) fn push(sql: &str, params: &SqlParams) {
    if !ON.with(Cell::get) {
        return;
    }
    LOG.with(|l| {
        l.borrow_mut().push(Traced {
            sql: sql.to_string(),
            params: params.values.iter().map(|p| text(p.as_ref())).collect(),
        });
    });
}

fn value_ref(v: ValueRef<'_>) -> String {
    match v {
        ValueRef::Null => "NULL".to_string(),
        ValueRef::Integer(i) => i.to_string(),
        ValueRef::Real(r) => format!("{r:?}"),
        ValueRef::Text(t) => format!("{:?}", String::from_utf8_lossy(t)),
        ValueRef::Blob(b) => format!("<blob {}>", b.len()),
    }
}

fn text(p: &dyn ToSql) -> String {
    match p.to_sql() {
        Ok(ToSqlOutput::Borrowed(v)) => value_ref(v),
        Ok(ToSqlOutput::Owned(v)) => value_ref(ValueRef::from(&v)),
        // `ToSqlOutput` is `non_exhaustive`: the other forms (zero blobs, pointers) are never
        // parameters of a plan
        Ok(other) => format!("<{other:?}>"),
        Err(e) => format!("<{e}>"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::types::Value;

    #[test]
    fn a_recording_keeps_the_queries_of_its_thread() {
        let mut p = SqlParams::new();
        p.push("x".to_string());
        p.push(5i64);
        p.push(Value::Null);
        push("SELECT 0", &p);
        let ((), log) = record(|| push("SELECT 1", &p));
        assert_eq!(
            log,
            vec![Traced {
                sql: "SELECT 1".into(),
                params: vec!["\"x\"".into(), "5".into(), "NULL".into()],
            }]
        );
    }
}
