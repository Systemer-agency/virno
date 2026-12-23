//! The verdict store: the only code that writes `drv_core_closing_verdicts`,
//! `drv_core_document_verdicts` and `drv_core_read_memos` (lint `writer-sql`, `writer: Derived` of
//! their `table!`), and the buffer of what reads remembered (rules П-1…П-6).
//!
//! * **П-1.** A read writes nothing: it remembers ([`remember`]) inside the scope of its snapshot,
//!   which the dispatcher opens ([`reading`], `CallTx::scope` of `Lock::Snapshot` at the top
//!   level). Outside such a scope (a dry run, a writer transaction, a nested call, a context the
//!   platform made itself) there is no buffer, and a verdict is not kept.
//! * **П-2.** The dispatcher flushes the buffer after the read has ended. On a connection that may
//!   write (a single process, the tests, the runner of the accounting scenarios, the CLI) it does
//!   so at once in a short separate transaction; on a server read connection (`query_only`) the
//!   server takes the buffer ([`take_remembered`]) and flushes it as a write «if free»
//!   (`BasePool::try_write`).
//! * **П-3.** If busy, the flush is skipped: the next read computes the verdict again.
//! * **П-4.** Monotone: a stored verdict is replaced only by one with a larger stamp, from another
//!   build, or for a newer version of the document or other arguments of the read, and only a stamp
//!   at or above the floor is kept (a verdict computed before a clearing and flushed after it is
//!   not taken).
//! * **П-5.** The answer of a read never depends on whether the flush succeeded.
//! * **П-6.** Only verdicts are written this way; derived data that a write depends on are kept by
//!   the writer within its transaction.

use std::cell::RefCell;

use kernel::Id;
use rusqlite::Connection;

use super::Stamp;
use crate::error::Result;
use crate::platform::storage::tables;
use crate::platform::write_guard::platform_write;

/// The maximum number of verdicts one read keeps (enough for a read of every closed month of a year
/// and a page of documents).
const MAX_REMEMBERED: usize = 256;

/// The inputs of a closed month as computed now (`drv_core_closing_verdicts`): what the month
/// status compares with its closing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClosingVerdict {
    pub org: Id,
    /// `YYYY-MM`.
    pub period: String,
    pub stamp: Stamp,
    /// The inputs read ([`super::inputs_json`]).
    pub inputs: String,
    /// The regulated fingerprint of the inputs without the norms.
    pub regulated: String,
    /// The full one.
    pub full: String,
    /// The ledger row digests by section, JSON (`fingerprint::LedgerDigests`): when the rest is
    /// computed again, the fingerprints are composed from them without reading the ledger.
    pub ledger: String,
    /// The cards the entries of the month refer to, `[[catalog, id], …]`.
    pub card_refs: String,
    /// The month's norms as they are now, JSON (`fingerprint::NormPart`).
    pub norms: String,
}

/// The judgement of a saved version of a document (`drv_core_document_verdicts`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocumentVerdict {
    pub doc: Id,
    pub version: i64,
    pub org: Id,
    pub stamp: Stamp,
    pub inputs: String,
    /// The judgement, JSON (`DocJudgement`).
    pub result: String,
}

/// A remembered read (`drv_core_read_memos`, [`super::memo`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadMemo {
    pub org: Id,
    /// The kind of the computation ([`super::memo::MemoKind`]).
    pub kind: String,
    /// JSON: what is computed.
    pub slot: String,
    /// JSON: what decides whether the value still answers (the business date).
    pub args: String,
    pub stamp: Stamp,
    pub inputs: String,
    /// JSON: the value.
    pub result: String,
}

/// A verdict to keep.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Remembered {
    Closing(ClosingVerdict),
    Document(DocumentVerdict),
    Read(ReadMemo),
}

thread_local! {
    /// The buffers of the snapshot reads open on this thread: (connection, verdicts).
    static OPEN: RefCell<Vec<(usize, Vec<Remembered>)>> = const { RefCell::new(Vec::new()) };
    /// What ended reads on a read connection left for the server to flush.
    static OUTBOX: RefCell<Vec<(usize, Vec<Remembered>)>> = const { RefCell::new(Vec::new()) };
}

