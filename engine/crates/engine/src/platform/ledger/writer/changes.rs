//! The events of a transaction: everything the writers changed, in one place. They hold the input
//! classes with their scope and the earliest date they touch ([`Mark`]), and whether the books were
//! written since the last seal. The seal reads them for the change counter and marks, the derived
//! data, the journal and the change feed.
//!
//! A writer of the core (`platform::ledger`, `document`, `catalog`, …) notes its changes itself; a
//! module notes by opening [`WriteCtx::write_own`](crate::WriteCtx::write_own), whose arguments are
//! the class, the organization and the date, so a table of a module cannot be written without its
//! mark. The events follow the savepoints: a rolled back savepoint or dry run drops what it noted
//! ([`TxChanges::point`]).

use std::collections::BTreeMap;
use std::fmt;

use chrono::{Datelike, NaiveDate};
use kernel::Id;

/// An input class (named like the sections of the fingerprint): what a verdict says it read and
/// what a writer says it changed. Every table of the tiers `pri` and `led` is an input of some
/// class.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum InputClass {
    /// The entries of the general ledger.
    Entries,
    /// The movements of an accumulation register (its code).
    Movements(String),
    /// The records of an information register (its code).
    Info(String),
    /// The cards of a catalog (by type): any change to a card, not only to the fields of the
    /// closing; the set of classes of a verdict says whether it read them.
    Card(String),
    /// The documents of a type.
    Document(String),
    /// Any table of a module in the tiers `pri` and `led` (the module): a module gets all its
    /// tables together (`own_tables()`), so the grain is the module.
    Module(String),
    /// The versions of the legal norms.
    Norms,
    /// The rows of the reference data sets of the database (`pri_core_reference_rows`,
    /// `platform::reference`): applying a pack changes them from the beginning.
    Reference,
    /// The period closing records.
    ClosingRecord,
    /// The lock dates.
    Lock,
    /// The chart of accounts.
    Accounts,
    /// The settings of the database and of the organizations (`pri_core_settings`).
    Settings,
}

/// The class of the marks' floor (`drv_core_change_marks.class`): a verdict stamped below it was
/// judged before the marks were cleared and is not current.
pub const FLOOR: &str = "@floor";

impl InputClass {
    /// The text of the class in `drv_core_change_marks.class` and in the inputs of a verdict:
    /// `Entries`, `Movements:stock`, `Card:vehicles`, `Module:fop`.
    pub fn code(&self) -> String {
        match self {
            InputClass::Entries => "Entries".into(),
            InputClass::Movements(r) => format!("Movements:{r}"),
            InputClass::Info(r) => format!("Info:{r}"),
            InputClass::Card(c) => format!("Card:{c}"),
            InputClass::Document(t) => format!("Document:{t}"),
            InputClass::Module(m) => format!("Module:{m}"),
            InputClass::Norms => "Norms".into(),
            InputClass::Reference => "Reference".into(),
            InputClass::ClosingRecord => "ClosingRecord".into(),
            InputClass::Lock => "Lock".into(),
            InputClass::Accounts => "Accounts".into(),
            InputClass::Settings => "Settings".into(),
        }
    }

    /// The class of a text of [`InputClass::code`]; `None` for any other text ([`FLOOR`] among
    /// them).
    pub fn parse(code: &str) -> Option<InputClass> {
        let simple = match code {
            "Entries" => Some(InputClass::Entries),
            "Norms" => Some(InputClass::Norms),
            "Reference" => Some(InputClass::Reference),
            "ClosingRecord" => Some(InputClass::ClosingRecord),
            "Lock" => Some(InputClass::Lock),
            "Accounts" => Some(InputClass::Accounts),
            "Settings" => Some(InputClass::Settings),
            _ => None,
        };
        if simple.is_some() {
            return simple;
        }
        let (kind, of) = code.split_once(':')?;
        if of.is_empty() {
            return None;
        }
        let of = of.to_string();
        match kind {
            "Movements" => Some(InputClass::Movements(of)),
            "Info" => Some(InputClass::Info(of)),
            "Card" => Some(InputClass::Card(of)),
            "Document" => Some(InputClass::Document(of)),
            "Module" => Some(InputClass::Module(of)),
            _ => None,
        }
    }
}

