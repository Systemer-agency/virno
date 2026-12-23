//! The read-only view of a document's posting ([`PostingCtx`], stage 3 «build» of the pipeline):
//! the data as of the document's moment without its own movements, and the guarantee that
//! `DocumentType::post` only reads.
//!
//! `PostingCtx` is the typed view of the posting: it offers only the reads of [`PostingReads`] and
//! the shortcuts at the document's moment, so the compiler, not only the read-only connection,
//! limits a posting to the reads it may do («Як читає проведення»).

use chrono::NaiveDate;
use kernel::{Amount, Id, Moment, MomentBound};

use crate::ctx::ReadCtx;
use crate::document::{Document, DocumentType, MovementSet};
use crate::error::{Error, Result};
use crate::gl::{AccBalanceRow, AccountQuery};
use crate::platform::ledger::registers::{DimFilter, Exclude, RegRow, ResValue, ResourceKind};

use super::PostingReads;

/// Read-only view of the data as of the document's moment, without the document's own movements.
/// Passed to `DocumentType::post`. It reads through [`PostingReads`] (the trait is in
/// `engine::prelude`) and its own methods at the document's moment; a posting helper takes
/// `&dyn PostingReads` and is called with `ctx`.
pub struct PostingCtx<'a> {
    ctx: ReadCtx<'a>,
    doc: &'a Document,
}

impl<'a> PostingCtx<'a> {
    pub fn new(ctx: ReadCtx<'a>, doc: &'a Document) -> Self {
        PostingCtx { ctx, doc }
    }