fn key(conn: &Connection) -> usize {
    std::ptr::from_ref(conn).addr()
}

/// The scope of a snapshot read on `conn`: what `f` remembers is returned with its value.
pub(crate) fn reading<R>(conn: &Connection, f: impl FnOnce() -> R) -> (R, Vec<Remembered>) {
    let k = key(conn);
    OPEN.with(|o| o.borrow_mut().push((k, Vec::new())));
    #[repr(transparent)]
    struct Close(usize);
    impl Drop for Close {
        fn drop(&mut self) {
            OPEN.with(|o| {
                let mut o = o.borrow_mut();
                if let Some(i) = o.iter().rposition(|(k, _)| *k == self.0) {
                    o.remove(i);
                }
            });
        }
    }
    let close = Close(k);
    let value = f();
    let kept = OPEN.with(|o| {
        let mut o = o.borrow_mut();
        o.iter()
            .rposition(|(c, _)| *c == k)
            .map(|i| o.remove(i).1)
            // saturate: with no buffer open on the connection, nothing was remembered
            .unwrap_or_default()
    });
    drop(close);
    (value, kept)
}

/// Puts `verdict` into the buffer of the snapshot read open on `conn`; if none is open, drops it.
pub(crate) fn remember(conn: &Connection, verdict: Remembered) {
    let k = key(conn);
    OPEN.with(|o| {
        if let Some((_, buf)) = o.borrow_mut().iter_mut().rev().find(|(c, _)| *c == k)
            && buf.len() < MAX_REMEMBERED
        {
            buf.push(verdict);
        }
    });
}

/// Leaves the `verdicts` of a finished read on the read connection `conn` for the server.
pub(crate) fn leave(conn: &Connection, verdicts: Vec<Remembered>) {
    if verdicts.is_empty() {
        return;
    }
    let k = key(conn);
    OUTBOX.with(|o| {
        let mut o = o.borrow_mut();
        // One call per connection at a time: what an earlier call left and nobody took is stale.
        o.retain(|(c, _)| *c != k);
        o.push((k, verdicts));
    });
}

/// What the last read on `conn` remembered and left for its caller to flush (the server, after
/// `App::call_as_later` on a read connection): taken once.
pub fn take_remembered(conn: &Connection) -> Vec<Remembered> {
    let k = key(conn);
    OUTBOX.with(|o| {
        let mut o = o.borrow_mut();
        o.iter()
            .position(|(c, _)| *c == k)
            .map(|i| o.remove(i).1)
            // saturate: with no buffer open on the connection, nothing was remembered
            .unwrap_or_default()
    })
}

/// Writes `verdicts` on `conn` (a connection that may write, outside a transaction or inside the
/// caller's), each with a monotone upsert (П-4). Used by the server's service write and by the
/// flush in a single process.
pub fn flush_remembered(conn: &Connection, verdicts: &[Remembered]) -> Result<()> {
    if verdicts.is_empty() || !table_ready(conn)? {
        return Ok(());
    }
    // A database being upgraded may not have the read memo table yet.
    let reads = store::table_exists(conn, tables::READ_MEMOS)?;
    for v in verdicts {
        match v {
            Remembered::Closing(c) => put_closing(conn, c)?,
            Remembered::Document(d) => put_document(conn, d)?,
            Remembered::Read(r) if reads => put_read(conn, r)?,
            Remembered::Read(_) => {}
        }
    }
    Ok(())
}

/// Whether the database has the verdict and counter tables (a database being upgraded may not have
/// them yet).
fn table_ready(conn: &Connection) -> Result<bool> {
    Ok(store::table_exists(conn, tables::CLOSING_VERDICTS)?
        && store::table_exists(conn, tables::DOCUMENT_VERDICTS)?
        && seq_exists(conn)?)
}

pub(super) fn seq_exists(conn: &Connection) -> Result<bool> {
    Ok(store::table_exists(conn, tables::CHANGE_SEQ)?
        && store::table_exists(conn, tables::CHANGE_MARKS)?)
}