impl fmt::Display for InputClass {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.code())
    }
}

/// The date from which a change may affect what is computed (the earliest date of the row): the
/// date of a book row (both rows of a repost), `min(date of effect, date of the recorder)` for a
/// register record, the date of a document, `valid_from` of a norm version, the month of a closing
/// record. [`ChangeFrom::Start`] means from the beginning (a card, a table without a date). `Start`
/// is earlier than any date.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ChangeFrom {
    /// From the beginning.
    Start,
    /// From this day.
    Date(NaiveDate),
}

/// The month of [`ChangeFrom::Start`] in `drv_core_change_marks.period`.
pub const START_PERIOD: &str = "0000-00";

impl ChangeFrom {
    /// The month of the change in `drv_core_change_marks.period`: `YYYY-MM`, [`START_PERIOD`] for
    /// the beginning.
    pub fn period(&self) -> String {
        match self {
            ChangeFrom::Start => START_PERIOD.to_string(),
            ChangeFrom::Date(d) => format!("{:04}-{:02}", d.year(), d.month()),
        }
    }

    /// The earlier of two.
    pub fn earlier(self, other: ChangeFrom) -> ChangeFrom {
        std::cmp::min(self, other)
    }
}

impl From<NaiveDate> for ChangeFrom {
    fn from(d: NaiveDate) -> Self {
        ChangeFrom::Date(d)
    }
}

/// Whose change counter a change advances: that of an organization or of the database as a whole
/// (the norms, the rates without an organization, the cards shared by the organizations; `''` in
/// `sys_core_change_seq.org_id` and `drv_core_change_marks.org_id`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Scope {
    /// The whole database.
    Global,
    /// One organization.
    Org(Id),
}

impl Scope {
    /// The key of the scope in the tables: `''` or the organization id.
    pub fn key(&self) -> String {
        match self {
            Scope::Global => String::new(),
            Scope::Org(id) => id.to_string(),
        }
    }

    /// The scope of an organization's row, or of the database if the row has no organization.
    pub fn of(org: Option<&Id>) -> Scope {
        match org {
            Some(id) => Scope::Org(*id),
            None => Scope::Global,
        }
    }
}

/// A value of the change counter of a scope (`sys_core_change_seq.seq`): it grows by one at every
/// seal that marked a change in the scope and never goes back. It is the stamp of a verdict.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(transparent)]
pub struct Seq(i64);

impl Seq {
    /// The counter of a scope that no seal has raised yet.
    pub const ZERO: Seq = Seq(0);

    /// A value read from the database.
    pub const fn from_stored(v: i64) -> Seq {
        Seq(v)
    }

    /// The value to store.
    pub const fn get(self) -> i64 {
        self.0
    }
}

impl fmt::Display for Seq {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// One change noted by a writer: the class of inputs, its scope and the earliest date it touches.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mark {
    pub scope: Scope,
    pub class: InputClass,
    pub from: ChangeFrom,
}

/// The events of the transaction since the last seal (the module documentation). Kept in the
/// ledger state of the transaction (`LedgerTx`), with its points of rollback.
#[derive(Debug, Clone, Default)]
pub struct TxChanges {
    marks: Vec<Mark>,
    /// Writes of book rows (entries, movements) since the seal.
    ledger: usize,
    /// What these changes added to the connection's count ([`UNSEALED`]). A nested call has its own
    /// changes on the same connection, so each adds and takes back only its own share: the seal or
    /// rollback of an inner call does not hide the unsealed writes of the outer one (this matters
    /// for folds read inside a closing, as in the demo).
    counted: usize,
    /// Whether these changes hold a share of the pending changes of the connection ([`PENDING`]):
    /// as with [`TxChanges::counted`], the seal of a nested call takes back only its own.
    pending: bool,
    /// The connection and the number of the share of these changes in [`PENDING_MARKS`] (assigned
    /// at the first [`TxChanges::hold_pending`]): while they hold the share, its marks mirror
    /// [`TxChanges::marks`].
    share: Option<(usize, u64)>,
}

