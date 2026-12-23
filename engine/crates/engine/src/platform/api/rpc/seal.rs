//! The last step of a call that is kept: after the handler, the calculators and the rules of the
//! books ([`Executed`]), it writes the stored response of a `requestId`, the journal operation and
//! the change feed in the call's transaction. The proof [`Sealed`] attests this and is the only
//! value `CallTx::commit` takes. Only a [`Commit`] plan seals: a dry run has no way here.

// All steps of the dispatcher stay at one level of abstraction.
#![deny(clippy::too_many_lines, clippy::cognitive_complexity)]

use super::plan::{CallPlan, Commit};
use super::replay;
use super::run::Executed;
use super::tx::{Brand, Called};
use crate::ctx::ChangeAuthor;
use crate::error::Result;
use crate::usecase::AuditPolicy;

/// Proof that everything that goes with a kept call (the stored response, the journal, the change
/// feed) was written in transaction `'id`, after its calculators and rules; the only value
/// [`super::tx::CallTx::commit`] takes. Made only by [`finish`]; neither `Clone`, `Copy` nor
/// `Default`.
pub struct Sealed<'id> {
    answer: Called,
    _brand: Brand<'id>,
}

impl Sealed<'_> {
    /// The call's response (for the commit).
    pub(super) fn into_answer(self) -> Called {
        self.answer
    }
}

/// Writes what goes with the executed call `executed` under plan `plan` (the stored response of its
/// `requestId`, its journal operation, its change feed) and returns its response with the changes,
/// each naming its author.
pub fn finish<'id>(executed: Executed<'_, 'id>, plan: &CallPlan<Commit>) -> Result<Sealed<'id>> {
    let done = executed.into_parts();
    let mut ctx = done.ctx;
    let actor = ctx.actor();
    // Every change names an object kind from the registry (`WriteCtx::notify`): a list of a module
    // that its manifest does not name fails the call here, not the journal filter later.
    ctx.check_change_entities()?;
    if let (Some(replay), Some(fingerprint)) = (plan.replay(), &done.fingerprint) {
        replay::keep(
            ctx.conn(),
            actor,
            replay,
            done.method,
            fingerprint,
            &done.answer,
        )?;
    }
    if plan
        .operation()
        .is_some_and(|op| op.audit == AuditPolicy::Auto)
    {
        let real = done.start.kept_since(ctx.conn());
        if real > 0 || ctx.op.id.is_some() {
            ctx.audit_op_id()?;
            ctx.audit_notified_changes()?;
        }
    }
    {
        let _perf = store::perf::span("call:audit");
        ctx.finish_audit()?;
    }
    // A method declared without changes (`x-effect: NONE`, a read) kept rows, so its declaration is
    // wrong: the feed, the journal and the artifact marks rely on it. A build with the checks (the
    // tests) rejects it; in production it is logged as an error, and the artifact mark still moves.
    if !plan.declares_changes() && done.changed_rows > 0 {
        let text = format!(
            "метод «{}» оголошено без змін (x-effect NONE), а виклик зберіг змінені рядки: {}",
            done.method, done.changed_rows
        );
        if cfg!(debug_assertions) {
            return Err(crate::error::Error::internal(text));
        }
        tracing::error!("{text}");
        crate::platform::change_feed::record_undeclared(ctx.conn())?;
    }
    // A typed command (its full answer is `respond` on its receipt): the raw methods of the tests
    // and of the plumbing are not commands.
    #[cfg(any(test, feature = "test-stubs"))]
    if plan.declares_changes()
        && ctx
            .app()
            .rpc_method(done.method)
            .is_some_and(|m| m.info().ext.respond.is_some())
    {
        super::written::note(done.method, done.changed_rows > 0);
    }
    // In the transaction of the call, under its write lock: `seq` follows the commits.
    if plan.feed() && done.changed_rows > 0 {
        let _perf = store::perf::span("call:feed");
        crate::platform::change_feed::record(
            ctx.conn(),
            ctx.changes(),
            &ChangeAuthor::from(actor),
        )?;
        // Rows changed without a named change: the feed gets nothing about them, but the database's
        // artifact marks must move anyway (`platform::artifacts::FeedMarks`).
        if ctx.changes().is_empty() {
            crate::platform::change_feed::record_undeclared(ctx.conn())?;
        }
    }
    let mut changes = ctx.take_changes();
    let by = ChangeAuthor::from(actor);
    for c in &mut changes {
        c.by.get_or_insert_with(|| by.clone());
    }
    Ok(Sealed {
        answer: (done.answer, changes),
        _brand: done.brand,
    })
}
