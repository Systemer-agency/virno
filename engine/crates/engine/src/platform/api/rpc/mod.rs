//! JSON-RPC 2.0 dispatcher. Every call runs in its own SQLite transaction, committed when the
//! handler succeeds and rolled back on error. Batches are processed request by request.
//!
//! The transaction of a call: a `Query` call (`read_only`) is a deferred transaction, a snapshot
//! that a parallel write does not block. Every other call (a `dryRun`, an `x-effect: NONE` method
//! on a `WriteCtx` such as `payroll.preview`, a `Trial`) first takes the database's write lock with
//! `BEGIN IMMEDIATE` and only then reads, because a deferred transaction that has read and then
//! writes after another connection committed fails with `SQLITE_BUSY_SNAPSHOT`. Inside an open
//! transaction (the demo data seeded by `system.reset`) a call is a nested savepoint. If the lock
//! does not become free within `busy_timeout`, the call fails with 1009 `BUSY` ([`Error::Busy`])
//! and nothing of it is done.
//!
//! Right before the commit, under that lock, a call that changed the database writes its changes to
//! the change feed (`sys_core_change_feed`, [`crate::platform::change_feed`]), so the order of
//! `seq` is the order of the commits. A dry run, a failed call, a read, an `x-effect: NONE` call
//! and the seeding of the demo data write nothing there.
//!
//! Methods are use cases (`crate::usecase`): the handler that `AppBuilder::usecase` registers
//! validates the params with LIVR (all field errors at once, 1001) and runs the use case in this
//! transaction. The engine's own use cases are in [`usecases`].
//!
//! **The steps of a call** are written once, in [`App::call_as`], and each passes its value to the
//! next, so a step out of order does not compile: the static part of the access
//! (`access::key::check_static`: `Static`) → the plan of the call ([`plan`]: [`Planned`], with its
//! kind as a type) → the transaction ([`tx::CallTx::scope`], branded) → the object part of the
//! access (`admit::object`: `Static` → `Granted`) → the stored response of a `requestId`
//! ([`replay::stored`], with `&Granted`) → the handler, the calculators and the rules of the books
//! (`run::handler`: [`run::Executed`]) → the stored response, the journal and the feed
//! ([`seal::finish`]: [`seal::Sealed`], a call that is kept) or the response of a dry run
//! (`run::dry`: [`run::DryOutcome`]) → the commit, which takes only the `Sealed` of its
//! transaction. No step branches on a method name: `system.reset` is a plan that the core's
//! registration gives it ([`crate::usecase::Runs::ResetBase`]). Service writes run in a separate
//! transaction ([`service::ServiceTx`]). One of them follows a read that returned a file of
//! personal data (`Query::RECEIPT = Receipt::File`): it is decided on the read's reader and
//! recorded by [`App::record_export`] before the file is handed over.

mod admit;
mod dates;
pub mod dry_run;
#[cfg(test)]
mod no_method_names;
mod options;
// The steps are public for the compile-fail tests (`engine-seal` sees the engine as the product
// does, so their errors are about types, not privacy). They are not an API for modules and open no
// way around the proofs.
#[doc(hidden)]
pub mod plan;
#[doc(hidden)]
pub mod replay;
mod reset;
#[doc(hidden)]
pub mod run;
#[doc(hidden)]
pub mod seal;
#[doc(hidden)]
pub mod service;
#[doc(hidden)]
pub mod tx;
pub mod usecases;
#[cfg(any(test, feature = "test-stubs"))]
pub mod written;

use rusqlite::Connection;
use serde_json::{Value, json};

use self::admit::check_actor;
use self::dates::check_dates;
use self::plan::{Lock, Planned};
use self::tx::CallTx;
use super::access::key::{self, Static};
use crate::app::App;
use crate::ctx::{Actor, Change};
use crate::error::{Error, Result};
use crate::platform::access::AccessView;
use crate::platform::writers::Rank;
use crate::usecase::{AgentPolicy, Effect};

pub use self::options::DispatchParams;
pub use self::service::ExportReceipt;

/// What a call gave its caller before its answer is complete ([`App::call_as_later`]).
#[derive(Debug, Clone, PartialEq)]
pub struct Called {
    /// The response, which may be left to build after the commit
    /// ([`crate::usecase::PendingAnswer`]).
    pub answer: Value,
    /// The changes the call committed.
    pub changes: Vec<Change>,
    /// A read's export of personal data, to be recorded before the file is handed over
    /// ([`App::record_export`]).
    pub export: Option<ExportReceipt>,
}