    /// The view of the posting of `doc` over the reads of a hook of its owner: the movements a
    /// document would write now, as [`PostingCtx::build`] gives them — the hryvnia VAT totals of a
    /// trade document are the figures of its own supply events (`mod-trade` `common::put_uah_vat`).
    /// It reads no more than `reads`: a posting reads only through [`PostingReads`].
    pub fn over(reads: &'a (dyn PostingReads + 'a), doc: &'a Document) -> Self {
        PostingCtx {
            ctx: *crate::posting::read_ctx(reads),
            doc,
        }
    }

    /// The document being posted.
    pub fn doc(&self) -> &'a Document {
        self.doc
    }

    /// The view as a trait object of the reads, for the reads whose names a method of the view
    /// shadows: `ctx.reads().norm(code, date)` for a date other than the document's.
    pub fn reads(&self) -> &dyn PostingReads {
        self
    }

    /// The application registry, for the whole posting ([`PostingReads::app`] borrows the view).
    pub fn app(&self) -> &'a crate::App {
        self.ctx.app()
    }

    /// The service `P` ([`crate::App::service`]).
    pub fn service<P: ?Sized + crate::app::Point<Arity = crate::app::One>>(
        &self,
    ) -> crate::error::Result<&'a P::Item> {
        self.ctx.service::<P>()
    }

    /// The optional extension point `P` ([`crate::App::port`]); `None` if the concept is absent.
    pub fn port<P: ?Sized + crate::app::Point<Arity = crate::app::Optional>>(
        &self,
    ) -> Option<&'a P::Item> {
        self.ctx.port::<P>()
    }

    /// The contributions to `P` ([`crate::App::contributions`]).
    pub fn contributions<P: ?Sized + crate::app::Point<Arity = crate::app::Many>>(
        &self,
    ) -> &'a [crate::app::Contribution<P::Item>] {
        self.ctx.contributions::<P>()
    }

    /// The read context behind the view (the engine's typed queries).
    pub(crate) fn read(&self) -> &ReadCtx<'a> {
        &self.ctx
    }

    pub fn org(&self) -> Id {
        self.doc.org
    }

    pub fn date(&self) -> NaiveDate {
        self.doc.date
    }

    pub fn moment(&self) -> Moment {
        self.doc.moment()
    }

    /// The movements of the document itself, left out of its balances
    /// ([`PostingCtx::balance`]).
    pub fn exclude_self(&self) -> Exclude {
        Exclude::recorder(self.doc.id)
    }

    /// Bound "just before the document".
    pub fn at(&self) -> MomentBound {
        MomentBound::Before(self.doc.moment())
    }

    /// Register balance just before the document.
    pub fn balance(
        &self,
        register: &str,
        filter: &DimFilter,
        group_by: &[&str],
    ) -> Result<Vec<RegRow>> {
        self.ctx.balance_excluding(
            register,
            &self.doc.org,
            self.at(),
            filter,
            group_by,
            &Exclude::recorder(self.doc.id),
        )
    }

    /// Total register balance just before the document.
    pub fn balance_total(&self, register: &str, filter: &DimFilter) -> Result<RegRow> {
        let def = self.ctx.app().register_def(register)?;
        let rows = self.balance(register, filter, &[])?;
        Ok(rows.into_iter().next().unwrap_or_else(|| RegRow {
            dims: Vec::new(),
            values: def
                .resources
                .iter()
                .map(|r| {
                    let v = match r.kind {
                        ResourceKind::Amount => ResValue::Amount(Amount::ZERO),
                        ResourceKind::Qty => ResValue::Qty(kernel::Qty::ZERO),
                        ResourceKind::Int => ResValue::Int(0),
                    };
                    (r.name.clone(), v)
                })
                .collect(),
        }))
    }

    /// Account balance just before the document.
    pub fn account_balance(&self, q: &AccountQuery) -> Result<Vec<AccBalanceRow>> {
        let chart = self.ctx.chart()?;
        self.ctx
            .account_balance_with(&self.doc.org, q, self.at(), Some(&self.doc.id), &chart)
    }

    /// Net account balance (debit − credit) just before the document.
    pub fn account_net(&self, q: &AccountQuery) -> Result<Amount> {
        let mut flat = q.clone();
        flat.group_by_subconto = 3;
        Ok(self
            .account_balance(&flat)?
            .iter()
            .map(AccBalanceRow::net)
            .sum())
    }

    /// The legal norm on the document date.
    pub fn norm(&self, code: &str) -> Result<kernel::Decimal> {
        self.ctx.norm(code, self.doc.date)
    }

    pub fn norm_str(&self, code: &str) -> Result<String> {
        self.ctx.norm_str(code, self.doc.date)
    }

    /// Exchange rate on the document date.
    pub fn rate(&self, currency: &str) -> Result<kernel::Rate> {
        self.ctx.rate(currency, self.doc.date)
    }

    /// The `build` stage of posting: runs `ty.post(self, doc)` with the connection read-only.
    /// `post()` is a pure function: SQLite rejects a write inside it (made directly, through a
    /// helper or through `call_read`), and it is reported as an internal error naming the document
    /// type, even if `post()` swallowed the rejection. Every caller of `DocumentType::post` goes
    /// through here.
    pub fn build<T: DocumentType + ?Sized>(&self, ty: &T) -> Result<MovementSet> {
        let conn = self.ctx.conn();
        // Flushing the buffer of the folds is a write of the platform, not of `post()`, so it is
        // done before the count.
        crate::platform::ledger::folds::flush(conn)?;
        let refusals = crate::error::readonly_refusals();
        let changes = conn.total_changes();
        let result = {
            let _read_only = ReadOnlyWindow::enter(conn)?;
            // The movements of the type's extensions join its posting (`Extension::contribute`), so
            // every caller of `post` gets them.
            ty.post(self, self.doc).and_then(|mut set| {
                crate::platform::extension::runtime::contribute(self, self.doc, &mut set)?;
                // Applies the rules that the layers above set for the movements of every type
                // (`refine`).
                super::refine::refine(self, self.doc, &mut set)?;
                // The blocks «Аналітика» of the document go to the sides of its entries.
                if let Some(meta) = self.ctx.app().document_meta(&self.doc.doc_type) {
                    crate::platform::analytics::doc::attach_blocks(
                        &self.ctx, meta, self.doc, &mut set,
                    )?;
                }
                Ok(set)
            })
        };
        let tried = crate::error::readonly_refusals() != refusals;
        let wrote = conn.total_changes() != changes;
        match result {
            // A nested build already named the document type.
            Err(Error::Internal(m)) if m.starts_with(WRITE_IN_POST) => Err(Error::Internal(m)),
            Err(e) if tried || wrote || is_readonly_refusal(&e) => {
                Err(self.write_in_post(Some(&e)))
            }
            Ok(_) if tried || wrote => Err(self.write_in_post(None)),
            r => r,
        }
    }

    fn write_in_post(&self, cause: Option<&Error>) -> Error {
        let ty = &self.doc.doc_type;
        let label = self
            .ctx
            .app()
            .document_meta(ty)
            .map(|m| format!("«{}» ", m.label))
            // saturate: a type without metadata has no label to quote; the error message then names only its code
            .unwrap_or_default();
        // saturate: the refusal without an underlying error (a write that returned Ok) has no cause to append
        let cause = cause.map(|e| format!(" ({e})")).unwrap_or_default();
        Error::internal(format!(
            "{WRITE_IN_POST} {label}(`{ty}`) намагалося записати в базу даних: \
             DocumentType::post лише читає дані і повертає рухи{cause}"
        ))
    }
}