/// A [`TxChanges`] point to roll back to.
#[derive(Debug, Clone, Copy)]
pub struct TxChangesPoint {
    marks: usize,
    ledger: usize,
}

thread_local! {
    /// Unsealed writes of book rows by connection (its address): what [`books_unsealed`] answers
    /// for any context of the connection. A reading context is a copy and cannot see the state of
    /// its writer; the connection is the one thing they share. It is maintained by the same three
    /// steps as [`TxChanges::ledger_written`]: a write of the books, the rollback of a savepoint
    /// and the seal. Each changes it by its own share ([`TxChanges::counted`]), so it is the sum
    /// over the nested calls of the connection.
    static UNSEALED: std::cell::RefCell<std::collections::HashMap<usize, usize>> =
        std::cell::RefCell::new(std::collections::HashMap::new());
}

fn conn_key(conn: &rusqlite::Connection) -> usize {
    std::ptr::from_ref(conn).addr()
}

fn set_unsealed(conn: &rusqlite::Connection, n: usize) {
    UNSEALED.with(|u| {
        let mut u = u.borrow_mut();
        if n == 0 {
            u.remove(&conn_key(conn));
        } else {
            u.insert(conn_key(conn), n);
        }
    });
}

/// The count of `conn` moved from the share `from` of one [`TxChanges`] to `to`.
fn move_unsealed(conn: &rusqlite::Connection, from: usize, to: usize) {
    // saturate: a connection without an entry has nothing unsealed; the count is the sum of the
    // shares, and a share counted before a top-level transaction began afresh (`forget_unsealed`)
    // is gone with it, so the count never goes below zero
    let now = UNSEALED.with(|u| u.borrow().get(&conn_key(conn)).copied().unwrap_or(0));
    set_unsealed(conn, (now + to).saturating_sub(from));
}

/// Whether the transaction of `conn` wrote book rows that are not sealed yet. The totals of the
/// derived data hold only the sealed state, so a read inside such a transaction must not use them.
pub fn books_unsealed(conn: &rusqlite::Connection) -> bool {
    UNSEALED.with(|u| u.borrow().get(&conn_key(conn)).is_some_and(|n| *n > 0))
}

/// Forgets what an earlier transaction of `conn` left unsealed (it ended without a seal, so it was
/// rolled back). Called when the transaction of a call begins.
pub(crate) fn forget_unsealed(conn: &rusqlite::Connection) {
    set_unsealed(conn, 0);
    PENDING.with(|p| p.borrow_mut().remove(&conn_key(conn)));
    PENDING_MARKS.with(|m| m.borrow_mut().remove(&conn_key(conn)));
}

thread_local! {
    /// Changes of any class noted and not sealed yet, by connection: the number of [`TxChanges`] of
    /// its nested calls that hold a share ([`TxChanges::pending`]). The counters and marks move
    /// only at the seal, so a kept verdict is not taken while the number is not zero
    /// ([`changes_unsealed`]).
    static PENDING: std::cell::RefCell<std::collections::HashMap<usize, usize>> =
        std::cell::RefCell::new(std::collections::HashMap::new());
}

thread_local! {
    /// The marks of the pending changes of every share of a connection ([`PENDING`]), by share
    /// number: a kept verdict read inside a transaction with unsealed changes is compared with them
    /// ([`unsealed_marks`]).
    static PENDING_MARKS: std::cell::RefCell<
        std::collections::HashMap<usize, BTreeMap<u64, Vec<Mark>>>,
    > = std::cell::RefCell::new(std::collections::HashMap::new());
    /// The next share number in [`PENDING_MARKS`].
    static NEXT_SHARE: std::cell::Cell<u64> = const { std::cell::Cell::new(1) };
}