impl Called {
    fn of((answer, changes): (Value, Vec<Change>)) -> Called {
        Called {
            answer,
            changes,
            export: None,
        }
    }
}

/// Result of handling one HTTP message.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RpcOutput {
    /// Response to send (`None` when the message contained only notifications).
    pub response: Option<Value>,
    /// Changes committed by the calls (to broadcast as `notify.changed`).
    pub changes: Vec<Change>,
}

/// `notify.changed` notification for a change.
pub fn change_notification(change: &Change) -> Value {
    json!({"jsonrpc": "2.0", "method": "notify.changed", "params": change})
}

// The dispatcher speaks at one level.
#[deny(clippy::too_many_lines, clippy::cognitive_complexity)]
impl App {
    /// Handles a raw JSON-RPC message (a single request or a batch). The envelope is the kit's
    /// (`rpc_kit::Message`), the same as on the server level.
    pub fn handle_message(&self, conn: &mut Connection, text: &str) -> RpcOutput {
        self.handle_parsed_as(conn, rpc_kit::Message::parse(text), Actor::system())
    }

    /// Handles a parsed JSON-RPC message (single request or batch) as «Система».
    pub fn handle_value(&self, conn: &mut Connection, value: Value) -> RpcOutput {
        self.handle_value_as(conn, value, Actor::system())
    }

    /// Handles a parsed JSON-RPC message on behalf of `actor` (the user of a login session).
    pub fn handle_value_as(&self, conn: &mut Connection, value: Value, actor: &Actor) -> RpcOutput {
        self.handle_parsed_as(conn, rpc_kit::Message::from_value(value), actor)
    }

    /// Handles the envelope's message: [`App::call_as`] answers each request, and the envelope
    /// itself answers what it rejects (−32700, −32600, −32602 for `params` that are not an object,
    /// or −32601 if the method does not exist either).
    fn handle_parsed_as(
        &self,
        conn: &mut Connection,
        message: std::result::Result<rpc_kit::Message, rpc_kit::WireError>,
        actor: &Actor,
    ) -> RpcOutput {
        let mut changes = Vec::new();
        let response = match message {
            Ok(message) => message.respond(|item| match item {
                rpc_kit::Item::Request(request) => {
                    self.handle_one(conn, request, actor, &mut changes)
                }
                // The method is checked first: an unknown one is −32601, regardless of its params.
                rpc_kit::Item::Invalid(invalid) => {
                    invalid.answer(|method| match self.rpc_method(method) {
                        Some(_) => Ok(()),
                        None => Err(rpc_kit::WireError::method_not_found(method)),
                    })
                }
            }),
            Err(e) => Some(rpc_kit::failure(rpc_kit::Id::null(), &e)),
        };
        RpcOutput { response, changes }
    }

    /// Handles one request and returns its response (none for a notification) and its changes; a
    /// notification that changed the database reports them too.
    fn handle_one(
        &self,
        conn: &mut Connection,
        request: rpc_kit::Request,
        actor: &Actor,
        changes: &mut Vec<Change>,
    ) -> Option<Value> {
        let (id, method, params) = request.into_parts();
        // The method before the params of the dispatcher (`call_as` reads them first).
        if self.rpc_method(&method).is_none() {
            return rpc_kit::answer(id, Err(rpc_kit::WireError::method_not_found(&method)));
        }
        let outcome = match self.call_as(conn, actor, &method, params) {
            Ok((value, mut ch)) => {
                changes.append(&mut ch);
                Ok(value)
            }
            Err(e) => Err(rpc_kit::ToWire::to_wire(&e)),
        };
        rpc_kit::answer(id, outcome)
    }

    /// Calls a method in its own transaction as «Система». Returns the result and the
    /// committed changes.
    pub fn call(
        &self,
        conn: &mut Connection,
        method: &str,
        params: Value,
    ) -> Result<(Value, Vec<Change>)> {
        self.call_as(conn, Actor::system(), method, params)
    }