/// Start of the error message for a write inside `DocumentType::post`.
const WRITE_IN_POST: &str = "проведення документа";

/// Whether an error is SQLite's refusal of a write on a read-only connection that reached the
/// caller as text (a helper that formatted the `rusqlite` error itself).
pub(crate) fn is_readonly_refusal(e: &Error) -> bool {
    matches!(e, Error::Internal(m) if m.contains("attempt to write a readonly database"))
}

/// Keeps the connection read-only (`PRAGMA query_only`) while alive (a **read-only window**) and
/// restores the previous mode on drop, also when `post()` returns an error or panics (the
/// dispatcher catches panics and keeps using the connection).
///
/// SQLite checks `query_only` when a statement executes (in the opcode that starts a write
/// transaction), not when it is prepared, so statements cached earlier (`prepare_cached`) are
/// rejected as well. `SAVEPOINT`, `RELEASE` and `ROLLBACK TO` (the dry runs of `call_read`) are not
/// writes and keep working inside the request transaction.
///
/// **What a switch costs.** Changing the pragma expires every prepared statement of the connection
/// (SQLite `OP_Expire`), so each cached one is prepared again on its next use. With a window per
/// hook, a third of the statements of a seeding would be prepared again. So the windows of one read
/// phase share one switch: inside a [`ReadOnlyPhase`] a window that ends leaves the mode on, the
/// next window finds it on and switches nothing, and the hold lifts it once, before a write of the
/// platform ([`ReadOnlyPhase::writing`], [`ReadOnlyPhase::lower`]) or when it ends.
pub(crate) struct ReadOnlyWindow<'c> {
    conn: &'c rusqlite::Connection,
    /// Whether the platform made the connection read-only (this window, or an earlier window of the
    /// [`ReadOnlyPhase`] it runs in). If so, the platform may lift the mode
    /// ([`ReadOnlyWindow::lifted`]), and the window restores the previous mode when it ends.
    /// `false` means the connection was made read-only from outside (a nested build), so the mode
    /// is not the window's to lift or restore.
    ours: bool,
}

impl<'c> ReadOnlyWindow<'c> {
    pub(crate) fn enter(conn: &'c rusqlite::Connection) -> Result<Self> {
        let ours = if store::is_query_only(conn)? {
            raised_by_hold(conn)
        } else {
            // The buffer of the folds is written before the connection stops writing, so a reader
            // of the folds inside the window has nothing to flush (`ledger::folds`).
            crate::platform::ledger::folds::flush(conn)?;
            store::set_query_only(conn)?;
            true
        };
        Ok(ReadOnlyWindow { conn, ours })
    }

