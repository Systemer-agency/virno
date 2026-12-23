//! Execution contexts.
//!
//! * [`ReadCtx`] — read access to the database and the application registry.
//! * [`WriteCtx`] — a `ReadCtx` inside a transaction plus write operations; it also collects
//!   change notifications (`notify.changed`) and dirty register keys for calculators.
//!
//! Domain read APIs (catalogs, accounts, balances, parameters, …) are implemented on `ReadCtx`
//! in the respective modules of this crate; `WriteCtx` dereferences to `ReadCtx`.

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::ops::Deref;
use std::sync::LazyLock;

use chrono::NaiveDate;
use kernel::{Id, Moment};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
// This import is for the params of `call_read`, the one method here that only tests call.
#[cfg(any(test, feature = "test-stubs"))]
use serde_json::Value;

use crate::app::App;
use crate::audit::OpState;
use crate::error::{Error, Result};

/// Who makes a call: the user of the login session, or the built-in «Система» for CLI commands,
/// seeders, accounting scenarios and requests without a session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Actor {
    pub user_id: Id,
    pub user_name: String,
    /// Public id of the login session (`sys_core_auth_sessions.id`).
    pub session_id: Option<String>,
    /// `"local"` or the client's IP address.
    pub client: String,
    /// The grant of the agent token used for the call; the dispatcher checks every method against
    /// it ([`crate::platform::api::access`]). `None` for a user or «Система».
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<crate::users::AgentGrant>,
}

static SYSTEM_ACTOR: LazyLock<Actor> = LazyLock::new(|| Actor {
    user_id: crate::users::SYSTEM_USER,
    user_name: crate::users::SYSTEM_USER_NAME.to_string(),
    session_id: None,
    client: String::new(),
    agent: None,
});

impl Actor {
    /// The built-in user «Система».
    pub fn system() -> &'static Actor {
        &SYSTEM_ACTOR
    }

    pub fn is_system(&self) -> bool {
        self.user_id == crate::users::SYSTEM_USER
    }

    /// An actor of a user without a session (tests, YAML `user:` steps).
    pub fn user(user_id: Id, user_name: impl Into<String>) -> Actor {
        Actor {
            user_id,
            user_name: user_name.into(),
            session_id: None,
            client: String::new(),
            agent: None,
        }
    }

    /// `SYSTEM`, `AGENT` (a call with an agent token: the user acts through an AI agent) or
    /// `PERSON` (`pri_core_audit_operations.actor_kind`).
    pub fn kind(&self) -> ActorKind {
        if self.is_system() {
            ActorKind::System
        } else if self.agent.is_some() {
            ActorKind::Agent
        } else {
            ActorKind::Person
        }
    }
}

/// Who performed an audited operation ([`Actor::kind`], `pri_core_audit_operations.actor_kind`).
///
/// The list is open: the column has no `CHECK` because SQLite cannot change a `CHECK` with `ALTER`,
/// and actor kinds and token accesses will grow after the launch (an integration user, a role
/// token). The writer takes the enum, so only its values are written; any other code is a read
/// error.
#[derive(Debug, Clone, Copy, PartialEq, Eq, crate::CodeEnum)]
pub enum ActorKind {
    /// «Система»: a context the platform made itself.
    #[value(code = "SYSTEM")]
    System,
    /// A user in a program session.
    #[value(code = "PERSON")]
    Person,
    /// A user acting through an AI agent (a call with an agent token).
    #[value(code = "AGENT")]
    Agent,
}

/// Read-only context.
#[derive(Clone, Copy)]
pub struct ReadCtx<'a> {
    app: &'a App,
    conn: &'a Connection,
    actor: &'a Actor,
    /// The explicit operation that may write into the locked period of an organization (the
    /// closing run of a month, `WriteCtx::with_period_key`): its days are open for this call.
    pub(crate) period_key: Option<crate::platform::integrity::PeriodKey>,
    /// Collects calculation traces ([`ReadCtx::explain`]); set only for the passes the platform
    /// records.
    explain: Option<&'a crate::platform::explain::ExplainSink>,
    /// The actor's permissions that the dispatcher computed for the call ([`ReadCtx::access`]);
    /// `None` for a context the platform made itself («Система»).
    access: Option<&'a crate::platform::access::AccessView>,
    /// Marks that this context is inside a checked call (or belongs to the composition root): only
    /// then can it call a method from code (`WriteCtx::call_method`). `None` for a context the
    /// platform made itself (seeders, migrations, service writes).
    within: Option<&'a crate::platform::api::access::key::Within<'a>>,
    /// The call's memo ([`crate::platform::memo::CallMemo`]) of the names it has read; `None` for a
    /// context the platform made itself.
    memo: Option<&'a crate::platform::memo::CallMemo>,
}

impl<'a> ReadCtx<'a> {
    /// A context of «Система».
    pub fn new(app: &'a App, conn: &'a Connection) -> Self {
        ReadCtx {
            app,
            conn,
            actor: Actor::system(),
            period_key: None,
            explain: None,
            access: None,
            within: None,
            memo: None,
        }
    }

    /// A context of `actor`.
    pub fn with_actor(app: &'a App, conn: &'a Connection, actor: &'a Actor) -> Self {
        ReadCtx {
            app,
            conn,
            actor,
            period_key: None,
            explain: None,
            access: None,
            within: None,
            memo: None,
        }
    }

