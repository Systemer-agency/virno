//! Sealing the changes (stage 9 of the commit): the change counter and the marks, the proof
//! [`Sealed`] and what runs after it ([`WriteCtx::after_seal`]).
//!
//! **A counter per seal.** For every scope with a change (an organization, `''` for the database)
//! the seal raises `sys_core_change_seq` by one, once per seal, so nested calls that seal several
//! times in one SQLite transaction get several values (the test
//! `nested_calltx_seal_each_raises_counter`).
//!
//! **The marks «the highest counter up to the end of a month».** For every class and month of a
//! change, the row `(org, class, month)` of `drv_core_change_marks` gets the new value, and so does
//! every later month of the class (`period > month`). So the class row with the greatest
//! `period ≤ P` holds the highest counter of the class's changes dated up to the end of `P`, and
//! the row with the greatest `period` holds the class's highest (invariant
//! `max_to_month_invariant`). The counter never goes back, and the marks are never deleted row by
//! row: clearing the derived data raises every counter and writes the floor ([`raise_floor`]), so a
//! verdict stamped below it is not taken.
//!
//! **After the seal.** The verdicts are computed from the final data and stamped with this seal:
//! [`WriteCtx::after_seal`] queues them, and the seal runs them with [`Sealed`]. A change noted
//! after the seal is an error (it would not move the counter that the verdict is stamped with).

use std::collections::BTreeMap;

use kernel::Id;
use rusqlite::Connection;

use super::changes::{FLOOR, InputClass, Mark, START_PERIOD, Scope, Seq, TxChanges};
use crate::ctx::{ReadCtx, WriteCtx};
use crate::error::{Error, Result};
use crate::platform::write_guard::platform_write;

/// Proof that the changes of a transaction were sealed: the value of the counter of every scope the
/// seal raised. Only the seal creates it, and it is neither `Clone` nor `Default`: a verdict
/// computed after it is stamped with these values.
#[derive(Debug)]
pub struct Sealed {
    seq: BTreeMap<Scope, Seq>,
    /// The changes this seal took, in the order they were noted.
    marks: Vec<Mark>,
}

/// A place in the changes of a transaction ([`WriteCtx::changes_point`]): what a function queued
/// after the seal computed from the data before the changes noted after it
/// ([`Sealed::changes_after`]).
#[derive(Debug, Clone, Copy)]
#[repr(transparent)]
pub struct ChangesPoint(usize);

impl Sealed {
    /// The value to which this seal raised the counter of `scope`; `None` if the seal did not touch
    /// it.
    pub fn seq(&self, scope: &Scope) -> Option<Seq> {
        self.seq.get(scope).copied()
    }

    /// The value to which this seal raised the counter of the organization `org`.
    pub fn of_org(&self, org: &Id) -> Option<Seq> {
        self.seq(&Scope::Org(*org))
    }

    /// The value to which this seal raised the counter of the database (`''`).
    pub fn global(&self) -> Option<Seq> {
        self.seq(&Scope::Global)
    }

    /// Every scope the seal raised, with its value.
    pub fn scopes(&self) -> impl Iterator<Item = (&Scope, &Seq)> {
        self.seq.iter()
    }

    /// Whether the seal raised nothing (the transaction changed no input).
    pub fn is_empty(&self) -> bool {
        self.seq.is_empty()
    }

    /// The changes this seal took that were noted after `point`. A verdict computed at `point` and
    /// kept after the seal is stamped past them, so it must not have read their classes
    /// (`platform::verdict::touched_by`).
    pub fn changes_after(&self, point: ChangesPoint) -> &[Mark] {
        // saturate: a point past the marks of this seal (taken in a later part of the
        // transaction) has no change after it
        self.marks.get(point.0..).unwrap_or(&[])
    }
}

/// The context for what runs after the seal: the reading context of the sealed transaction. It
/// notes no change (it has no writer); a verdict is written through the store of the verdicts with
/// its connection.
pub struct SealedCtx<'c, 'a> {
    ctx: &'c WriteCtx<'a>,
}

impl<'a> SealedCtx<'_, 'a> {
    /// The reading context of the sealed transaction: the data are final.
    pub fn read(&self) -> ReadCtx<'a> {
        self.ctx.read()
    }

    /// The transaction's connection, for the store of the verdicts.
    pub(crate) fn conn(&self) -> &'a Connection {
        self.ctx.conn()
    }

    /// The counters of `org` and of the global scope after the seal, and the build of the
    /// program: the stamp of a verdict computed in this transaction.
    pub fn stamp(&self, org: &Id) -> Result<crate::platform::verdict::Stamp> {
        crate::platform::verdict::Stamp::now(self.ctx.app(), self.conn(), org)
    }

    /// Keeps a verdict computed in this transaction (`platform::verdict`). This is the only way a
    /// transaction of the writer stores one: after its seal, so the stamp misses nothing that the
    /// transaction changes later.
    pub fn verdict(&self, v: crate::platform::verdict::Remembered) -> Result<()> {
        crate::platform::verdict::flush_remembered(self.conn(), std::slice::from_ref(&v))
    }
}