    /// If the platform made the connection read-only, runs `f` with it writable and makes it
    /// read-only again afterwards (also when `f` fails), because the delegates of a closing step
    /// (`StepCtx`) write through the write API of the platform. A window opened inside `f` restores
    /// the writable mode when it ends, also inside a hold. If the connection was made read-only
    /// from outside, `f` runs as it is.
    pub(crate) fn lifted<R>(&self, f: impl FnOnce() -> Result<R>) -> Result<R> {
        if !self.ours {
            return f();
        }
        lower(self.conn)?;
        let result = {
            let _writes = WritesInHold::enter(self.conn);
            f()
        };
        // The buffer of the folds is flushed into the tables before the window becomes read-only
        // again; the mode is restored whatever the flush returns.
        let flushed = crate::platform::ledger::folds::flush(self.conn);
        store::set_query_only(self.conn)?;
        flushed?;
        result
    }
}

impl Drop for ReadOnlyWindow<'_> {
    fn drop(&mut self) {
        if !self.ours {
            return;
        }
        // Inside the reads of a hold the mode stays on for the next window of the phase.
        if keep_in_hold(self.conn) {
            return;
        }
        lower_logged(self.conn);
    }
}

/// Lifts the read-only mode: the platform itself, the write guard refuses it to any other code.
fn lower(conn: &rusqlite::Connection) -> Result<()> {
    crate::platform::write_guard::platform_write(|| store::lift_query_only(conn))?;
    Ok(())
}

/// [`lower`] on a drop: a failure only goes to the log, because every later write of the call then
/// fails with `SQLITE_READONLY`, so the call is rolled back.
fn lower_logged(conn: &rusqlite::Connection) {
    if let Err(e) = lower(conn) {
        tracing::error!("cannot switch the connection back to read-write: {e}");
    }
}

/// An open [`ReadOnlyPhase`] of this thread.
struct Held {
    conn: *const rusqlite::Connection,
    /// Whether a window of the hold left the mode on; the hold lifts it.
    raised: bool,
    /// The number of writes of the platform running inside the hold now
    /// ([`ReadOnlyWindow::lifted`], [`ReadOnlyPhase::writing`], nested): a window inside one
    /// restores the writable mode itself.
    writes: usize,
}

thread_local! {
    /// The open holds of this thread, one per connection (a hold nested in another hold of the same
    /// connection is part of the outer one).
    static HOLDS: std::cell::RefCell<Vec<Held>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Runs `f` on the open hold of `conn`; `None` if there is no hold.
fn with_hold<R>(conn: &rusqlite::Connection, f: impl FnOnce(&mut Held) -> R) -> Option<R> {
    let conn = std::ptr::from_ref(conn);
    HOLDS.with(|h| {
        h.borrow_mut()
            .iter_mut()
            .find(|held| std::ptr::eq(held.conn, conn))
            .map(f)
    })
}

/// Whether the reads of a hold of `conn` are running now and one of its windows made the connection
/// read-only.
fn raised_by_hold(conn: &rusqlite::Connection) -> bool {
    // No hold: the mode is not the hold's.
    with_hold(conn, |held| held.writes == 0 && held.raised) == Some(true)
}

/// Called when a window of `conn` ends with the mode on. If the reads of a hold of `conn` are
/// running, the hold keeps the mode (`true`); otherwise the window lifts it itself (`false`).
fn keep_in_hold(conn: &rusqlite::Connection) -> bool {
    with_hold(conn, |held| {
        if held.writes > 0 {
            return false;
        }
        held.raised = true;
        true
    }) == Some(true)
}

/// The platform writes inside the hold of a connection while alive (see [`Held::writes`]).
struct WritesInHold<'c> {
    conn: &'c rusqlite::Connection,
    held: bool,
}

impl<'c> WritesInHold<'c> {
    fn enter(conn: &'c rusqlite::Connection) -> Self {
        let held = with_hold(conn, |held| held.writes += 1).is_some();
        WritesInHold { conn, held }
    }
}

impl Drop for WritesInHold<'_> {
    fn drop(&mut self) {
        if self.held {
            with_hold(self.conn, |held| {
                held.writes = held.writes.saturating_sub(1)
            });
        }
    }
}

