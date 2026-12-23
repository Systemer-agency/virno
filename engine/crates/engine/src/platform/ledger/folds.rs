//! The only way to read the folds of the books. The deltas of a write wait in a buffer **of the
//! connection**, folded by the key of every fold, and go into the tables before anything can see
//! the tables without them.
//!
//! **Why the connection.** A reading context is a copy of its writer and does not see the writer's
//! state, and a nested call has its own `WriteCtx` on the same connection. The connection is the
//! only thing they share, so it keeps the rows of the books that are written but not yet in the
//! tables, just as it keeps the count of unsealed writes (`writer::changes`).
//!
//! **When the buffer goes into the tables** ([`flush`]): before a savepoint opens (`WriteCtx`
//! scopes, the nested transaction of a call, platform savepoints), before the connection is made
//! read-only (`posting::ReadOnlyWindow`), at the seal and the commit, and before a rebuild or a
//! clearing. Every reader of the folds flushes it too: a reader gets the tables only through
//! [`Folds`], whose only constructor ([`ReadCtx::folds`]) flushes. **When it is dropped**
//! ([`forget`]): on the rollback of a savepoint (every delta in the buffer was noted after the
//! latest savepoint opened, since opening one flushes, and so after the rolled-back savepoint
//! opened; SQLite's own rollback undoes what was flushed before), at the beginning of a transaction
//! (a transaction that ended without a seal was rolled back), and whenever the connection is found
//! outside a transaction.
//!
//! So there is no «the totals are current» flag, and nothing reads the books instead of the folds
//! inside a write transaction: a reader of a fold sees every row its connection sees. The
//! `fold-reads` lint (xtask) keeps the SQL of the fold tables in functions that hold a [`Folds`].

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};

use rusqlite::Connection;

use super::totals::{Fold, KeyVal, TotalDelta};
use crate::app::App;
use crate::ctx::ReadCtx;
use crate::error::Result;
use crate::platform::storage::Table;
use crate::platform::storage::tiers::DerivedKind;

/// One fold's sums waiting to be written to its table: key → values.
type Sums = BTreeMap<Vec<KeyVal>, Vec<i64>>;

/// The pending deltas of one connection, per fold of its app.
struct Pending {
    folds: Vec<(Table, Fold, Sums)>,
}

thread_local! {
    /// The buffer by connection (its address, like `writer::changes`).
    static PENDING: RefCell<HashMap<usize, Pending>> = RefCell::new(HashMap::new());
}

fn conn_key(conn: &Connection) -> usize {
    std::ptr::from_ref(conn).addr()
}

/// The folds of `app` with their tables.
fn folds_of(app: &App) -> Vec<(Table, Fold, Sums)> {
    app.derived()
        .iter()
        .filter_map(|d| match &d.derived.kind {
            DerivedKind::Fold(f) => Some((d.derived.tables[0], *f, Sums::new())),
            DerivedKind::Projection(_)
            | DerivedKind::Marks(_)
            | DerivedKind::Memo(_)
            | DerivedKind::Checkpoint(_) => None,
        })
        .collect()
}

/// Adds a row of the books written on `conn` (or deleted, with negated values) to the connection's
/// buffer, projecting it onto every fold of `app` immediately.
pub(crate) fn note(conn: &Connection, app: &App, delta: &TotalDelta) {
    let _perf = store::perf::span("folds:note");
    PENDING.with(|p| {
        let mut p = p.borrow_mut();
        let pending = p.entry(conn_key(conn)).or_insert_with(|| Pending {
            folds: folds_of(app),
        });
        for (_, fold, sums) in &mut pending.folds {
            let Some((key, values)) = fold.project(delta) else {
                continue;
            };
            let slot = sums.entry(key).or_insert_with(|| vec![0; values.len()]);
            for (s, v) in slot.iter_mut().zip(values) {
                *s += v;
            }
        }
    });
}

/// Writes the buffer of `conn` into the tables of the folds and empties it. Outside a transaction
/// the buffer belongs to one that ended without a seal (rolled back): it is dropped.
pub(crate) fn flush(conn: &Connection) -> Result<()> {
    let Some(pending) = PENDING.with(|p| p.borrow_mut().remove(&conn_key(conn))) else {
        return Ok(());
    };
    if conn.is_autocommit() {
        return Ok(());
    }
    let _perf = store::perf::span("folds:flush");
    for (table, fold, mut sums) in pending.folds {
        sums.retain(|_, v| v.iter().any(|x| *x != 0));
        if !sums.is_empty() {
            super::totals::upsert(conn, table, &fold, sums)?;
        }
    }
    Ok(())
}

/// Drops the buffer of `conn`: a savepoint rolled back, a transaction begun.
pub(crate) fn forget(conn: &Connection) {
    PENDING.with(|p| p.borrow_mut().remove(&conn_key(conn)));
}

/// A platform savepoint opened outside the `WriteCtx` scopes (the seeders, a reset, a rebuild, the
/// print samples). [`Savepoint::opening`], called before `SAVEPOINT`, writes the buffer into the
/// tables. [`Savepoint::kept`], called before the release, writes what the savepoint added. A
/// savepoint dropped without it (rolled back) drops the buffer.
#[must_use = "kept before the savepoint is released; dropped, the buffer of its rollback is dropped"]
pub struct Savepoint {
    /// The connection (its address: the guard does not borrow it, the savepoint does).
    key: usize,
    kept: bool,
}

impl Savepoint {
    /// Before the savepoint of `conn` opens.
    pub fn opening(conn: &Connection) -> Result<Self> {
        flush(conn)?;
        Ok(Savepoint {
            key: conn_key(conn),
            kept: false,
        })
    }

    /// Before the savepoint of `conn` is released.
    pub fn kept(mut self, conn: &Connection) -> Result<()> {
        debug_assert_eq!(self.key, conn_key(conn), "the guard of another connection");
        self.kept = true;
        flush(conn)
    }
}

impl Drop for Savepoint {
    fn drop(&mut self) {
        if !self.kept {
            PENDING.with(|p| p.borrow_mut().remove(&self.key));
        }
    }
}

/// Whether `conn` has deltas not in the tables yet (tests).
#[cfg(test)]
pub(crate) fn pending(conn: &Connection) -> bool {
    PENDING.with(|p| p.borrow().contains_key(&conn_key(conn)))
}

/// The fold tables, up to date with every row the connection sees ([`ReadCtx::folds`]). Outside a
/// transaction it holds its own read transaction for its lifetime, so all statements of one reading
/// see the same state of the books.
pub struct Folds<'c> {
    conn: &'c Connection,
    began: bool,
}

impl<'c> Folds<'c> {
    /// The connection to read the tables of the folds by.
    pub(crate) fn conn(&self) -> &'c Connection {
        self.conn
    }
}

impl Drop for Folds<'_> {
    fn drop(&mut self) {
        if self.began
            && let Err(e) = self.conn.execute_batch("ROLLBACK")
        {
            tracing::warn!("читання згорток не закрило свою транзакцію: {e}");
        }
    }
}

impl<'a> ReadCtx<'a> {
    /// The folds of the books, including every row this connection sees: the connection's buffer
    /// goes into the tables first (see the module documentation). This is the only way to the fold
    /// tables (lint `fold-reads`).
    pub(crate) fn folds(&self) -> Result<Folds<'a>> {
        let conn = self.conn();
        if conn.is_autocommit() {
            forget(conn);
            conn.execute_batch("BEGIN")?;
            return Ok(Folds { conn, began: true });
        }
        flush(conn)?;
        Ok(Folds { conn, began: false })
    }
}