/// A function queued to run after the seal ([`WriteCtx::after_seal`]).
pub type AfterSeal = Box<dyn for<'c, 'a> FnOnce(&SealedCtx<'c, 'a>, &Sealed) -> Result<()>>;

impl WriteCtx<'_> {
    /// Queues `f` to run after the seal of this transaction with its proof (a verdict on a month
    /// closing or on a document): the data it reads are final and the stamp is the counter of this
    /// seal. A rolled back savepoint or dry run drops what it queued.
    pub fn after_seal(
        &mut self,
        f: impl for<'c, 'a> FnOnce(&SealedCtx<'c, 'a>, &Sealed) -> Result<()> + 'static,
    ) {
        self.integrity_state().ledger.after_seal.push(Box::new(f));
    }

    /// The events of this transaction since the last seal: whether the books were written, what
    /// changed.
    pub fn tx_changes(&self) -> &TxChanges {
        &self.integrity.ledger.changes
    }

    /// The current position in the changes of this transaction ([`Sealed::changes_after`]).
    pub fn changes_point(&self) -> ChangesPoint {
        ChangesPoint(self.tx_changes().marks().len())
    }

    /// The events of this transaction, for noting a change (the writers of the core).
    pub(crate) fn tx_changes_mut(&mut self) -> &mut TxChanges {
        // A kept verdict is not taken in this transaction until its seal (`changes_unsealed`).
        let conn = self.conn();
        let changes = &mut self.integrity_state().ledger.changes;
        changes.hold_pending(conn);
        changes
    }

    /// Notes a write of the book rows of `org` dated `from`: the entries (`Entries`) or the
    /// movements of a register (`Movements(register)`). For the writer of the books only.
    pub(in crate::platform::ledger) fn note_books(
        &mut self,
        org: &Id,
        class: InputClass,
        from: super::changes::ChangeFrom,
    ) -> Result<()> {
        let conn = self.conn();
        self.integrity_state()
            .ledger
            .changes
            .note_books(conn, org, class, from);
        Ok(())
    }

    /// Stage 9 of the commit, after the totals: raises the counter of every scope the changes
    /// touched and the marks of their classes and months, then runs the queued functions
    /// ([`WriteCtx::after_seal`]) with the proof.
    pub(crate) fn seal_changes(
        &mut self,
        mut changes: TxChanges,
        after: Vec<AfterSeal>,
    ) -> Result<Sealed> {
        let sealed = Sealed {
            seq: flush_changes(self.conn(), &changes)?,
            marks: changes.marks().to_vec(),
        };
        changes.sealed(self.conn());
        let cx = SealedCtx { ctx: self };
        for f in after {
            f(&cx, &sealed)?;
        }
        if !self.integrity.ledger.changes.is_empty() {
            return Err(Error::internal(
                "зміну відмічено після печатки транзакції: вердикт, порахований після неї, не побачив би її",
            ));
        }
        Ok(sealed)
    }
}

/// Raises the counters and marks for `changes` (see the module documentation) and returns the
/// counter value of every raised scope.
fn flush_changes(conn: &Connection, changes: &TxChanges) -> Result<BTreeMap<Scope, Seq>> {
    let folded = changes.folded();
    let mut seq = BTreeMap::new();
    for (scope, _) in folded.keys() {
        if seq.contains_key(scope) {
            continue;
        }
        seq.insert(*scope, raise(conn, scope)?);
    }
    for ((scope, class), from) in &folded {
        let value = seq[scope];
        mark(conn, scope, class, &from.period(), value)?;
    }
    Ok(seq)
}

/// Sets the counter of `scope` to `seq + 1` (a new scope starts at 1).
fn raise(conn: &Connection, scope: &Scope) -> Result<Seq> {
    let v: i64 = platform_write(|| {
        conn.prepare(
            "INSERT INTO sys_core_change_seq(org_id, seq) VALUES (?1, 1)
             ON CONFLICT(org_id) DO UPDATE SET seq = seq + 1
             RETURNING seq",
        )?
        .query_row([scope.key()], |r| r.get(0))
    })?;
    Ok(Seq::from_stored(v))
}