/// One read phase of a call (the checks of a save, the steps of a closing): the read-only windows
/// opened inside it ([`ReadOnlyWindow`]) share one switch of `PRAGMA query_only`. The hold itself
/// switches nothing. The first window makes the connection read-only, and it stays so, also between
/// the windows (for the reads of the platform and the hooks of the owner, which only read by their
/// type), until the hold lifts the mode: before a write of the platform inside the phase
/// ([`ReadOnlyPhase::writing`]; a window inside the write restores the writable mode itself),
/// before the first write after the phase ([`ReadOnlyPhase::lower`]), or when it ends (also by an
/// error or a panic). A phase without a window switches nothing.
///
/// SQLite rejects a write of the platform made after a window of the hold and outside `writing`,
/// just like a write in a window, so the hold must be lowered or ended before the first write after
/// its reads. A hook that writes is still caught: each window compares the rejections and the
/// changes of the connection around its own call.
pub(crate) struct ReadOnlyPhase<'c> {
    conn: &'c rusqlite::Connection,
    /// Whether this hold registered the connection; `false` if it is inside another hold of the
    /// same connection, whose end lifts the mode.
    outer: bool,
}

impl<'c> ReadOnlyPhase<'c> {
    pub(crate) fn begin(conn: &'c rusqlite::Connection) -> Self {
        let outer = with_hold(conn, |_| ()).is_none();
        if outer {
            HOLDS.with(|h| {
                h.borrow_mut().push(Held {
                    conn: std::ptr::from_ref(conn),
                    raised: false,
                    writes: 0,
                })
            });
        }
        ReadOnlyPhase { conn, outer }
    }

    /// Lifts the mode that a window of the hold left on, before a write of the platform (does
    /// nothing if no window raised it); the next window raises it again.
    pub(crate) fn lower(&self) -> Result<()> {
        let raised = with_hold(self.conn, |held| std::mem::replace(&mut held.raised, false));
        if raised == Some(true) {
            lower(self.conn)?;
        }
        Ok(())
    }

    /// Runs `f`, a write of the platform inside the phase, with the connection writable
    /// ([`ReadOnlyPhase::lower`]). A window opened inside `f` restores the writable mode when it
    /// ends; the next window of the phase raises the mode again.
    pub(crate) fn writing<R>(&self, f: impl FnOnce() -> Result<R>) -> Result<R> {
        self.lower()?;
        let _writes = WritesInHold::enter(self.conn);
        f()
    }
}

impl Drop for ReadOnlyPhase<'_> {
    fn drop(&mut self) {
        if !self.outer {
            return;
        }
        if let Err(e) = self.lower() {
            tracing::error!("cannot switch the connection back to read-write: {e}");
        }
        let ptr = std::ptr::from_ref(self.conn);
        HOLDS.with(|h| h.borrow_mut().retain(|held| !std::ptr::eq(held.conn, ptr)));
    }
}

#[cfg(test)]
mod tests {
    use kernel::Id;
    use serde_json::json;

    use super::*;
    use crate::fields::Fields;
    use crate::gl::GlEntry;
    use crate::meta::DocumentTypeMeta;
    use crate::meta::FieldMeta;
    use crate::posting::read_ctx;
    use crate::testing::{FnDocument, TestApp};

    /// A table of the test module (not a core table: the guard of the core tables refuses a
    /// raw write of `pri_core_period_locks` before the read-only connection does).
    const INSERT_LOCK: &str = "INSERT INTO pri_test_locks(org_id) VALUES (?1)";

    /// A module helper that takes `&ReadCtx` and (wrongly) writes through a cached statement. Its
    /// table is opened as `write_own` opens it (the guard of the module tables lets it through), so
    /// it is the `query_only` of the posting that rejects it.
    fn write_lock(ctx: &ReadCtx<'_>, org: &Id) -> Result<()> {
        crate::platform::write_guard::dated_write("pri_test_locks", || {
            ctx.conn().prepare_cached(INSERT_LOCK)?.execute([org])
        })?;
        Ok(())
    }