    /// Calls a method in its own transaction on behalf of `actor`. A committed call that changed
    /// the database becomes one operation of the change journal with its object records, sealed
    /// into the hash chain in the same transaction. Every change in the result names its author.
    ///
    /// The dispatcher's own params ([`DispatchParams`]) are removed before the method sees its
    /// params. `requestId` makes a writing call idempotent (a repeat returns the first result) and
    /// names the call in the journal. `dryRun: true` runs a call that changes data or the books
    /// (`x-effect` `DATA`, `LEDGER`) with every check and rolls it back, returning the result with
    /// the entries it would post. The method's access is checked first: the static part before the
    /// transaction, the object part inside the call's transaction, and the agent token after both
    /// ([`super::access::authorize`]). Params are strict for every caller (`key::check_static`),
    /// and the handler gets the same view as `ctx.access()`. See the module docs for the steps.
    ///
    /// The response of a method that returns a document is built after the commit, on a snapshot
    /// ([`crate::usecase::document_answer`]), and is complete.
    pub fn call_as(
        &self,
        conn: &mut Connection,
        actor: &Actor,
        name: &str,
        params: Value,
    ) -> Result<(Value, Vec<Change>)> {
        let called = self.call_as_later(conn, actor, name, params)?;
        // The file is not handed over without its record (`Receipt::File`).
        if let Some(receipt) = &called.export {
            self.record_export(conn, actor, receipt)?;
        }
        let mut changes = called.changes;
        // A started task: run its steps, each in its own transaction, until it has a result.
        if let Some(job) = crate::platform::steps::pending(&called.answer) {
            let (result, mut steps) = crate::platform::steps::run_to_end(self, conn, actor, &job)?;
            changes.append(&mut steps);
            return Ok((result, changes));
        }
        match crate::usecase::PendingAnswer::of(&called.answer)? {
            None => Ok((called.answer, changes)),
            Some(pending) => Ok((self.complete_answer(conn, actor, &pending)?, changes)),
        }
    }

    /// Completes the `pending` response of a call of `actor` committed on `conn`: builds the
    /// representation of its document from a snapshot of the committed database. Any connection to
    /// the database works, a read one too (the server releases the write connection first:
    /// `server::rpc`).
    pub fn complete_answer(
        &self,
        conn: &mut Connection,
        actor: &Actor,
        pending: &crate::usecase::PendingAnswer,
    ) -> Result<Value> {
        let _perf = store::perf::span("call:answer");
        let view = self.access_view(conn, actor)?;
        let memo = crate::platform::memo::CallMemo::new();
        CallTx::scope(conn, Lock::Snapshot, |tx| {
            let ctx = crate::ctx::WriteCtx::with_actor(self, tx, actor)
                .with_view(&view)
                .with_memo(&memo);
            let answer = pending.complete(&ctx.read())?;
            Ok(tx.rollback_with(answer))
        })
    }

