//! The transaction of one call (see the module docs of [`super`]) and what it commits.
//!
//! A call transaction is opened only inside [`CallTx::scope`], whose body is generic over the
//! transaction's lifetime `'id` (`for<'id>`): `'id` is an invariant brand that nobody chooses
//! ([`Brand`]), so the values of two transactions alive at the same time (two databases in one use
//! case of the server, a nested savepoint) have different types. The body ends the transaction with
//! [`CallTx::commit`], which takes only the [`Sealed<'id>`] proof of **this** transaction (given
//! only by `seal::finish`, after the calculators, the rules of the books, the stored response, the
//! journal and the feed), or with [`CallTx::rollback_with`]; an error rolls it back too. Service
//! writes have a separate transaction (`service::ServiceTx`), which neither takes nor gives a
//! `Sealed`.

// All steps of the dispatcher stay at one level of abstraction.
#![deny(clippy::too_many_lines, clippy::cognitive_complexity)]

use std::marker::PhantomData;

use rusqlite::{Connection, Savepoint, Transaction, TransactionBehavior};

use super::plan::Lock;
use super::seal::Sealed;
use crate::ctx::Change;
use crate::error::{Error, Result};
use crate::platform::writers::Rank;

/// What a committed call answers: its result and the changes it made.
pub type Called = (serde_json::Value, Vec<Change>);

/// The brand of one transaction: an invariant lifetime (`'id` neither shrinks nor grows), so a
/// value branded by one transaction never counts as another's.
#[derive(Debug, Clone, Copy)]
pub(super) struct Brand<'id>(PhantomData<fn(&'id ()) -> &'id ()>);

/// A transaction at the top level (`BEGIN IMMEDIATE` for a writing call, deferred for a read), or a
/// savepoint inside an open transaction.
pub(super) enum Inner<'c> {
    Top(Transaction<'c>),
    Nested(Savepoint<'c>),
}

impl<'c> Inner<'c> {
    pub(super) fn begin(conn: &'c mut Connection, lock: Lock) -> Result<Self> {
        if conn.is_autocommit() {
            // An earlier transaction of the connection ended without a seal (rolled back), so none
            // of its writes to the books remain (`ledger::writer::changes::books_unsealed`).
            crate::platform::ledger::writer::changes::forget_unsealed(conn);
            crate::platform::ledger::folds::forget(conn);
            // What an earlier transaction of the connection changed in the chart is now committed
            // or gone (the key of the chart cache, `ledger::accounts`).
            crate::platform::ledger::accounts::forget_chart_edits(conn);
            let (behavior, _waiting) = match lock {
                // A writer waits for the file lock in its `BEGIN IMMEDIATE`, and a trial yields to
                // it (`platform::writers`); a trial waiting there stops only a trial of a lower
                // rank.
                Lock::Write => (
                    TransactionBehavior::Immediate,
                    Some(crate::platform::writers::waiting_on(conn, Rank::Write)),
                ),
                Lock::Trial(rank) => (
                    TransactionBehavior::Immediate,
                    Some(crate::platform::writers::waiting_on(conn, rank)),
                ),
                Lock::Snapshot => (TransactionBehavior::Deferred, None),
            };
            Ok(Inner::Top(conn.transaction_with_behavior(behavior)?))
        } else {
            // A rollback of the nested call drops just the buffer of the folds (`ledger::folds`).
            crate::platform::ledger::folds::flush(conn)?;
            Ok(Inner::Nested(conn.savepoint()?))
        }
    }

    /// Commits, first writing to the tables whatever the fold buffer still holds (noted after the
    /// seal; `ledger::folds`).
    pub(super) fn commit(self) -> Result<()> {
        crate::platform::ledger::folds::flush(self.conn())?;
        Ok(match self {
            Inner::Top(tx) => tx.commit(),
            Inner::Nested(sp) => sp.commit(),
        }?)
    }

    /// Rolls back everything (`finish` reports a failed rollback).
    pub(super) fn finish(self) -> rusqlite::Result<()> {
        crate::platform::ledger::folds::forget(self.conn());
        match self {
            Inner::Top(tx) => tx.finish(),
            Inner::Nested(sp) => sp.finish(),
        }
    }

    pub(super) fn conn(&self) -> &Connection {
        match self {
            Inner::Top(tx) => tx,
            Inner::Nested(sp) => sp,
        }
    }
}

/// The transaction of one call, branded `'id` ([`CallTx::scope`]).
pub struct CallTx<'id> {
    inner: Inner<'id>,
    brand: Brand<'id>,
}

/// How the body of [`CallTx::scope`] ends its transaction: made only by [`CallTx::commit`] and
/// [`CallTx::rollback_with`] of that transaction.
pub struct Ending<'id, R> {
    commit: bool,
    value: R,
    _brand: Brand<'id>,
}