    /// A raw write of a core table: refused by the guard of the core tables everywhere.
    fn write_core(ctx: &ReadCtx<'_>, org: &Id) -> Result<()> {
        ctx.conn().execute(
            "INSERT INTO pri_core_period_locks(org_id, lock_date) VALUES (?1, '2020-01-31')",
            [org],
        )?;
        Ok(())
    }

    fn entry(doc: &Document) -> Result<MovementSet> {
        let mut set = MovementSet::new();
        set.entry(GlEntry::new("92", "631", doc.header.get_amount("amount")?));
        Ok(set)
    }

    fn meta(code: &str, label: &str) -> DocumentTypeMeta {
        DocumentTypeMeta::new(code, label, label, "test")
            .field(FieldMeta::amount("amount", "Сума").required())
    }

    fn app() -> TestApp {
        TestApp::builder()
            .configure(|m| {
                const LOCKS: &[store::Migration] = &[store::Migration::new(
                    "test_locks_001",
                    "CREATE TABLE pri_test_locks (org_id TEXT NOT NULL)",
                )];
                const TABLES: &[crate::storage::Table] =
                    &[crate::table! { tier: Primary, owner: test, entity: locks }];
                m.tables(TABLES);
                m.migrations(LOCKS);
                let mut app = m.app().core();
                app.rpc(
                    "test.countLocks",
                    "Читання",
                    crate::usecase::Access::Public,
                    |ctx, _| {
                        let n: i64 = ctx
                            .conn()
                            .prepare_cached("SELECT COUNT(*) FROM pri_test_locks")?
                            .query_row([], |r| r.get(0))?;
                        Ok(json!(n))
                    },
                );
                app.rpc(
                    "test.writeCore",
                    "Запис у таблицю ядра",
                    crate::usecase::Access::Public,
                    |ctx, params| {
                        let org: Id = serde_json::from_value(params["org"].clone())?;
                        write_core(&ctx.read(), &org)?;
                        Ok(json!(true))
                    },
                );
                app.document(FnDocument::new(
                    meta("test_core", "Пише в ядро"),
                    |ctx, d| {
                        write_core(read_ctx(ctx.reads()), &d.org)?;
                        entry(d)
                    },
                ));
                app.rpc(
                    "test.writeLock",
                    "Запис",
                    crate::usecase::Access::Public,
                    |ctx, params| {
                        let org: Id = serde_json::from_value(params["org"].clone())?;
                        write_lock(&ctx.read(), &org)?;
                        Ok(json!(true))
                    },
                );
                app.document(FnDocument::new(
                    meta("test_plain", "Звичайний"),
                    |_, d| entry(d),
                ));
                app.document(FnDocument::new(meta("test_write", "Пише"), |ctx, d| {
                    write_lock(read_ctx(ctx.reads()), &d.org)?;
                    entry(d)
                }));
                app.document(FnDocument::new(
                    meta("test_swallow", "Ковтає"),
                    |ctx, d| {
                        // The refusal is swallowed: the guard still reports the attempt.
                        let _ = write_lock(read_ctx(ctx.reads()), &d.org);
                        entry(d)
                    },
                ));
                app.document(FnDocument::new(
                    meta("test_reads", "Читає"),
                    |ctx, d| {
                        let read = read_ctx(ctx.reads());
                        // `call_read` runs in a dry run: SAVEPOINT / ROLLBACK TO / RELEASE inside
                        // the request transaction keep working on a read-only connection
                        let n = read.call_read("test.countLocks", json!({}))?;
                        assert_eq!(n, Some(json!(0)));
                        read.conn().execute_batch("SAVEPOINT own; RELEASE own;")?;
                        entry(d)
                    },
                ));
                app.document(FnDocument::new(
                    meta("test_rpc_write", "RPC пише"),
                    |ctx, d| {
                        let read = read_ctx(ctx.reads());
                        read.call_read("test.writeLock", json!({"org": d.org}))?;
                        entry(d)
                    },
                ));
                app.document(FnDocument::new(meta("test_panic", "Падає"), |_, _| {
                    panic!("post() of a test document failed")
                }));
            })
            .build()
    }

