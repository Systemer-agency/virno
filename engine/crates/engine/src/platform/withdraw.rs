//! Withdrawing a stored object (unposting a document with `doc.unpost`, marking a document for
//! deletion with `doc.markDeleted {mark: true}` or a catalog card with `catalog.markDeleted`),
//! apart from the closed period («дія ввімкнена ⇒ сервер виконує»). The rule has a single source:
//! `check(Phase::Withdraw)` of the type's owner (a tax invoice registered in ЄРПН, a sale changed
//! by an adjustment, a filed declaration, a receipt a customs declaration was posted on …), then
//! `check(Withdraw)` of the type's extensions. [`document`] and [`card`] judge it, and both sides
//! ask them:
//!
//! * the write withdraws only with the [`Permit`] the judge builds: its constructor is private to
//!   this module, and the effect of the withdrawal on the object is a method of the permit, so a
//!   write that skips the judge does not compile;
//! * `availableActions` (`platform::meta::actions`) disables «Скасувати проведення» and «Позначити
//!   на вилучення» with [`document_reason`] / [`card_reason`]: the same rule, the same text the
//!   method answers with, and no permit, so showing cannot withdraw (by type).
//!
//! One rule, two windows by purpose (`extension/hooks.rs`): the write asks the extensions in the
//! read-only window of the save (`PRAGMA query_only`), while showing (`doc.get`, every posted row
//! of `doc.list`, `catalog.get`, the response to a save) asks them in the watched window, which
//! switches nothing, because every switch expires the prepared statements of the connection. A hook
//! failure while showing disables the command with its reason and goes to the server log instead of
//! failing the whole page; a hook that wrote still fails the call, so its write is rolled back.
//!
//! It is not enough for `availableActions` to ask only about the closed period: a frozen document
//! would then have both commands enabled while the method refuses with 1006 (656 violations of the
//! property `enabledRuns`).

use crate::catalog::CatalogItem;
use crate::ctx::ReadCtx;
use crate::document::{DocStatus, Document, Phase};
use crate::error::{Error, Result};
use crate::platform::extension::hooks::Window;

/// The permission to withdraw an object, built only by [`document`] and [`card`] when the rule
/// allows it. The withdrawal itself (what changes on the object) is a method of the permit.
#[derive(Debug)]
#[repr(transparent)]
pub(crate) struct Permit(());

/// The verdict of the withdrawal rule on an object, for the write.
#[derive(Debug)]
pub(crate) enum Verdict {
    Allowed(Permit),
    /// The answer the method gives: a rule error for the accountant (1001, 1006 …).
    Refused(Error),
}

impl Verdict {
    /// The permit, or the refusal as the error of the call.
    pub(crate) fn permit(self) -> Result<Permit> {
        match self {
            Verdict::Allowed(p) => Ok(p),
            Verdict::Refused(e) => Err(e),
        }
    }
}

impl Permit {
    /// Unposting: the document becomes a draft (its movements are already removed).
    pub(crate) fn unpost(self, doc: &mut Document) {
        doc.status = DocStatus::Draft;
    }

    /// Sets a document's deletion mark; `unposts` means it was posted and its movements are
    /// removed.
    pub(crate) fn mark_deleted(self, doc: &mut Document, unposts: bool) {
        if unposts {
            doc.status = DocStatus::Draft;
        }
        doc.deletion_mark = true;
    }

    /// Sets a catalog card's deletion mark.
    pub(crate) fn mark_card(self, item: &mut CatalogItem) {
        item.deletion_mark = true;
    }
}

/// The withdrawal rule for the stored document `doc`, for the write (`doc.unpost`,
/// `doc.markDeleted {mark: true}`): returns the permit or the rejection. The caller checks the
/// closed period first (`check_document_period_open`, the `locked` reason of `availableActions`),
/// so its text comes first.
pub(crate) fn document(ctx: &ReadCtx<'_>, doc: &Document) -> Result<Verdict> {
    verdict(judge_document(ctx, doc, Window::ReadOnly))
}

/// The withdrawal rule for the stored document `doc`, for `availableActions`: the text of the
/// rejection the write would give, `None` if allowed ([`shown`]).
pub(crate) fn document_reason(ctx: &ReadCtx<'_>, doc: &Document) -> Result<Option<String>> {
    shown(ctx, || judge_shown(ctx, doc), &doc.id)
}

/// The rule for `availableActions`, using bounded reads: the owner's `check(Withdraw)`; then, for a
/// type whose rule rejects because of the documents that refer to it
/// ([`crate::document::DocumentType::withdrawal_reads_referrers`]), its `check_books(Withdraw)`,
/// which reads them by the key of the references; then the extensions in the watched window. The
/// write judges the full rule ([`judge_document`]); the two agree (the property «дія ввімкнена ⇒
/// сервер виконує» of the cases).
fn judge_shown(ctx: &ReadCtx<'_>, doc: &Document) -> Result<()> {
    let ty = ctx.app().document_type(&doc.doc_type)?;
    let mut out = crate::document::hooks::DocChecks::of_document(Phase::Withdraw, &doc.id);
    let res = ty
        .check(ctx, doc, Phase::Withdraw, &mut out)
        .and_then(|()| {
            // A document already marked is withdrawn by the rule of its owner alone.
            if ty.withdrawal_reads_referrers() && !doc.deletion_mark {
                ty.check_books(ctx, doc, Phase::Withdraw, &mut out)
            } else {
                Ok(())
            }
        });
    out.into_outcome(res)?;
    crate::platform::extension::runtime::withdraw_document(ctx, doc, Window::Watched)
}