/// The marks of every change of `conn` noted and not sealed yet (of its nested calls too), or
/// `None` when they are not known for sure: the mark shares disagree with the count of pending
/// changes ([`changes_unsealed`]), or the books were written without a mark. The caller then takes
/// nothing kept. A kept verdict whose inputs none of the marks touches is as current inside the
/// transaction as the counters say (`platform::verdict::check`).
pub fn unsealed_marks(conn: &rusqlite::Connection) -> Option<Vec<Mark>> {
    let key = conn_key(conn);
    // saturate: a connection without a row has no pending change
    let pending = PENDING.with(|p| p.borrow().get(&key).copied().unwrap_or(0));
    PENDING_MARKS.with(|m| {
        let m = m.borrow();
        let shares = m.get(&key);
        // saturate: a connection without a row has no share
        if shares.map_or(0, BTreeMap::len) != pending {
            return None;
        }
        let marks: Vec<Mark> = shares
            .into_iter()
            .flat_map(|s| s.values().flatten().cloned())
            .collect();
        // An unsealed write of the books always notes its class: if none is noted, the marks are
        // not known.
        if books_unsealed(conn) && marks.is_empty() {
            return None;
        }
        Some(marks)
    })
}

/// The pending count of `conn` moved from the share `from` of one [`TxChanges`] to `to`
/// (saturating, like [`move_unsealed`]).
fn move_pending(conn: &rusqlite::Connection, from: usize, to: usize) {
    PENDING.with(|p| {
        let mut p = p.borrow_mut();
        let key = conn_key(conn);
        let n =
            // saturate: a connection without a row has no pending change
            (p.get(&key).copied().unwrap_or(0) + to).saturating_sub(from);
        if n == 0 {
            p.remove(&key);
        } else {
            p.insert(key, n);
        }
    });
}

/// Whether the transaction of `conn` noted an unsealed change of any class (a write of the books, a
/// card, a document, a record, a table of a module …). The counters still show the state before it,
/// so a verdict that looks current by them may not be (`platform::verdict::check` judges it again
/// instead).
pub fn changes_unsealed(conn: &rusqlite::Connection) -> bool {
    books_unsealed(conn) || PENDING.with(|p| p.borrow().contains_key(&conn_key(conn)))
}

impl TxChanges {
    /// Notes a change of `class` in `scope` from `from`. Only the writers note
    /// (`pub(crate)`: the writers of the core; a module notes by opening `write_own`, it has no
    /// way to this).
    pub(crate) fn note(&mut self, scope: Scope, class: InputClass, from: ChangeFrom) {
        let mark = Mark { scope, class, from };
        // A writer's loop notes the same change row by row: keep one.
        if self.marks.last() != Some(&mark) {
            if self.pending
                && let Some((conn, share)) = self.share
            {
                PENDING_MARKS.with(|m| {
                    if let Some(marks) = m
                        .borrow_mut()
                        .get_mut(&conn)
                        .and_then(|shares| shares.get_mut(&share))
                    {
                        marks.push(mark.clone());
                    }
                });
            }
            self.marks.push(mark);
        }
    }

    /// Makes the share of these changes in [`PENDING_MARKS`] follow [`TxChanges::pending`] and
    /// [`TxChanges::marks`] again (after a hold, a rollback or a seal).
    fn mirror(&mut self, conn: &rusqlite::Connection) {
        let key = conn_key(conn);
        let share = match self.share {
            Some((c, n)) if c == key => n,
            _ => {
                let n = NEXT_SHARE.with(|c| {
                    let n = c.get();
                    c.set(n + 1);
                    n
                });
                self.share = Some((key, n));
                n
            }
        };
        PENDING_MARKS.with(|m| {
            let mut m = m.borrow_mut();
            if self.pending {
                m.entry(key).or_default().insert(share, self.marks.clone());
            } else if let Some(shares) = m.get_mut(&key) {
                shares.remove(&share);
                if shares.is_empty() {
                    m.remove(&key);
                }
            }
        });
    }

    /// Notes a write of the book rows of `org` dated `from`: the entries (`Entries`) or the
    /// movements of a register (`Movements(register)`).
    pub(crate) fn note_books(
        &mut self,
        conn: &rusqlite::Connection,
        org: &Id,
        class: InputClass,
        from: ChangeFrom,
    ) {
        self.ledger += 1;
        self.note(Scope::Org(*org), class, from);
        // A held share receives every mark that `note` adds as it is added (and a rollback
        // truncates both), so only the count of unsealed writes moves. A full [`TxChanges::resync`]
        // on every row would copy every mark of the transaction into the share row by row, which is
        // quadratic over a transaction of many postings (in the seeding of the demo bases, ≈ 4 ms
        // of a posting of `demo_trade` by the end).
        if self.mirrored(conn) {
            move_unsealed(conn, self.counted, self.ledger);
            self.counted = self.ledger;
        } else {
            self.resync(conn);
        }
    }