impl CallTx<'_> {
    /// Opens a call transaction with `lock` and runs `body` in it. The body ends it with
    /// [`CallTx::commit`] or [`CallTx::rollback_with`]; an error from the body rolls it back. If a
    /// rollback fails, that failure is the error.
    pub fn scope<R>(
        conn: &mut Connection,
        lock: Lock,
        body: impl for<'id> FnOnce(&CallTx<'id>) -> Result<Ending<'id, R>>,
    ) -> Result<R> {
        // The transaction lives in this block: the connection is free again for the flush after it.
        let (out, remembered) = {
            let tx = CallTx {
                inner: Inner::begin(conn, lock)?,
                brand: Brand(PhantomData),
            };
            // No commit while the body runs: if SQLite rolled the transaction back by itself, the
            // next statements of the call would run in autocommit, each one a separate commit. The
            // commit hook turns each into a rollback, so the statement fails. The commit of the
            // call comes after the guard.
            let no_commit = store::profile::forbid_commits(tx.inner.conn());
            // A top-level snapshot read may remember the verdicts it computed
            // (`platform::verdict::store`). Nothing else has a buffer for them: not a dry run, a
            // write or a nested call.
            let snapshot = lock == Lock::Snapshot && matches!(tx.inner, Inner::Top(_));
            let (ended, mut remembered) = if snapshot {
                crate::platform::verdict::store::reading(tx.inner.conn(), || body(&tx))
            } else {
                (body(&tx), Vec::new())
            };
            // A snapshot that wrote (a query that wrote inside its probe, rolled back) judged a
            // state that is gone.
            if snapshot && tx.wrote_main() {
                remembered.clear();
            }
            drop(no_commit);
            let out = match ended {
                Ok(Ending {
                    commit: true,
                    value,
                    ..
                }) => {
                    let _perf = store::perf::span("call:commit");
                    tx.inner.commit()?;
                    Ok(value)
                }
                Ok(Ending {
                    commit: false,
                    value,
                    ..
                }) => {
                    tx.inner.finish()?;
                    Ok(value)
                }
                Err(e) => {
                    // Dropping the savepoint rolls it back (`finish` reports a failed rollback).
                    tx.inner.finish()?;
                    Err(e)
                }
            };
            (out, remembered)
        };
        keep_remembered(conn, remembered);
        out
    }
}

/// Handles what a snapshot read remembered, after its transaction ended. On a read connection of
/// the server (`query_only`) it is left for the server to flush «if free»
/// (`platform::verdict::store::take_remembered`); on a connection that may write it is flushed
/// immediately in a short separate transaction, skipped if the database is busy. A failure changes
/// no response.
fn keep_remembered(conn: &mut Connection, remembered: Vec<crate::platform::verdict::Remembered>) {
    if remembered.is_empty() {
        return;
    }
    match store::profile::is_query_only(conn) {
        Ok(true) => crate::platform::verdict::store::leave(conn, remembered),
        Ok(false) if conn.is_autocommit() => {
            // A transaction begins, so what the fold buffer holds belongs to one that has ended.
            crate::platform::ledger::folds::forget(conn);
            let flushed = conn
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .map_err(Error::from)
                .and_then(|tx| {
                    crate::platform::verdict::flush_remembered(&tx, &remembered)?;
                    tx.commit()?;
                    Ok(())
                });
            if let Err(e) = flushed {
                tracing::debug!(error = %e, "the remembered verdicts are not kept: busy or failed");
            }
        }
        Ok(false) => {}
        Err(e) => tracing::debug!(error = %e, "the remembered verdicts are not kept"),
    }
}

impl<'id> CallTx<'id> {
    /// Commits the call: only with the proof that everything of the call was done
    /// ([`Sealed`] of this transaction).
    pub fn commit(&self, sealed: Sealed<'id>) -> Ending<'id, Called> {
        Ending {
            commit: true,
            value: sealed.into_answer(),
            _brand: self.brand,
        }
    }

    /// Rolls back everything of the call and answers `value` (a dry run, the stored answer of a
    /// repeat).
    pub fn rollback_with<R>(&self, value: R) -> Ending<'id, R> {
        Ending {
            commit: false,
            value,
            _brand: self.brand,
        }
    }

    /// This transaction's brand, for the proofs of its steps.
    pub(super) fn brand(&self) -> Brand<'id> {
        self.brand
    }

    /// A read of a snapshot must not write (a [`crate::usecase::Query`]; what rebuilds what it
    /// checks is a [`crate::usecase::Trial`]): with the debug assertions (the tests) a query that
    /// wrote is an error.
    pub(super) fn check_snapshot(&self, lock: Lock, method: &str) -> Result<()> {
        let snapshot_read = lock == Lock::Snapshot && matches!(self.inner, Inner::Top(_));
        if snapshot_read && self.wrote_main() {
            tracing::error!(method, "a query wrote inside its probe: make it a Trial");
            // The tests run with debug assertions, so a new method like this fails every test that
            // calls it until it is made a trial read.
            if cfg!(debug_assertions) {
                return Err(Error::internal(format!(
                    "метод читання «{method}» пише без блокування запису: зробіть його пробним методом (Trial)"
                )));
            }
        }
        Ok(())
    }

    /// Whether the transaction has written to the main database (holds its write lock), even if the
    /// writes have since been rolled back to a savepoint.
    fn wrote_main(&self) -> bool {
        matches!(
            self.transaction_state(Some(rusqlite::MAIN_DB)),
            Ok(rusqlite::TransactionState::Write)
        )
    }
}

impl std::ops::Deref for CallTx<'_> {
    type Target = Connection;

    fn deref(&self) -> &Connection {
        self.inner.conn()
    }
}