    /// Like [`App::call_as`], but leaves a document response for the caller to complete after the
    /// commit ([`crate::usecase::PendingAnswer::of`], then [`App::complete_answer`]); the server
    /// completes it once it has released the write connection. Only a call committed at the top
    /// level with the write lock leaves it pending: a nested call, a read, a dry run and a reset
    /// answer in full.
    pub fn call_as_later(
        &self,
        conn: &mut Connection,
        actor: &Actor,
        name: &str,
        params: Value,
    ) -> Result<Called> {
        let _perf = store::perf::sample("call", name, || super::call::perf_label(&params));
        // The composition root calls this; module code calls a method in its own transaction
        // through its context (`WriteCtx::call_method`).
        crate::platform::acting::refuse_in_module_code("App::call")?;
        check_actor(conn, actor)?;
        let (params, options) = DispatchParams::take(params)?;
        let found = super::access::engine_method(self, name).zip(self.rpc_method(name));
        // Every method an agent may call is in the registry, so nothing is dispatched around the
        // check.
        if actor.agent.is_some() && found.is_none() {
            return Err(Error::MethodNotFound(name.to_string()));
        }
        // Access: the actor's view and the static part of `ACCESS`, before the transaction and
        // before the call plan.
        let view = self.access_view(conn, actor)?;
        let Some(((effect, agent), method)) = found else {
            return Err(Error::MethodNotFound(name.to_string()));
        };
        let passed = key::check_static(self, &view, method, actor, params)?;
        // The agent token is judged now, but the verdict is returned after the object part, so the
        // user's permission rejects first and the token level second.
        if let Some(refusal) = token_refusal(&passed, effect, agent, options.dry_run) {
            return Err(self.refuse_token(conn, passed, &view, refusal));
        }
        // A task step is judged by the task's method, so the demo seeding steps write nothing to
        // the feed, like the seeding call itself.
        let acting = crate::platform::steps::acting_method(conn, name, passed.params())?;
        let planned = Planned::of(
            method.info(),
            effect,
            &options,
            self.is_seeding_method(&acting),
        )?;
        // A step of a computation done in parts is a trial with the computation's rank.
        let planned = if acting != name && self.computes(&acting) {
            planned.of_computation()
        } else {
            planned
        };
        match planned {
            Planned::Reset => {
                let _now = crate::usecase::AnswerAfterCommit::set(false);
                self.system_reset(conn, passed).map(Called::of)
            }
            Planned::Commit(plan) => {
                check_dates(passed.params(), "")?;
                // The representation of a document waits for the commit of a call committed at the
                // top level under the write lock; inside an open transaction there is no commit to
                // wait for.
                let _later = crate::usecase::AnswerAfterCommit::set(
                    conn.is_autocommit() && plan.lock().writes(),
                );
                // A read that returns a file: its params say what was exported.
                let export = method.ext().export.map(|e| (e, passed.params().clone()));
                // The write lock first (a read takes a snapshot), then everything else.
                let called = CallTx::scope(conn, plan.lock(), |tx| {
                    let granted = admit::object(self, passed, &view, tx, &plan)?;
                    if let Some(answer) = replay::stored(&granted, tx, &plan)? {
                        return Ok(tx.rollback_with((answer, Vec::new())));
                    }
                    let sealed = run::handler(self, granted, tx, &view, &plan, seal::finish);
                    tx.check_snapshot(plan.lock(), name)?;
                    Ok(tx.commit(sealed?))
                })?;
                // What a read exported is decided on its reader; the record of the personal data
                // export is the caller's short service write, made before the file is handed over
                // (`Receipt::File`).
                let export = match export {
                    Some((export, params)) => {
                        let request = options.request_id.as_ref().map(|r| r.as_str());
                        self.export_receipt(conn, name, &export, &params, request)?
                    }
                    None => None,
                };
                let (answer, changes) = called;
                Ok(Called {
                    answer,
                    changes,
                    export,
                })
            }
            Planned::Dry(plan) => {
                check_dates(passed.params(), "")?;
                // A dry run answers inside its transaction, which it rolls back.
                let _now = crate::usecase::AnswerAfterCommit::set(false);
                CallTx::scope(conn, plan.lock(), |tx| {
                    let granted = admit::object(self, passed, &view, tx, &plan)?;
                    // The trial executor (class (в), `platform::trial`): runs the same command on
                    // the writer and rolls it back, yielding to a waiting writer.
                    let dry = crate::platform::trial::run(tx, Rank::Interactive, || {
                        run::handler(self, granted, tx, &view, &plan, run::dry)
                    });
                    tx.check_snapshot(plan.lock(), name)?;
                    // A dry run is rolled back with everything it wrote, and notifies nobody.
                    Ok(tx.rollback_with((dry?.answer(), Vec::new())))
                })
                .map(Called::of)
            }
        }
    }

    /// Rejects an agent token for a call that the user may make. The object part of the access is
    /// checked first, on a snapshot without the write lock: the call is rejected regardless of that
    /// check's outcome, and a `READ` token does not queue behind the write lock.
    fn refuse_token(
        &self,
        conn: &mut Connection,
        passed: Static<'_>,
        view: &AccessView,
        refusal: Error,
    ) -> Error {
        let object = CallTx::scope(conn, Lock::Snapshot, |tx| {
            key::checked(passed, view, tx, self)?;
            Ok(tx.rollback_with(()))
        });
        match object {
            Ok(()) => refusal,
            Err(e) => e,
        }
    }
}