    fn query_only(t: &TestApp) -> bool {
        t.conn
            .pragma_query_value(None, "query_only", |r| r.get(0))
            .unwrap()
    }

    fn post(t: &mut TestApp, ty: &str, org: Id) -> std::result::Result<Id, String> {
        let doc = t.doc_json(ty, org, "2026-03-02", json!({"amount": "100"}), json!({}));
        t.call("doc.save", json!({"doc": doc, "post": true}))
            .map(|v| Id::parse(v["id"].as_str().unwrap()).unwrap())
            .map_err(|e| {
                assert_eq!(e.code, -32603, "{}", e.message);
                e.message
            })
    }

    #[test]
    fn a_write_in_post_is_refused_and_names_the_document_type() {
        let mut t = app();
        let org = t.org("ТОВ «Тест»");
        // The statement is prepared and cached before posting: query_only refuses it anyway.
        crate::platform::write_guard::dated_write("pri_test_locks", || {
            t.conn.prepare_cached(INSERT_LOCK).map(drop)
        })
        .unwrap();
        for (ty, label) in [
            ("test_write", "«Пише»"),
            ("test_swallow", "«Ковтає»"),
            ("test_rpc_write", "«RPC пише»"),
            ("test_core", "«Пише в ядро»"),
        ] {
            let e = post(&mut t, ty, org).expect_err(ty);
            assert!(
                e.contains(&format!(
                    "проведення документа {label} (`{ty}`) намагалося записати в базу даних"
                )),
                "{e}"
            );
            // Nothing was written and the connection is writable again.
            assert!(!query_only(&t), "{ty}");
            for table in ["pri_test_locks", "pri_core_period_locks"] {
                let locks: i64 = t
                    .conn
                    .prepare_cached(&format!("SELECT COUNT(*) FROM {table}"))
                    .unwrap()
                    .query_row([], |r| r.get(0))
                    .unwrap();
                assert_eq!(locks, 0, "{ty}");
            }
        }
        // The same helper writes its own table outside post().
        t.ok("test.writeLock", json!({"org": org}));
        crate::platform::write_guard::unguarded(|| {
            t.conn.execute("DELETE FROM pri_test_locks", [])
        })
        .unwrap();
        // A raw write of a core table is refused outside post() too, with a clear message.
        let e = t.err("test.writeCore", json!({"org": org}));
        assert!(
            e.message.contains(
                "запис у таблицю ядра «pri_core_period_locks» (INSERT) поза API запису платформи"
            ),
            "{}",
            e.message
        );
        let id = post(&mut t, "test_plain", org).unwrap();
        assert_eq!(t.entry_triples(id).len(), 1);
    }

    #[test]
    fn a_reading_post_works_and_the_mode_does_not_leak() {
        let mut t = app();
        let org = t.org("ТОВ «Тест»");
        let id = post(&mut t, "test_reads", org).unwrap();
        assert_eq!(t.entry_triples(id).len(), 1);
        assert!(!query_only(&t));
        // A panic inside post(): the dispatcher reports it, the mode is restored.
        let e = post(&mut t, "test_panic", org).expect_err("panic");
        assert!(e.contains("збій обробника методу «doc.save»"), "{e}");
        assert!(!query_only(&t));
        let id = post(&mut t, "test_plain", org).unwrap();
        assert_eq!(t.entry_triples(id).len(), 1);
    }