/// The condition of П-4 on the stamp `?s_org`/`?s_global` of the row of `org` (`?org`): it must be
/// at or above both floors.
const ABOVE_FLOOR: &str = "?3 >= coalesce((SELECT seq FROM drv_core_change_marks
                   WHERE org_id = ?1 AND class = '@floor' AND period = '0000-00'), 0)
           AND ?4 >= coalesce((SELECT seq FROM drv_core_change_marks
                   WHERE org_id = '' AND class = '@floor' AND period = '0000-00'), 0)";

pub(crate) fn put_closing(conn: &Connection, v: &ClosingVerdict) -> Result<()> {
    let sql = format!(
        "INSERT INTO drv_core_closing_verdicts(org_id, period, seq_org, seq_global, inputs,
                regulated, full, ledger, card_refs, norms, build)
         SELECT ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11 WHERE {ABOVE_FLOOR}
         ON CONFLICT(org_id, period) DO UPDATE SET
           seq_org = excluded.seq_org, seq_global = excluded.seq_global,
           inputs = excluded.inputs, regulated = excluded.regulated, full = excluded.full,
           ledger = excluded.ledger, card_refs = excluded.card_refs, norms = excluded.norms,
           build = excluded.build
         WHERE excluded.build <> build
            OR excluded.seq_org > seq_org
            OR (excluded.seq_org = seq_org AND excluded.seq_global > seq_global)"
    );
    platform_write(|| {
        conn.prepare_cached(&sql)?.execute(rusqlite::params![
            v.org,
            v.period,
            v.stamp.org.get(),
            v.stamp.global.get(),
            v.inputs,
            v.regulated,
            v.full,
            v.ledger,
            v.card_refs,
            v.norms,
            v.stamp.build.stored(),
        ])
    })?;
    Ok(())
}

pub(crate) fn put_document(conn: &Connection, v: &DocumentVerdict) -> Result<()> {
    let sql = format!(
        "INSERT INTO drv_core_document_verdicts(doc_id, doc_version, org_id, seq_org, seq_global,
                inputs, result, build)
         SELECT ?2, ?5, ?1, ?3, ?4, ?6, ?7, ?8 WHERE {ABOVE_FLOOR}
         ON CONFLICT(doc_id) DO UPDATE SET
           doc_version = excluded.doc_version, org_id = excluded.org_id,
           seq_org = excluded.seq_org, seq_global = excluded.seq_global,
           inputs = excluded.inputs, result = excluded.result, build = excluded.build
         WHERE excluded.build <> build
            OR excluded.doc_version > doc_version
            OR (excluded.doc_version = doc_version AND (excluded.seq_org > seq_org
                OR (excluded.seq_org = seq_org AND excluded.seq_global > seq_global)))"
    );
    platform_write(|| {
        conn.prepare_cached(&sql)?.execute(rusqlite::params![
            v.org,
            v.doc,
            v.stamp.org.get(),
            v.stamp.global.get(),
            v.version,
            v.inputs,
            v.result,
            v.stamp.build.stored(),
        ])
    })?;
    Ok(())
}

/// Upserts a remembered read monotonically (П-4): a stored one is replaced only by one of another
/// build, with other arguments (another business date), or with a larger stamp.
pub(crate) fn put_read(conn: &Connection, v: &ReadMemo) -> Result<()> {
    let sql = format!(
        "INSERT INTO drv_core_read_memos(org_id, kind, slot, args, seq_org, seq_global, build,
                inputs, result)
         SELECT ?1, ?2, ?5, ?6, ?3, ?4, ?7, ?8, ?9 WHERE {ABOVE_FLOOR}
         ON CONFLICT(org_id, kind, slot) DO UPDATE SET
           args = excluded.args, seq_org = excluded.seq_org, seq_global = excluded.seq_global,
           build = excluded.build, inputs = excluded.inputs, result = excluded.result
         WHERE excluded.build <> build
            OR excluded.args <> args
            OR excluded.seq_org > seq_org
            OR (excluded.seq_org = seq_org AND excluded.seq_global > seq_global)"
    );
    platform_write(|| {
        conn.prepare_cached(&sql)?.execute(rusqlite::params![
            v.org,
            v.kind,
            v.stamp.org.get(),
            v.stamp.global.get(),
            v.slot,
            v.args,
            v.stamp.build.stored(),
            v.inputs,
            v.result,
        ])
    })?;
    Ok(())
}