    /// The calculation trace collector. It is on while the platform records the pass that calls the
    /// code (the recalculation in `doc.save`, `DocumentType::explain_filled`) and off everywhere
    /// else, where `ctx.explain().calc()` is `Calc::off()` and `put` stores nothing
    /// ([`crate::platform::explain`]).
    pub fn explain(&self) -> crate::platform::explain::Explain<'a> {
        crate::platform::explain::Explain::of(self.explain)
    }

    /// The same context with the collector `sink` on.
    pub(crate) fn with_explain<'s>(
        self,
        sink: &'s crate::platform::explain::ExplainSink,
    ) -> ReadCtx<'s>
    where
        'a: 's,
    {
        ReadCtx {
            app: self.app,
            conn: self.conn,
            actor: self.actor,
            period_key: self.period_key,
            explain: Some(sink),
            access: self.access,
            within: self.within,
            memo: self.memo,
        }
    }

    /// The caller's permissions, by which a use case filters what it reads
    /// (`ctx.access().can(..)`); the dispatcher has already checked that the call is allowed. In a
    /// «Система» scope (derived code, [`crate::platform::acting::as_system`]) and in a context the
    /// platform made itself, it holds every permission.
    pub fn access(&self) -> &'a crate::platform::access::AccessView {
        match self.access {
            Some(v) if !crate::platform::acting::in_system() => v,
            Some(_) | None => self.app.system_view(),
        }
    }

    /// Who makes the call.
    pub fn actor(&self) -> &'a Actor {
        self.actor
    }

    /// The application registry.
    pub fn app(&self) -> &'a App {
        self.app
    }

    /// The context's connection, for the platform only (writers and core reads). A module gets
    /// none: it reads its own tables through `own_tables()` and writes them through
    /// [`WriteCtx::write_own`].
    ///
    /// While a verdict captures its inputs, a read of the connection is unclassified (any change of
    /// the organization, `platform::verdict::capture`) unless a typed read is open.
    pub(crate) fn conn(&self) -> &'a Connection {
        crate::platform::verdict::capture::raw(self.conn);
        self.conn
    }

    /// The connection as the key of input captures and remembered verdicts (`platform::verdict`),
    /// not for reading.
    pub(crate) fn capture_key(&self) -> &'a Connection {
        self.conn
    }

    /// The connection, for test code only (a fixture, checking a row the test wrote). It is not
    /// built without the `test-stubs` feature, so no module in a release can reach it.
    #[cfg(any(test, feature = "test-stubs"))]
    pub fn test_conn(&self) -> &'a Connection {
        self.conn
    }

    /// The same context marked as inside a checked call (or belonging to the composition root),
    /// which may call a method from code. Only the access module makes a mark
    /// ([`crate::platform::api::access::key::Within`]): from the proof of a call, from the root
    /// with `&mut App`, or from test code. Only tests mark a standalone read context; the
    /// dispatcher and the root mark a write context ([`WriteCtx::within`]).
    #[cfg(any(test, feature = "test-stubs"))]
    pub(crate) fn within(
        mut self,
        within: &'a crate::platform::api::access::key::Within<'a>,
    ) -> Self {
        self.within = Some(within);
        self
    }

    /// This context's mark, for the key of a method call made from code
    /// ([`crate::platform::api::access::key::nested`]).
    pub(in crate::platform) fn mark(
        &self,
    ) -> Option<&'a crate::platform::api::access::key::Within<'a>> {
        self.within
    }

    /// The memory of the call ([`crate::platform::memo::CallMemo`]); `None` outside a call of
    /// the dispatcher.
    pub(crate) fn memo(&self) -> Option<&'a crate::platform::memo::CallMemo> {
        self.memo
    }

    /// Current business date.
    pub fn today(&self) -> NaiveDate {
        self.app.today()
    }

    /// The timestamp of an operation made now (`created_at`, `updated_at`, the journals), from the
    /// application clock in one format ([`crate::Stamp`]; available on `WriteCtx` too, through
    /// `Deref`).
    pub fn stamp(&self) -> crate::Stamp {
        self.app.stamp()
    }

    /// A write context on this context's connection, with its actor, permissions and mark, for the
    /// dry run of a read call to a public method from an over-ledger module's handler
    /// ([`crate::platform::extension_module::HostRead::call`]).
    pub(crate) fn nested_write(&self) -> WriteCtx<'a> {
        let mut ctx = self.marked_write();
        ctx.read.access = self.access;
        ctx
    }

    /// A write context on this context's connection, with its actor and the mark of this read
    /// context, so a call from it stays inside the same checked call (the only place that makes
    /// such a context, `access::key_sites`).
    fn marked_write(&self) -> WriteCtx<'a> {
        let mut ctx = WriteCtx::with_actor(self.app, self.conn, self.actor);
        ctx.read.within = self.within;
        ctx
    }

    /// Calls the registered RPC method `method` (usually another module's) for reading, from a
    /// report, a print form or other read-only code. RPC handlers take a write context, so the call
    /// runs inside a dry run on the same connection, and everything the handler writes is rolled
    /// back. Returns `None` if no module registered the method (that module is not part of the
    /// application); handler errors are returned as is ([`WriteCtx::dry_call_method`]). Internal
    /// and built only with the test features (tests call `engine::testing::call_read`): a module
    /// reads another module's data through a port, not by method name.
    #[cfg(any(test, feature = "test-stubs"))]
    pub(crate) fn call_read(&self, method: &str, params: Value) -> Result<Option<Value>> {
        if self.app.rpc_method(method).is_none() {
            return Ok(None);
        }
        // With this read context's mark, the call stays inside the same checked call.
        self.marked_write().dry_call_method(method, params)
    }
}