    /// Whether these changes hold their share in [`PENDING_MARKS`] on `conn` and keep it mark by
    /// mark ([`TxChanges::note`]).
    fn mirrored(&self, conn: &rusqlite::Connection) -> bool {
        let key = conn_key(conn);
        self.pending
            && self.share.is_some_and(|(c, share)| {
                c == key
                    && PENDING_MARKS.with(|m| {
                        m.borrow()
                            .get(&c)
                            .is_some_and(|shares| shares.contains_key(&share))
                    })
            })
    }

    /// Whether the transaction wrote book rows since the last seal. The totals of the derived data
    /// hold only the sealed state, so a read inside such a transaction must not use them. A dry run
    /// or a rolled back savepoint takes its writes back with it.
    pub fn ledger_written(&self) -> bool {
        self.ledger > 0
    }

    /// Whether nothing was noted since the last seal.
    pub fn is_empty(&self) -> bool {
        self.marks.is_empty() && self.ledger == 0
    }

    /// The changes noted, in order.
    pub fn marks(&self) -> &[Mark] {
        &self.marks
    }

    /// The changes folded to the earliest date of every class in every scope.
    pub fn folded(&self) -> BTreeMap<(Scope, InputClass), ChangeFrom> {
        let mut out: BTreeMap<(Scope, InputClass), ChangeFrom> = BTreeMap::new();
        for m in &self.marks {
            out.entry((m.scope, m.class.clone()))
                .and_modify(|f| *f = f.earlier(m.from))
                .or_insert(m.from);
        }
        out
    }

    /// A point to roll back to.
    pub(crate) fn point(&self) -> TxChangesPoint {
        TxChangesPoint {
            marks: self.marks.len(),
            ledger: self.ledger,
        }
    }

    /// Back to `point`: what a rolled back savepoint or dry run noted is forgotten.
    pub(crate) fn rollback_to(&mut self, point: TxChangesPoint) {
        self.marks.truncate(point.marks);
        self.ledger = self.ledger.min(point.ledger);
        if let Some((conn, share)) = self.share {
            PENDING_MARKS.with(|m| {
                if let Some(marks) = m
                    .borrow_mut()
                    .get_mut(&conn)
                    .and_then(|shares| shares.get_mut(&share))
                {
                    marks.truncate(point.marks);
                }
            });
        }
    }

    /// Called after a savepoint of the transaction of `conn` rolls back: makes the answer of the
    /// connection ([`books_unsealed`]) follow the events again.
    pub(crate) fn resync(&mut self, conn: &rusqlite::Connection) {
        move_unsealed(conn, self.counted, self.ledger);
        self.counted = self.ledger;
        let pending = !self.marks.is_empty();
        move_pending(conn, usize::from(self.pending), usize::from(pending));
        self.pending = pending;
        self.mirror(conn);
    }

    /// A change is about to be noted: these changes hold their share of the pending changes of
    /// `conn` ([`changes_unsealed`]) until their seal or the rollback of what they noted.
    pub(crate) fn hold_pending(&mut self, conn: &rusqlite::Connection) {
        if !self.pending {
            move_pending(conn, 0, 1);
            self.pending = true;
            self.mirror(conn);
        }
    }