/// Sets the marks of `class` in `scope` from the month `period` on to `value`.
fn mark(
    conn: &Connection,
    scope: &Scope,
    class: &InputClass,
    period: &str,
    value: Seq,
) -> Result<()> {
    let (org, class) = (scope.key(), class.code());
    platform_write(|| -> rusqlite::Result<()> {
        conn.prepare(
            "INSERT INTO drv_core_change_marks(org_id, class, period, seq) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(org_id, class, period) DO UPDATE SET seq = excluded.seq",
        )?
        .execute(rusqlite::params![org, class, period, value.get()])?;
        conn.prepare(
            "UPDATE drv_core_change_marks SET seq = ?4
              WHERE org_id = ?1 AND class = ?2 AND period > ?3",
        )?
        .execute(rusqlite::params![org, class, period, value.get()])?;
        Ok(())
    })?;
    Ok(())
}

/// Writes the floor when the verdicts and marks are cleared (`ledgerd bases derived clear`, a
/// migration of inputs): raises the counter of every scope the database has and of `''`, and writes
/// for each the row `(scope, '@floor', '0000-00')` with its new value. A verdict is current only
/// when its stamp is not below the floor of its scope: one computed before the clearing and flushed
/// after it falls below the floor. The machine clock plays no part.
pub fn raise_floor(conn: &Connection) -> Result<()> {
    let mut scopes: Vec<String> = conn
        .prepare_cached("SELECT org_id FROM sys_core_change_seq")?
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    if !scopes.iter().any(String::is_empty) {
        scopes.push(String::new());
    }
    for org in &scopes {
        let floor: i64 = platform_write(|| {
            conn.prepare(
                "INSERT INTO sys_core_change_seq(org_id, seq) VALUES (?1, 1)
                 ON CONFLICT(org_id) DO UPDATE SET seq = seq + 1
                 RETURNING seq",
            )?
            .query_row([org], |r| r.get(0))
        })?;
        platform_write(|| {
            conn.prepare(
                "INSERT INTO drv_core_change_marks(org_id, class, period, seq) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(org_id, class, period) DO UPDATE SET seq = excluded.seq",
            )?
            .execute(rusqlite::params![org, FLOOR, START_PERIOD, floor])
        })?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::BTreeMap;
    use std::rc::Rc;

    use chrono::NaiveDate;
    use kernel::Id;
    use proptest::prelude::*;

    use super::super::changes::{ChangeFrom, FLOOR, InputClass, START_PERIOD, Scope, TxChanges};
    use super::flush_changes;
    use crate::testing::TestApp;

    fn counter(t: &TestApp, scope: &Scope) -> i64 {
        t.conn
            .query_row(
                "SELECT coalesce(max(seq), 0) FROM sys_core_change_seq WHERE org_id = ?1",
                [scope.key()],
                |r| r.get(0),
            )
            .expect("counter")
    }

    fn day(m: u32) -> ChangeFrom {
        ChangeFrom::Date(NaiveDate::from_ymd_opt(2026, m, 10).expect("date"))
    }

    /// Two calls nested in one SQLite transaction seal twice: each seal raises the counter of its
    /// scope once and its proof holds its own value, so a verdict of the first is not current after
    /// a change of the second.
    #[test]
    fn nested_calltx_seal_each_raises_counter() {
        let mut t = TestApp::new();
        let org = Scope::Org(Id::new());
        let before = counter(&t, &org);
        let stamps = Rc::new(RefCell::new(Vec::new()));
        let seen = Rc::clone(&stamps);
        t.write(move |ctx| {
            for m in [3, 5] {
                ctx.tx_changes_mut().note(org, InputClass::Entries, day(m));
                let seen = Rc::clone(&seen);
                ctx.after_seal(move |_, sealed| {
                    seen.borrow_mut()
                        .push(sealed.seq(&org).expect("sealed").get());
                    Ok(())
                });
                // The inner call commits nothing in SQLite, but it seals.
                ctx.check_invariants()?;
            }
            Ok(())
        });
        assert_eq!(*stamps.borrow(), [before + 1, before + 2]);
        // The test's outer commit had nothing left to seal.
        assert_eq!(counter(&t, &org), before + 2);
        let march: i64 = t
            .conn
            .query_row(
                "SELECT seq FROM drv_core_change_marks
                  WHERE org_id = ?1 AND class = 'Entries' AND period = '2026-03'",
                [org.key()],
                |r| r.get(0),
            )
            .expect("mark");
        assert_eq!(march, before + 1, "the change of May is later than March");
    }

    /// Clearing the derived data writes the floor above every counter it finds: a verdict stamped
    /// by a seal before the clearing and flushed after it falls below the floor of its scope, and a
    /// later seal is above it.
    #[test]
    fn derived_clear_floor_rejects_late_flush() {
        let mut t = TestApp::new();
        let org = Scope::Org(Id::new());
        let stamp = Rc::new(RefCell::new(None));
        let seen = Rc::clone(&stamp);
        t.write(move |ctx| {
            ctx.tx_changes_mut().note(org, InputClass::Entries, day(4));
            ctx.after_seal(move |_, sealed| {
                *seen.borrow_mut() = sealed.seq(&org).map(|s| s.get());
                Ok(())
            });
            Ok(())
        });
        let early = stamp.borrow().expect("stamped");
        crate::platform::storage::tiers::clear(&t.app, &mut t.conn).expect("clear");
        let floor = |t: &TestApp, scope: &Scope| -> i64 {
            t.conn
                .query_row(
                    "SELECT seq FROM drv_core_change_marks
                      WHERE org_id = ?1 AND class = ?2 AND period = ?3",
                    rusqlite::params![scope.key(), FLOOR, START_PERIOD],
                    |r| r.get(0),
                )
                .expect("floor")
        };
        let org_floor = floor(&t, &org);
        assert!(early < org_floor, "{early} < {org_floor}");
        // The database has its floor too, and only the floors are left of the marks.
        floor(&t, &Scope::Global);
        let others: i64 = t
            .conn
            .query_row(
                "SELECT count(*) FROM drv_core_change_marks WHERE class <> ?1",
                [FLOOR],
                |r| r.get(0),
            )
            .expect("count");
        assert_eq!(others, 0);
        t.write(move |ctx| {
            ctx.tx_changes_mut().note(org, InputClass::Entries, day(4));
            Ok(())
        });
        assert!(counter(&t, &org) > org_floor);
    }

    /// One change of a scope: its class and the month of its date (`None` means from the start).
    fn change() -> impl Strategy<Value = (u8, Option<u32>)> {
        (0u8..3, proptest::option::of(1u32..=12))
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(48))]

        /// Invariant: after any sequence of seals, for every class and month `P` the class row with
        /// the greatest `period ≤ P` holds the highest counter of the class's changes dated up to
        /// the end of `P` (if there are none, there is no such row), and the class row with the
        /// greatest `period` holds the class's highest.
        #[test]
        fn max_to_month_invariant(seals in proptest::collection::vec(
            proptest::collection::vec(change(), 1..4), 1..12,
        )) {
            let t = TestApp::new();
            let org = Scope::Org(Id::new());
            let classes = [
                InputClass::Entries,
                InputClass::Movements("stock".into()),
                InputClass::Norms,
            ];
            // (class, period) → the counters of the seals that changed them
            let mut model: Vec<(usize, String, i64)> = Vec::new();
            for seal in &seals {
                let mut tx = TxChanges::default();
                for (class, month) in seal {
                    let from = month.map_or(ChangeFrom::Start, day);
                    tx.note(org, classes[usize::from(*class)].clone(), from);
                }
                let raised = crate::platform::write_guard::platform_write(|| {
                    flush_changes(&t.conn, &tx)
                })
                .expect("flush");
                let value = raised[&org].get();
                for (class, month) in seal {
                    let from = month.map_or(ChangeFrom::Start, day);
                    model.push((usize::from(*class), from.period(), value));
                }
            }
            let months: Vec<String> = std::iter::once(START_PERIOD.to_string())
                .chain((1..=12).map(|m| format!("2026-{m:02}")))
                .collect();
            for (i, class) in classes.iter().enumerate() {
                let rows: BTreeMap<String, i64> = t
                    .conn
                    .prepare(
                        "SELECT period, seq FROM drv_core_change_marks
                          WHERE org_id = ?1 AND class = ?2",
                    )
                    .expect("prepare")
                    .query_map(rusqlite::params![org.key(), class.code()], |r| {
                        Ok((r.get(0)?, r.get(1)?))
                    })
                    .expect("query")
                    .collect::<rusqlite::Result<_>>()
                    .expect("rows");
                for p in &months {
                    let expected = model
                        .iter()
                        .filter(|(c, period, _)| *c == i && period <= p)
                        .map(|(_, _, v)| *v)
                        .max();
                    let actual = rows.range(..=p.clone()).next_back().map(|(_, v)| *v);
                    prop_assert_eq!(actual, expected, "{} up to {}", class, p);
                }
                let most = model.iter().filter(|(c, _, _)| *c == i).map(|(_, _, v)| *v).max();
                prop_assert_eq!(rows.values().next_back().copied(), most, "{} last", class);
            }
        }
    }
}