/// One change of a call, written to the change feed (`changes.since`) with the commit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Change {
    /// The code of an object kind in the application registry ([`crate::App::audit_entities`]):
    /// `DOCUMENT`, `CATALOG`, `PERIOD`, `RATES`, `POLICY`, `SYSTEM` or one a module declares; `*`
    /// means the whole database (a change the server records itself, `App::record_changes`).
    pub entity: String,
    pub id: String,
    /// `SAVED`, `POSTED`, `UNPOSTED`, `DELETED`, `UNDELETED`, `CHANGED`, …
    pub action: String,
    /// Who made the change (set by the dispatcher).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<ChangeAuthor>,
    /// The database of the change (set by the server).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<String>,
}

impl Change {
    pub fn new(
        entity: impl Into<String>,
        id: impl Into<String>,
        action: impl Into<String>,
    ) -> Self {
        Change {
            entity: entity.into(),
            id: id.into(),
            action: action.into(),
            by: None,
            base: None,
        }
    }
}

/// The author of a change in `notify.changed`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChangeAuthor {
    pub user_id: Id,
    pub name: String,
    #[serde(default)]
    pub session_id: Option<String>,
}

impl From<&Actor> for ChangeAuthor {
    fn from(a: &Actor) -> Self {
        ChangeAuthor {
            user_id: a.user_id,
            name: a.user_name.clone(),
            session_id: a.session_id.clone(),
        }
    }
}

thread_local! {
    /// Row changes rolled back by probes and failed savepoints on this thread; the dispatcher
    /// subtracts them from `total_changes` to tell whether a call actually changed the database.
    static DISCARDED: Cell<u64> = const { Cell::new(0) };
}

/// A point of the row-change counters of a connection: what `total_changes` and the discarded
/// rows of this thread were at the start of a call or a savepoint.
#[derive(Debug, Clone, Copy)]
pub(crate) struct ChangeMark {
    total: u64,
    discarded: u64,
}

impl ChangeMark {
    /// The current counters of `conn`.
    pub(crate) fn now(conn: &Connection) -> Self {
        ChangeMark {
            total: conn.total_changes(),
            discarded: DISCARDED.with(Cell::get),
        }
    }

    /// Rows of `conn` changed since the mark, including discarded ones.
    fn changed_since(self, conn: &Connection) -> u64 {
        // `total_changes` of a connection only grows
        conn.total_changes().saturating_sub(self.total)
    }

    /// Rows of `conn` changed since the mark and not rolled back by probes and failed
    /// savepoints.
    pub(crate) fn kept_since(self, conn: &Connection) -> u64 {
        // Rows discarded since the mark are part of the changed rows (both are counted on this
        // connection), so the difference is never negative; if it were, the call would have kept no
        // changes.
        let discarded = DISCARDED.with(Cell::get).saturating_sub(self.discarded);
        self.changed_since(conn).saturating_sub(discarded)
    }

    /// Counts the rows of `conn` changed since the mark as discarded, overwriting what nested
    /// scopes added, because their rows are part of the changed ones.
    fn discard_since(self, conn: &Connection) {
        let changed = self.changed_since(conn);
        DISCARDED.with(|d| d.set(self.discarded.saturating_add(changed)));
    }
}

/// Runs `f` on `conn` without counting the rows it changes as changes of the call. This is for the
/// task queue state that a computation writes (`platform::steps::computation`: its task row and
/// cursor), which does not count as a change of the database. The call commits those rows but
/// writes no journal operation or feed entry for them, and a method declared without changes
/// (`x-effect: NONE`) may keep them.
pub(crate) fn uncounted<T>(conn: &Connection, f: impl FnOnce() -> T) -> T {
    let mark = ChangeMark::now(conn);
    let out = f();
    mark.discard_since(conn);
    out
}

/// A register key touched by a write; consumed by calculators.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirtyEntry {
    pub register: String,
    pub org: Id,
    /// Values of all dimensions of the register (`d1..dN`).
    pub dims: Vec<Option<String>>,
    pub moment: Moment,
    /// The part of the posting that produced the change (`primary` or a calculator code).
    pub part: String,
    /// The engine removed the movements itself (unpost, repost, deletion mark, policy change), so
    /// the key is delivered to every watching calculator, including the one whose `code()` equals
    /// `part`, because its derived movements disappeared without it removing them.
    pub by_engine: bool,
    /// If set, the key is delivered only to this calculator: it is the key of a recorder whose
    /// entries another calculator changed on accounts this one watches
    /// (`Calculator::watches_entries`). `None` delivers it to every calculator watching the
    /// register.
    pub for_calculator: Option<String>,
    /// The recorder whose rows changed in the write or deletion that made the key dirty. `None`
    /// means a change in what calculators read that is not a row of one recorder (an information
    /// register record or a card they declare, `platform::ledger::calc_reads`; the dependents of a
    /// sealed document). A key that is dirty only because of rows of recorders whose propagation
    /// the engine verifies is first replayed through their moments
    /// ([`crate::platform::ledger::cutoff`]).
    pub recorder: Option<Id>,
}