    /// The seal took these changes: their writes of the books and their pending changes of `conn`
    /// are no longer unsealed (those of an outer call still are).
    pub(crate) fn sealed(&mut self, conn: &rusqlite::Connection) {
        move_unsealed(conn, self.counted, 0);
        self.counted = 0;
        move_pending(conn, usize::from(self.pending), 0);
        self.pending = false;
        self.mirror(conn);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_class_reads_back_from_its_code() {
        for c in [
            InputClass::Entries,
            InputClass::Movements("stock".into()),
            InputClass::Info("exchange_rates".into()),
            InputClass::Card("vehicles".into()),
            InputClass::Document("trade.sales_invoice".into()),
            InputClass::Module("fop".into()),
            InputClass::Norms,
            InputClass::ClosingRecord,
            InputClass::Lock,
            InputClass::Accounts,
            InputClass::Settings,
        ] {
            assert_eq!(InputClass::parse(&c.code()), Some(c.clone()), "{c}");
        }
        for bad in [FLOOR, "", "Card:", "Movements", "Other:x"] {
            assert_eq!(InputClass::parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn the_start_is_earlier_than_any_day() {
        let d = NaiveDate::from_ymd_opt(2026, 3, 15).expect("date");
        assert!(ChangeFrom::Start < ChangeFrom::Date(d));
        assert_eq!(ChangeFrom::Date(d).period(), "2026-03");
        assert_eq!(ChangeFrom::Start.period(), START_PERIOD);
    }

    /// A nested call keeps its own changes on the connection of the outer one: its seal or rollback
    /// takes back only its share, and the unsealed writes of the outer call stay unsealed
    /// (otherwise a fold reader inside the outer call would miss its rows).
    #[test]
    fn the_seal_of_a_nested_call_leaves_the_writes_of_the_outer_one_unsealed() {
        let org = Id::new();
        let day = ChangeFrom::Date(NaiveDate::from_ymd_opt(2026, 3, 15).expect("date"));
        let conn = rusqlite::Connection::open_in_memory().expect("conn");
        forget_unsealed(&conn);
        let mut outer = TxChanges::default();
        outer.note_books(&conn, &org, InputClass::Entries, day);
        let mut inner = TxChanges::default();
        inner.note_books(&conn, &org, InputClass::Entries, day);
        inner.sealed(&conn);
        assert!(books_unsealed(&conn), "the outer write is not sealed");
        let mut rolled = TxChanges::default();
        let point = rolled.point();
        rolled.note_books(&conn, &org, InputClass::Entries, day);
        rolled.rollback_to(point);
        rolled.resync(&conn);
        assert!(books_unsealed(&conn), "the outer write is not sealed");
        outer.sealed(&conn);
        assert!(!books_unsealed(&conn));
    }

    /// The same for changes of any class (a card, a record, a norm): the seal of a nested call does
    /// not make the pending changes of the outer one look sealed, so a kept verdict is not taken
    /// inside the outer call ([`changes_unsealed`]).
    #[test]
    fn the_seal_of_a_nested_call_leaves_the_changes_of_the_outer_one_pending() {
        let conn = rusqlite::Connection::open_in_memory().expect("conn");
        forget_unsealed(&conn);
        let mut outer = TxChanges::default();
        outer.hold_pending(&conn);
        outer.note(Scope::Global, InputClass::Norms, ChangeFrom::Start);
        let mut inner = TxChanges::default();
        inner.hold_pending(&conn);
        inner.note(Scope::Global, InputClass::Norms, ChangeFrom::Start);
        inner.sealed(&conn);
        assert!(!books_unsealed(&conn), "no book was written");
        assert!(changes_unsealed(&conn), "the outer change is not sealed");
        let mut rolled = TxChanges::default();
        let point = rolled.point();
        rolled.hold_pending(&conn);
        rolled.note(Scope::Global, InputClass::Norms, ChangeFrom::Start);
        rolled.rollback_to(point);
        rolled.resync(&conn);
        assert!(changes_unsealed(&conn), "the outer change is not sealed");
        outer.sealed(&conn);
        assert!(!changes_unsealed(&conn));
    }

    /// The unsealed marks of a connection are those of all the shares of its nested calls: a rolled
    /// back share takes its marks back, a sealed one leaves, and an unsealed write of the books is
    /// among them ([`unsealed_marks`]).
    #[test]
    fn the_rows_of_the_books_keep_the_share_mark_by_mark() {
        let org = Id::new();
        let day = |d| ChangeFrom::Date(NaiveDate::from_ymd_opt(2026, 3, d).expect("date"));
        let conn = rusqlite::Connection::open_in_memory().expect("conn");
        forget_unsealed(&conn);
        let mut tx = TxChanges::default();
        // The first row mirrors the share, the next ones add to it (and the rollback cuts both).
        tx.note_books(&conn, &org, InputClass::Entries, day(1));
        tx.note_books(&conn, &org, InputClass::Entries, day(1));
        let point = tx.point();
        tx.note_books(&conn, &org, InputClass::Movements("stock".into()), day(2));
        tx.note_books(&conn, &org, InputClass::Entries, day(3));
        assert_eq!(unsealed_marks(&conn).as_deref(), Some(tx.marks()));
        assert_eq!(tx.marks().len(), 3, "the same row noted twice is one mark");
        assert!(books_unsealed(&conn));
        tx.rollback_to(point);
        tx.resync(&conn);
        assert_eq!(unsealed_marks(&conn).as_deref(), Some(tx.marks()));
        tx.note_books(&conn, &org, InputClass::Movements("cash".into()), day(4));
        assert_eq!(unsealed_marks(&conn).as_deref(), Some(tx.marks()));
        tx.sealed(&conn);
        assert_eq!(unsealed_marks(&conn), Some(Vec::new()));
        assert!(!changes_unsealed(&conn));
    }

    #[test]
    fn the_unsealed_marks_are_those_of_every_share_not_sealed() {
        let org = Id::new();
        let day = ChangeFrom::Date(NaiveDate::from_ymd_opt(2026, 3, 15).expect("date"));
        let conn = rusqlite::Connection::open_in_memory().expect("conn");
        forget_unsealed(&conn);
        assert_eq!(unsealed_marks(&conn), Some(Vec::new()), "nothing noted");
        let mut outer = TxChanges::default();
        outer.note_books(&conn, &org, InputClass::Entries, day);
        let mut inner = TxChanges::default();
        inner.hold_pending(&conn);
        inner.note(Scope::Org(org), InputClass::Card("employee".into()), day);
        let point = inner.point();
        inner.note(Scope::Global, InputClass::Norms, ChangeFrom::Start);
        let classes = |marks: Option<Vec<Mark>>| -> Vec<InputClass> {
            let mut out: Vec<InputClass> = marks
                .expect("the marks are known")
                .into_iter()
                .map(|m| m.class)
                .collect();
            out.sort();
            out
        };
        assert_eq!(
            classes(unsealed_marks(&conn)),
            vec![
                InputClass::Entries,
                InputClass::Card("employee".into()),
                InputClass::Norms
            ]
            .into_iter()
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect::<Vec<_>>()
        );
        inner.rollback_to(point);
        inner.resync(&conn);
        assert!(
            !classes(unsealed_marks(&conn)).contains(&InputClass::Norms),
            "the rolled back mark is gone"
        );
        inner.sealed(&conn);
        assert_eq!(classes(unsealed_marks(&conn)), vec![InputClass::Entries]);
        outer.sealed(&conn);
        assert_eq!(unsealed_marks(&conn), Some(Vec::new()));
        assert!(!changes_unsealed(&conn));
    }

    #[test]
    fn a_rolled_back_point_forgets_its_changes_and_the_fold_keeps_the_earliest() {
        let org = Id::new();
        let march = ChangeFrom::Date(NaiveDate::from_ymd_opt(2026, 3, 15).expect("date"));
        let may = ChangeFrom::Date(NaiveDate::from_ymd_opt(2026, 5, 1).expect("date"));
        let conn = rusqlite::Connection::open_in_memory().expect("conn");
        let mut tx = TxChanges::default();
        tx.note_books(&conn, &org, InputClass::Entries, may);
        let point = tx.point();
        tx.note_books(&conn, &org, InputClass::Entries, march);
        tx.note(Scope::Global, InputClass::Norms, ChangeFrom::Start);
        assert_eq!(
            tx.folded().get(&(Scope::Org(org), InputClass::Entries)),
            Some(&march)
        );
        tx.rollback_to(point);
        tx.resync(&conn);
        assert!(tx.ledger_written());
        assert!(books_unsealed(&conn));
        tx.sealed(&conn);
        assert!(!books_unsealed(&conn));
        assert_eq!(
            tx.folded().get(&(Scope::Org(org), InputClass::Entries)),
            Some(&may)
        );
        assert_eq!(tx.marks().len(), 1);
    }
}