    #[test]
    fn a_nested_build_keeps_the_connection_read_only_to_the_end() {
        let mut t = app();
        let org = t.org("ТОВ «Тест»");
        let doc = t.doc_json(
            "test_plain",
            org,
            "2026-03-02",
            json!({"amount": "5"}),
            json!({}),
        );
        let saved = t.save_doc(doc, false);
        let doc = t.doc(Id::parse(saved["id"].as_str().unwrap()).unwrap());
        t.read(|ctx| {
            let app = ctx.app();
            let outer = PostingCtx::new(*ctx, &doc);
            let _guard = ReadOnlyWindow::enter(ctx.conn())?;
            let set = outer.build(app.document_type("test_plain")?)?;
            assert_eq!(set.gl.len(), 1);
            // The inner build found the connection read-only and left it so.
            let on: bool = ctx
                .conn()
                .pragma_query_value(None, "query_only", |r| r.get(0))?;
            assert!(on);
            Ok(())
        });
        assert!(!query_only(&t));
    }

    /// Whether a bare connection is read-only.
    fn on(conn: &rusqlite::Connection) -> bool {
        conn.pragma_query_value(None, "query_only", |r| r.get(0))
            .unwrap()
    }

    /// Tries a write on a bare connection and returns whether SQLite let it through.
    fn writes(conn: &rusqlite::Connection) -> bool {
        conn.execute("INSERT INTO t(x) VALUES (1)", []).is_ok()
    }

    #[test]
    fn the_windows_of_a_hold_share_one_switch_and_the_writes_inside_it_get_a_writable_mode() {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        conn.execute_batch("CREATE TABLE t(x)").unwrap();
        // How many times a cached statement was prepared again (every switch expires it).
        let prepared_again = || {
            let mut st = conn.prepare_cached("SELECT count(*) FROM t").unwrap();
            st.query_row([], |r| r.get::<_, i64>(0)).unwrap();
            st.get_status(rusqlite::StatementStatus::RePrepare)
        };
        let hold = ReadOnlyPhase::begin(&conn);
        // No window yet: the hold switched nothing.
        assert!(!on(&conn) && writes(&conn));
        drop(ReadOnlyWindow::enter(&conn).unwrap());
        // The first window left the mode on for the phase: a write is refused.
        assert!(on(&conn) && !writes(&conn));
        // The next windows find it on and switch nothing: the cached statement is not expired.
        let before = prepared_again();
        let window = ReadOnlyWindow::enter(&conn).unwrap();
        assert_eq!(prepared_again(), before);
        // A delegate writes; a window inside it restores the writable mode.
        window
            .lifted(|| {
                assert!(writes(&conn));
                drop(ReadOnlyWindow::enter(&conn).unwrap());
                assert!(
                    writes(&conn),
                    "a window inside a lifted write left the mode on"
                );
                Ok(())
            })
            .unwrap();
        assert!(on(&conn) && !writes(&conn));
        drop(window);
        assert!(on(&conn));
        // A write of the platform inside the phase, with a window of a calculator inside it.
        hold.writing(|| {
            assert!(writes(&conn));
            drop(ReadOnlyWindow::enter(&conn).unwrap());
            assert!(
                writes(&conn),
                "a window inside a write of the hold left the mode on"
            );
            Ok(())
        })
        .unwrap();
        // The next window raises the mode again, and the end of the hold lifts it.
        drop(ReadOnlyWindow::enter(&conn).unwrap());
        assert!(on(&conn));
        drop(hold);
        assert!(!on(&conn) && writes(&conn));
        // Without a hold every window restores the mode.
        drop(ReadOnlyWindow::enter(&conn).unwrap());
        assert!(!on(&conn));
    }

    #[test]
    fn a_hold_inside_a_read_only_connection_never_lifts_it() {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        conn.execute_batch("CREATE TABLE t(x); PRAGMA query_only = 1")
            .unwrap();
        let hold = ReadOnlyPhase::begin(&conn);
        let window = ReadOnlyWindow::enter(&conn).unwrap();
        // Read-only from outside: neither a delegate nor a write of the phase lifts it.
        let wrote = window.lifted(|| Ok(writes(&conn))).unwrap();
        assert!(!wrote);
        drop(window);
        let wrote = hold.writing(|| Ok(writes(&conn))).unwrap();
        assert!(!wrote);
        drop(hold);
        assert!(on(&conn));
    }
}