/// Entries a running calculator wrote or deleted on a recorder (see
/// `Calculator::watches_entries`): the accounts of both sides.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct EntryTouch {
    pub recorder: Id,
    pub writer: String,
    pub accounts: Vec<String>,
}

/// A context with write access. Only the platform creates it: the dispatcher for every RPC call
/// (one transaction per call), `App::init` for seeders, [`App::write_as_module`] for the
/// composition root, and the test harness.
pub struct WriteCtx<'a> {
    read: ReadCtx<'a>,
    changes: Vec<Change>,
    dirty: Vec<DirtyEntry>,
    /// The currently running calculator (`run_calculators`) and the entries it touched on accounts
    /// that other calculators watch (`Calculator::watches_entries`).
    pub(crate) entry_writer: Option<String>,
    pub(crate) entry_touches: Vec<EntryTouch>,
    /// Recorders whose movements or entries this transaction wrote or deleted, in order
    /// ([`WriteCtx::check_invariants`] checks them before the commit).
    touched: Vec<Id>,
    touched_set: HashSet<Id>,
    /// Types of the documents this transaction moves through the pipeline (`WriteCtx::transition`),
    /// so a calculator can get the type of such a recorder without reading the document back
    /// ([`WriteCtx::recorder_type`]).
    transited: HashMap<Id, String>,
    /// The state of the recorders before their first write and the primary writes, for the
    /// differential check before the commit (`integrity::commit`).
    pub(crate) integrity: crate::platform::integrity::TxIntegrity,
    savepoint_depth: usize,
    /// Set once a savepoint finds the transaction lost ([`Error::Fatal`]); nothing writes after
    /// that.
    lost: bool,
    /// The audit operation of this call.
    pub(crate) op: OpState,
    /// Documents whose module marks this call touched ([`crate::platform::marks`]), recomputed
    /// before the commit.
    pub(crate) marks: crate::platform::marks::MarkEvents,
    /// Reads of a source's derived rows shared by the calculators of one call (the documents with
    /// cost corrections on a key, read by both the minimum base and п. 198.5 ПКУ,
    /// [`crate::platform::ledger::derived::DerivedTx::memo_recorders`]), keyed by the source and
    /// the read key. An entry is dropped when that source writes or deletes a movement, or a
    /// savepoint rolls back.
    pub(crate) derived_memo:
        std::collections::HashMap<(String, String), std::collections::BTreeSet<kernel::Id>>,
    /// Recorders whose propagation through the calculators is cut off early while their rows come
    /// out unchanged ([`crate::platform::ledger::cutoff`]).
    pub(crate) cutoff: crate::platform::ledger::cutoff::Cutoffs,
    /// The authors of the rows this transaction writes (the versions of the modules, read once,
    /// [`crate::platform::ledger::writer::author`]).
    pub(crate) authors: crate::platform::ledger::writer::author::Authors,
}

impl<'a> Deref for WriteCtx<'a> {
    type Target = ReadCtx<'a>;
    fn deref(&self) -> &ReadCtx<'a> {
        &self.read
    }
}