/// The rule itself: `check(Withdraw)` of the owner, then of the extensions of its type in `window`
/// (the first rejection wins).
fn judge_document(ctx: &ReadCtx<'_>, doc: &Document, window: Window) -> Result<()> {
    let ty = ctx.app().document_type(&doc.doc_type)?;
    crate::document::hooks::check_blocking(ctx, ty, doc, Phase::Withdraw)
        .and_then(|_| crate::platform::extension::runtime::withdraw_document(ctx, doc, window))
}

/// The withdrawal rule for the stored card `item` of `catalog_type`, for
/// `catalog.markDeleted {mark: true}`: returns the permit or the rejection.
pub(crate) fn card(ctx: &ReadCtx<'_>, catalog_type: &str, item: &CatalogItem) -> Result<Verdict> {
    verdict(judge_card(ctx, catalog_type, item, Window::ReadOnly))
}

/// The rule of withdrawal of the stored card for `availableActions` ([`document_reason`]).
pub(crate) fn card_reason(
    ctx: &ReadCtx<'_>,
    catalog_type: &str,
    item: &CatalogItem,
) -> Result<Option<String>> {
    shown(
        ctx,
        || judge_card(ctx, catalog_type, item, Window::Watched),
        &item.id,
    )
}

/// The rule itself: `check(Withdraw)` of the owner and of the type's extensions in `window`, with
/// all their field errors at once. An unregistered type fails the call with «Невідомий тип
/// довідника» rather than counting as a card that nothing forbids marking (every registered catalog
/// has its owner, even a bare one).
fn judge_card(
    ctx: &ReadCtx<'_>,
    catalog_type: &str,
    item: &CatalogItem,
    window: Window,
) -> Result<()> {
    let ty = ctx.app().catalog_type(catalog_type)?;
    let owner = crate::catalog::check_card_blocking(ctx, ty, item, Phase::Withdraw);
    let extensions = crate::platform::extension::runtime::withdraw_card(ctx, item, window);
    match (owner, extensions) {
        (Ok(()), res) => res,
        (Err(Error::Validation { mut messages }), Err(Error::Validation { messages: more })) => {
            messages.extend(more);
            Err(Error::Validation { messages })
        }
        (Err(Error::Validation { .. }), Err(e)) | (Err(e), _) => Err(e),
    }
}

/// The reason `availableActions` shows for a command, from the rule run by `judge`: the text of a
/// rejection. If the rule itself fails (a failed hook, a lost row), the command is unavailable with
/// [`UNCHECKED`] and the failure goes to the server log, so one object does not fail the whole page
/// of a journal. A rule that changed the connection still fails the call, because the watched
/// window rolls such a write back only when the call errors.
fn shown(
    ctx: &ReadCtx<'_>,
    judge: impl FnOnce() -> Result<()>,
    id: &kernel::Id,
) -> Result<Option<String>> {
    // Flushing the buffer of the folds is the platform's write, not the rule's, so it happens
    // before the count.
    crate::platform::ledger::folds::flush(ctx.conn())?;
    let changes = ctx.conn().total_changes();
    match judge() {
        Ok(()) => Ok(None),
        Err(e) if refuses(&e) => Ok(Some(e.to_string())),
        Err(e) if ctx.conn().total_changes() != changes => Err(e),
        Err(e) => {
            tracing::error!(object = %id, "правило вилучення не перевірено: {e}");
            Ok(Some(format!("{UNCHECKED}: {e}")))
        }
    }
}

/// The beginning of a command's reason when its withdrawal rule failed to run.
pub(crate) const UNCHECKED: &str = "Не вдалося перевірити, чи можна виконати дію";

fn verdict(res: Result<()>) -> Result<Verdict> {
    match res {
        Ok(()) => Ok(Verdict::Allowed(Permit(()))),
        Err(e) if refuses(&e) => Ok(Verdict::Refused(e)),
        Err(e) => Err(e),
    }
}

/// Whether an error is a rule's answer to the accountant (the method rejects with it) rather than a
/// failure of the call itself, which `availableActions` passes on as its own error.
fn refuses(e: &Error) -> bool {
    match e {
        Error::Validation { .. }
        | Error::PeriodLocked { .. }
        | Error::InsufficientStock { .. }
        | Error::Business(_)
        | Error::Refused { .. }
        | Error::Integrity { .. }
        // A damaged stored value of the document: the action is refused with the field named.
        | Error::Damaged { .. } => true,
        Error::NotFound { .. }
        | Error::Conflict { .. }
        | Error::InvalidParams(_)
        | Error::MethodNotFound(_)
        | Error::Internal(_)
        | Error::Fatal(_)
        | Error::Auth { .. }
        | Error::Busy { .. } => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::FieldError;

    #[test]
    fn a_refusal_of_a_rule_is_a_reason_and_a_failure_is_an_error() {
        let refused = verdict(Err(Error::business("ПН зареєстровано в ЄРПН"))).unwrap();
        assert!(matches!(refused, Verdict::Refused(Error::Business(_))));
        assert!(matches!(verdict(Ok(())).unwrap(), Verdict::Allowed(_)));
        // The reason of `availableActions` is the text of the rejection: all field errors at once.
        let fields = Error::Validation {
            messages: vec![FieldError::new("", "Перше"), FieldError::new("x", "Друге")],
        };
        assert_eq!(fields.to_string(), "Перше; Друге");
        // The write: a failure of the rule is the error of the call.
        assert!(verdict(Err(Error::internal("збій"))).is_err());
        let err = verdict(Err(Error::business("ні")))
            .unwrap()
            .permit()
            .unwrap_err();
        assert_eq!(err, Error::business("ні"));
    }
}