/// The agent token's verdict on a call: whether the method is open to agents at its effect and
/// level (strict params apply to every call: `key::check_static`); `None` for a call without a
/// token, or one the token allows. A database reset (`Runs::ResetBase`) is judged as `ADMIN`,
/// regardless of the effect it declares, because an agent never recreates a database. `dry_run` is
/// the call's `dryRun: true`: a `READ` token may dry-run a method on the closed list
/// (`EngineExt::read_token_dry_run`), and the call plan then rolls it back.
#[deny(clippy::too_many_lines, clippy::cognitive_complexity)]
fn token_refusal(
    passed: &Static<'_>,
    effect: Effect,
    agent: AgentPolicy,
    dry_run: bool,
) -> Option<Error> {
    let grant = passed.actor().agent.as_ref()?;
    let method = passed.method();
    let effect = match method.ext().runs {
        crate::usecase::Runs::ResetBase => Effect::Admin,
        crate::usecase::Runs::Handler => effect,
    };
    super::access::authorize(
        grant,
        super::access::MethodAccess {
            name: method.name(),
            effect,
            agent,
            read_dry_run: method.ext().read_token_dry_run(),
        },
        dry_run,
    )
    .err()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::usecase::{Access, RpcMethod, Runs};
    use crate::users::{AgentGrant, TokenAccess};

    fn method(runs: Runs) -> RpcMethod {
        let mut info = crate::usecase::raw_info("test.wipe", "Метод", Access::Public);
        info.ext.runs = runs;
        RpcMethod::new(info, std::sync::Arc::new(|_, _| Ok(Value::Null)))
    }

    /// The plan that recreates the database is never for an agent, whatever effect the method
    /// declares: even a reset that says it changes nothing (`NONE`) is rejected for a read token as
    /// an `ADMIN` call; the same method that is not a reset is allowed.
    #[test]
    fn an_agent_never_recreates_the_base_whatever_its_effect() {
        let t = crate::testing::TestApp::new();
        let mut agent = Actor::system().clone();
        agent.agent = Some(AgentGrant::stored("t1", TokenAccess::Read));
        let view = t.app.system_view();
        let reset = method(Runs::ResetBase);
        let passed = key::check_static(&t.app, view, &reset, &agent, json!({})).unwrap();
        for effect in [Effect::None, Effect::Data, Effect::Admin] {
            let refusal = token_refusal(&passed, effect, AgentPolicy::ByEffect, false).unwrap();
            assert_eq!(refusal.code(), 1007, "{refusal}");
            assert_eq!(refusal.data()["reason"], "ADMIN", "{}", refusal.data());
            assert_eq!(refusal.data()["effect"], "ADMIN", "{}", refusal.data());
        }
        let handler = method(Runs::Handler);
        let passed = key::check_static(&t.app, view, &handler, &agent, json!({})).unwrap();
        assert!(token_refusal(&passed, Effect::None, AgentPolicy::ByEffect, false).is_none());
        // A user (no token) is not judged here.
        let passed = key::check_static(&t.app, view, &reset, Actor::system(), json!({})).unwrap();
        assert!(token_refusal(&passed, Effect::None, AgentPolicy::ByEffect, false).is_none());
    }

    /// The actor of a call from code is the mark's actor, and the context it runs in belongs to
    /// that actor too: a checked call's mark put into another actor's context makes no key.
    #[test]
    fn a_mark_in_a_context_of_another_actor_calls_nothing() {
        let mut t = crate::testing::TestApp::new();
        let anna = t.user("Анна Коваль");
        let app = std::sync::Arc::clone(&t.app);
        let m = app.rpc_method("system.info.get").unwrap();
        let view = app.system_view();
        let (own, foreign) = CallTx::scope(&mut t.conn, Lock::Snapshot, |tx| {
            let passed = key::check_static(&app, view, m, &anna, json!({}))?;
            let granted = crate::usecase::Granted::from_key(key::checked(passed, view, tx, &app)?);
            let outcome = granted.run(|inside, _call| {
                let within = key::within(inside, &anna);
                let own = crate::ctx::WriteCtx::with_actor(&app, tx, &anna).within(&within);
                let foreign =
                    crate::ctx::WriteCtx::with_actor(&app, tx, Actor::system()).within(&within);
                (
                    key::nested(&own.read(), m, json!({})).map(|_| ()),
                    key::nested(&foreign.read(), m, json!({})).map(|_| ()),
                )
            });
            Ok(tx.rollback_with(outcome))
        })
        .unwrap();
        assert!(own.is_ok(), "{own:?}");
        let e = foreign.unwrap_err();
        assert!(
            e.to_string().contains("в контексті іншого виконавця"),
            "{e}"
        );
    }
}