impl<'a> WriteCtx<'a> {
    /// The application registry, for the whole call (also while the context is borrowed
    /// mutably later; [`crate::PostingReads::app`] borrows the context).
    pub fn app(&self) -> &'a App {
        self.read.app()
    }

    /// `conn` must be inside a transaction owned by the caller.
    ///
    /// Internal: a context made here has no module and an empty scope, so the checks of an
    /// information register's owner, a calculator's scope and a closing step's outcome would see a
    /// «code without a module». Module code gets its context from the platform: the dispatcher runs
    /// a method as its module, `App::init` runs a seeder as its module, and
    /// [`App::write_as_module`] runs composition root code (the server's print samples) as the
    /// module it names; tests make one with `engine::testing::write_ctx`.
    pub(crate) fn new(app: &'a App, conn: &'a Connection) -> Self {
        Self::with_actor(app, conn, Actor::system())
    }

    /// A write context of `actor` (internal, as [`WriteCtx::new`]).
    pub(crate) fn with_actor(app: &'a App, conn: &'a Connection, actor: &'a Actor) -> Self {
        WriteCtx {
            read: ReadCtx::with_actor(app, conn, actor),
            changes: Vec::new(),
            dirty: Vec::new(),
            entry_writer: None,
            entry_touches: Vec::new(),
            touched: Vec::new(),
            touched_set: HashSet::new(),
            transited: HashMap::new(),
            integrity: Default::default(),
            savepoint_depth: 0,
            lost: false,
            op: OpState::default(),
            marks: Default::default(),
            derived_memo: Default::default(),
            cutoff: Default::default(),
            authors: Default::default(),
        }
    }

    /// The read-only view of this context.
    pub fn read(&self) -> ReadCtx<'a> {
        self.read
    }

    /// The same context with its actor's permissions (set by the dispatcher).
    pub(crate) fn with_view(mut self, view: &'a crate::platform::access::AccessView) -> Self {
        self.read.access = Some(view);
        self
    }

    /// The same context marked as inside a checked call (or belonging to the composition root),
    /// which may call a method from code ([`WriteCtx::call_method`]).
    pub(crate) fn within(
        mut self,
        within: &'a crate::platform::api::access::key::Within<'a>,
    ) -> Self {
        self.read.within = Some(within);
        self
    }

    /// Replaces the explicit operation of the locked period of this context
    /// (`WriteCtx::with_period_key`) and returns the previous one.
    pub(crate) fn swap_period_key(
        &mut self,
        key: Option<crate::platform::integrity::PeriodKey>,
    ) -> Option<crate::platform::integrity::PeriodKey> {
        std::mem::replace(&mut self.read.period_key, key)
    }

    /// The same context with its call's memo ([`crate::platform::memo::CallMemo`]).
    pub(crate) fn with_memo(mut self, memo: &'a crate::platform::memo::CallMemo) -> Self {
        self.read.memo = Some(memo);
        self
    }

    /// Records a change notification: it goes into the change feed (`changes.since`) with the
    /// commit. The call memo forgets what it has read, because the change may rename what it named.
    /// `entity` is a kind of object from the app's registry ([`crate::App::audit_entities`]): a
    /// change of a kind that no manifest names fails the call (`App::declared_entity_of`). A change
    /// of a journaled kind that has no journal record of its own becomes a generic record in the
    /// change journal.
    pub fn notify(
        &mut self,
        entity: impl Into<crate::audit::EntityKind>,
        id: impl ToString,
        action: &str,
    ) {
        if let Some(memo) = self.read.memo {
            memo.forget();
        }
        let change = Change::new(entity.into().code(), id.to_string(), action);
        if !self.changes.contains(&change) {
            self.changes.push(change);
        }
    }

    /// Changes collected so far.
    pub fn changes(&self) -> &[Change] {
        &self.changes
    }

    pub(crate) fn take_changes(&mut self) -> Vec<Change> {
        std::mem::take(&mut self.changes)
    }

    pub(crate) fn mark_dirty(&mut self, entry: DirtyEntry) {
        self.dirty.push(entry);
    }

    pub(crate) fn take_dirty(&mut self) -> Vec<DirtyEntry> {
        std::mem::take(&mut self.dirty)
    }

    /// Whether a key waits for the calculators (the next `run_calculators` has work).
    pub(crate) fn has_dirty(&self) -> bool {
        !self.dirty.is_empty()
    }

    /// Notes that the movements or entries of a recorder changed in this transaction.
    pub(crate) fn touch(&mut self, recorder: &Id) {
        if self.touched_set.insert(*recorder) {
            self.touched.push(*recorder);
        }
    }

    /// Notes the type of a document the pipeline moves (`WriteCtx::transition`).
    pub(crate) fn note_transited(&mut self, doc: &crate::document::Document) {
        self.transited.insert(doc.id, doc.doc_type.clone());
    }

    /// The type code of document `id` (`None` if there is no such document): from memory for a
    /// document this transaction moves through the pipeline, otherwise read
    /// ([`ReadCtx::document_type_of`]). A calculator replaying a key's recorders asks it for the
    /// recorder just posted without one more statement in the write phase.
    pub(crate) fn recorder_type(&self, id: &Id) -> Result<Option<String>> {
        match self.transited.get(id) {
            Some(t) => Ok(Some(t.clone())),
            None => self.read.document_type_of(id),
        }
    }

    /// Recorders whose movements or entries changed in this transaction so far.
    pub fn touched_recorders(&self) -> &[Id] {
        &self.touched
    }

    pub(crate) fn take_touched(&mut self) -> Vec<Id> {
        self.touched_set.clear();
        std::mem::take(&mut self.touched)
    }

    /// Forgets the recorders touched after the first `len` (their writes were rolled back).
    fn untouch_after(&mut self, len: usize) {
        if len < self.touched.len() {
            for id in self.touched.drain(len..) {
                self.touched_set.remove(&id);
            }
        }
    }

    /// Opens a savepoint. The guard derefs to this context, and [`Savepoint::release`] or
    /// [`Savepoint::rollback`] consumes it, so nothing can write through it afterwards. If it is
    /// dropped without either, it rolls back. Fails with [`Error::Fatal`] once a savepoint of this
    /// context has found its transaction lost.
    pub fn begin_savepoint<'c>(&'c mut self) -> Result<Savepoint<'c, 'a>> {
        self.open_scope(ScopeKind::Savepoint)
    }

    /// Runs `f` inside a savepoint. On error, everything `f` wrote is rolled back (including
    /// collected notifications, dirty keys, touched recorders, integrity state and the audit
    /// operation) and the error is returned. If the transaction is lost during `f` (SQLite rolled
    /// it back by itself), the error is [`Error::Fatal`], regardless of what `f` returned.
    pub fn savepoint<R>(&mut self, f: impl FnOnce(&mut WriteCtx<'a>) -> Result<R>) -> Result<R> {
        self.try_savepoint(f)?
    }

    /// [`WriteCtx::savepoint`] for a loop that continues after an item fails (a repost, an import,
    /// a batch). The outer `Err` is only [`Error::Fatal`]: the transaction is lost and the loop
    /// must end with it (`?`). The inner result is the item's, and its writes are rolled back on
    /// `Err`. The type keeps the two apart, so a loop cannot add the fatal error to its list of
    /// failed items by matching a single `Result`.
    pub fn try_savepoint<R>(
        &mut self,
        f: impl FnOnce(&mut WriteCtx<'a>) -> Result<R>,
    ) -> Result<Result<R>> {
        let mut sp = self.begin_savepoint()?;
        let result = f(&mut sp);
        match result {
            Ok(v) => {
                sp.release()?;
                Ok(Ok(v))
            }
            Err(e) if e.is_fatal() => {
                // The context's in-memory state is restored; the call ends with the error even if a
                // loop above swallowed it (the check before the commit refuses); a failed rollback
                // is remembered on the context (`lose`), and the fatal error is still returned.
                if let Err(lost) = sp.rollback() {
                    tracing::error!(error = %lost, "a rollback after a fatal error failed");
                }
                self.lost = true;
                Err(e)
            }
            Err(e) => match sp.rollback() {
                Ok(()) => Ok(Err(e)),
                Err(fatal) => {
                    tracing::error!(error = %e, "the transaction was lost under a savepoint");
                    Err(fatal)
                }
            },
        }
    }

    /// A probe in this transaction (class (б)): runs `f` and always rolls back its writes (rows,
    /// collected notifications, dirty keys, touched recorders, integrity state, audit operation),
    /// so a write can check itself by trying out a part of itself (a calculator against its stored
    /// result, a step of production against its fixed point, a second run of an import) without
    /// keeping anything. Inside a probe the closed period rules are not applied
    /// (`TxIntegrity::enter_dry`) and nothing is remembered, because what a probe reads belongs to
    /// a state that is rolled back. A probe is part of its write and does not give way to other
    /// writers; a run that shows what a call would do is a trial ([`crate::platform::trial`]).
    /// Returns `f`'s result, or [`Error::Fatal`] if the rollback fails or the transaction was lost
    /// during `f`.
    pub fn probe<R>(&mut self, f: impl FnOnce(&mut WriteCtx<'a>) -> Result<R>) -> Result<R> {
        let mut sp = self.open_scope(ScopeKind::Probe)?;
        let result = f(&mut sp);
        if let Err(e) = &result
            && e.is_fatal()
        {
            // A failed rollback is remembered on the context (`lose`), and the fatal error is still
            // returned.
            if let Err(lost) = sp.rollback() {
                tracing::error!(error = %lost, "a rollback after a fatal error failed");
            }
            self.lost = true;
            return result;
        }
        sp.rollback()?;
        result
    }

    /// Returns [`Error::Fatal`] if a savepoint of this context has found its transaction lost: no
    /// more savepoints open and the check before the commit refuses.
    pub(crate) fn refuse_if_lost(&self) -> Result<()> {
        if self.lost {
            return Err(lost_transaction());
        }
        Ok(())
    }

    fn open_scope<'c>(&'c mut self, kind: ScopeKind) -> Result<Savepoint<'c, 'a>> {
        self.refuse_if_lost()?;
        let prefix = match kind {
            ScopeKind::Savepoint => "sp",
            ScopeKind::Probe => "probe",
        };
        let name = format!("{prefix}_{}", self.savepoint_depth);
        // The deltas of the folds noted before the scope are kept by the tables, so a rollback of
        // the scope drops just the buffer (`ledger::folds`).
        crate::platform::ledger::folds::flush(self.conn())?;
        self.conn().execute_batch(&format!("SAVEPOINT {name}"))?;
        self.savepoint_depth += 1;
        let conn = self.conn();
        // Nothing in the scope is committed, whatever happens to the transaction underneath: if it
        // were lost, the next statements would run in autocommit.
        let no_commit = Some(store::profile::forbid_commits(conn));
        if kind == ScopeKind::Probe {
            self.integrity.enter_dry();
        }
        let marks = ScopeMarks {
            kind,
            name,
            changes_len: self.changes.len(),
            // A full copy, not a length: the scope may run the calculators, which drain the
            // dirty keys collected before it too. Their recalculation is rolled back with the
            // scope, so the keys must be pending again afterwards.
            dirty: self.dirty.clone(),
            // The recorders verified at the end of the calculators go back with the dirty keys.
            cutoff: self.cutoff.clone(),
            touched_len: self.touched.len(),
            integrity: self.integrity.mark(),
            op: self.op.clone(),
            changes: ChangeMark::now(conn),
        };
        Ok(Savepoint {
            ctx: self,
            marks: Some(marks),
            no_commit,
        })
    }

    /// Restores the context's in-memory state to `marks`, before or without the database rollback:
    /// a failed rollback must not leave it ahead of what the database keeps.
    fn restore(&mut self, marks: ScopeMarks) {
        self.savepoint_depth -= 1;
        self.derived_memo.clear();
        if marks.kind == ScopeKind::Probe {
            self.integrity.leave_dry();
        }
        self.changes.truncate(marks.changes_len);
        self.dirty = marks.dirty;
        self.cutoff = marks.cutoff;
        self.untouch_after(marks.touched_len);
        self.integrity.rollback_to(marks.integrity);
        // Ledger writes that the scope rolled back no longer count as unsealed.
        self.integrity.ledger.changes.resync(self.read.conn());
        self.op = marks.op;
    }
}

/// Builds the [`Error::Fatal`] for a lost transaction.
fn lost_transaction() -> Error {
    Error::fatal(
        "транзакцію операції втрачено (SQLite відкотив її сам): операцію зупинено, щоб жоден запис не потрапив у базу поза транзакцією",
    )
}

/// What a savepoint or a probe is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ScopeKind {
    Savepoint,
    Probe,
}

/// What a savepoint keeps of its context to roll back to.
struct ScopeMarks {
    kind: ScopeKind,
    name: String,
    changes_len: usize,
    dirty: Vec<DirtyEntry>,
    cutoff: crate::platform::ledger::cutoff::Cutoffs,
    touched_len: usize,
    integrity: crate::platform::integrity::Mark,
    op: OpState,
    changes: ChangeMark,
}

/// An open savepoint of a [`WriteCtx`]. Writes go through it (it derefs to the context);
/// [`Savepoint::release`] keeps them, [`Savepoint::rollback`] undoes them, and both consume the
/// guard. If it is dropped without either (an early return, a panic), it rolls back. Both ends
/// check that the transaction is still there: if SQLite rolled it back by itself, the context's
/// in-memory state is restored, the context is marked lost and the result is [`Error::Fatal`], so
/// nothing in the call writes on in autocommit.
#[must_use = "a savepoint is released or rolled back; dropped, it rolls back"]
pub struct Savepoint<'c, 'a> {
    ctx: &'c mut WriteCtx<'a>,
    marks: Option<ScopeMarks>,
    no_commit: Option<store::profile::NoCommit>,
}

impl<'a> Deref for Savepoint<'_, 'a> {
    type Target = WriteCtx<'a>;
    fn deref(&self) -> &WriteCtx<'a> {
        self.ctx
    }
}

impl<'a> std::ops::DerefMut for Savepoint<'_, 'a> {
    fn deref_mut(&mut self) -> &mut WriteCtx<'a> {
        self.ctx
    }
}

impl Savepoint<'_, '_> {
    /// Keeps the writes of the savepoint (a probe is never kept: it rolls back).
    pub fn release(mut self) -> Result<()> {
        let Some(marks) = self.marks.take() else {
            return Ok(());
        };
        if marks.kind == ScopeKind::Probe {
            return self.finish_rollback(marks);
        }
        let conn = self.ctx.conn();
        if conn.is_autocommit() {
            return Err(self.lose(marks));
        }
        // Releasing the outermost savepoint is the commit, so it comes after the guard is dropped.
        self.no_commit = None;
        match conn.execute_batch(&format!("RELEASE {}", marks.name)) {
            Ok(()) => {
                self.ctx.savepoint_depth -= 1;
                Ok(())
            }
            Err(e) => {
                // The writes are discarded: restore the mark, then return the release error.
                let e = Error::from(e);
                self.finish_rollback(marks)?;
                Err(e)
            }
        }
    }

    /// Undoes the writes of the savepoint.
    pub fn rollback(mut self) -> Result<()> {
        match self.marks.take() {
            Some(marks) => self.finish_rollback(marks),
            None => Ok(()),
        }
    }

    /// Restores the in-memory state first, then the database: `ROLLBACK TO`, removes the commit
    /// guard, then `RELEASE` (for the outermost savepoint, a commit of nothing). If either fails,
    /// or the transaction is already gone, the result is [`Error::Fatal`].
    fn finish_rollback(&mut self, marks: ScopeMarks) -> Result<()> {
        let conn = self.ctx.conn();
        if conn.is_autocommit() {
            return Err(self.lose(marks));
        }
        let name = marks.name.clone();
        let mark = marks.changes;
        // Every fold delta in the buffer was recorded inside the scope (opening it flushed the
        // buffer), so it is discarded with the rollback (lint `fold-savepoints`).
        crate::platform::ledger::folds::forget(conn);
        self.ctx.restore(marks);
        let back = conn.execute_batch(&format!("ROLLBACK TO {name}"));
        mark.discard_since(conn);
        self.no_commit = None;
        let back = back.and_then(|()| conn.execute_batch(&format!("RELEASE {name}")));
        if let Err(e) = back {
            self.ctx.lost = true;
            tracing::error!(savepoint = %name, error = %e, "a savepoint could not be rolled back");
            return Err(Error::fatal(format!(
                "не вдалося відкотити точку збереження «{name}»: {e}"
            )));
        }
        Ok(())
    }

    /// The transaction is gone: restores the in-memory state to the mark and marks the context
    /// lost.
    fn lose(&mut self, marks: ScopeMarks) -> Error {
        let mark = marks.changes;
        // The fold deltas were lost with the transaction.
        crate::platform::ledger::folds::forget(self.ctx.conn());
        self.ctx.restore(marks);
        // Everything since the mark was lost with the transaction.
        mark.discard_since(self.ctx.conn());
        self.no_commit = None;
        self.ctx.lost = true;
        tracing::error!("the transaction was lost under a savepoint");
        lost_transaction()
    }
}

impl Drop for Savepoint<'_, '_> {
    fn drop(&mut self) {
        if let Some(marks) = self.marks.take() {
            // An early return or a panic inside the scope: its writes are undone; a failure is
            // remembered on the context (`transaction_lost`), the check before the commit refuses.
            if let Err(lost) = self.finish_rollback(marks) {
                tracing::error!(error = %lost, "the rollback of a dropped scope failed");
            }
        }
    }
}

/// Current UTC timestamp for `created_at`/`updated_at`/audit columns ([`crate::Stamp`]).
pub(crate) fn now_ts() -> String {
    crate::Stamp::now().to_string()
}

#[cfg(test)]
mod tests {
    use super::WriteCtx;
    use crate::error::Error;
    use crate::testing::TestApp;

    /// Drops the transaction under a savepoint the way SQLite does after `SQLITE_FULL` or an I/O
    /// error: every later statement runs in autocommit.
    fn lose_transaction(c: &WriteCtx<'_>) {
        crate::platform::write_guard::unguarded(|| c.conn().execute_batch("ROLLBACK"))
            .expect("rollback");
        assert!(c.conn().is_autocommit());
    }

    fn rows_of_test_table(t: &TestApp) -> i64 {
        t.conn
            .query_row("SELECT COUNT(*) FROM sp_probe", [], |r| r.get(0))
            .expect("count")
    }

    /// Losing the transaction under a savepoint is [`Error::Fatal`], regardless of what the body
    /// returned. The context's in-memory state is back at the mark, no further savepoint opens and
    /// the check before the commit refuses, so a loop that swallowed the error cannot commit what
    /// follows, and a write after the loss does not reach the database.
    #[test]
    fn a_savepoint_whose_transaction_was_lost_is_fatal() {
        let t = TestApp::new();
        t.conn
            .execute_batch("CREATE TABLE sp_probe (n INTEGER)")
            .expect("table");
        for body_fails in [true, false] {
            let tx = t.conn.unchecked_transaction().expect("tx");
            let mut ctx = crate::testing::write_ctx(&t.app, &tx);
            ctx.notify(crate::testing::TestEntity::Test, 1, "BEFORE");
            let r: crate::Result<()> = ctx.savepoint(|c| {
                c.notify(crate::testing::TestEntity::Test, 2, "INSIDE");
                lose_transaction(c);
                // A write after the loss: its own commit is refused, so the statement fails.
                let write = crate::platform::write_guard::unguarded(|| {
                    c.conn().execute("INSERT INTO sp_probe (n) VALUES (1)", [])
                });
                assert!(write.is_err(), "a write after the loss must fail");
                if body_fails {
                    Err(Error::business("тіло впало"))
                } else {
                    Ok(())
                }
            });
            let e = r.expect_err("the savepoint must fail");
            assert!(e.is_fatal(), "{e:?}");
            assert_eq!(ctx.changes().len(), 1, "the memory is back at the mark");
            let again = ctx.savepoint(|_| Ok(()));
            assert!(again.is_err_and(|e| e.is_fatal()));
            let commit = ctx.check_invariants();
            assert!(commit.is_err_and(|e| e.is_fatal()));
            drop(ctx);
            drop(tx);
            assert_eq!(rows_of_test_table(&t), 0);
        }
    }

    /// `try_savepoint`: the item's error inside, rolled back; the lost transaction outside.
    #[test]
    fn try_savepoint_keeps_the_fatal_error_apart() {
        let mut t = TestApp::new();
        t.conn
            .execute_batch("CREATE TABLE sp_probe (n INTEGER)")
            .expect("table");
        t.write(|ctx| {
            let inner = ctx.try_savepoint(|c| {
                crate::platform::write_guard::unguarded(|| {
                    c.conn().execute("INSERT INTO sp_probe (n) VALUES (1)", [])
                })?;
                c.notify(crate::testing::TestEntity::Test, 1, "INSIDE");
                Err::<(), _>(Error::business("документ не проведено"))
            })?;
            assert!(matches!(inner, Err(Error::Business(_))));
            assert!(ctx.changes().is_empty());
            let kept = ctx.try_savepoint(|c| {
                crate::platform::write_guard::unguarded(|| {
                    c.conn().execute("INSERT INTO sp_probe (n) VALUES (2)", [])
                })?;
                Ok(7)
            })?;
            assert_eq!(kept, Ok(7));
            Ok(())
        });
        assert_eq!(rows_of_test_table(&t), 1);
        let tx = t.conn.unchecked_transaction().expect("tx");
        let mut ctx = crate::testing::write_ctx(&t.app, &tx);
        let outer = ctx.try_savepoint(|c| {
            lose_transaction(c);
            Err::<(), _>(Error::business("документ не проведено"))
        });
        assert!(outer.is_err_and(|e| e.is_fatal()));
    }

    /// A guard dropped without `release` or `rollback` (an early return) rolls back.
    #[test]
    fn a_dropped_savepoint_rolls_back() {
        let mut t = TestApp::new();
        t.conn
            .execute_batch("CREATE TABLE sp_probe (n INTEGER)")
            .expect("table");
        t.write(|ctx| {
            {
                let sp = ctx.begin_savepoint()?;
                crate::platform::write_guard::unguarded(|| {
                    sp.conn().execute("INSERT INTO sp_probe (n) VALUES (1)", [])
                })?;
            }
            let sp = ctx.begin_savepoint()?;
            crate::platform::write_guard::unguarded(|| {
                sp.conn().execute("INSERT INTO sp_probe (n) VALUES (2)", [])
            })?;
            sp.release()
        });
        assert_eq!(rows_of_test_table(&t), 1);
    }

    #[test]
    fn notifications_are_deduplicated() {
        let mut t = TestApp::new();
        t.write(|ctx| {
            ctx.notify(crate::audit::AuditEntity::Document, "1", "POSTED");
            ctx.notify(crate::audit::AuditEntity::Document, "1", "POSTED");
            ctx.notify(crate::audit::AuditEntity::Document, "1", "SAVED");
            assert_eq!(ctx.changes().len(), 2);
            Ok(())
        });
        assert_eq!(t.changes.len(), 2);
    }
}
