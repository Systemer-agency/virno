//! A form's document used in a read ([`DocInput::run_read`], [`DocInput::fill_read`]).
//!
//! `doc.recalculate` and the «Заповнити» commands take the document from the form, compute it again
//! and store nothing, so each is a [`super::Query`] and runs on a reader. Format errors in the
//! fields (what the rules of the type rejected before the engine saw the document) are reported
//! together with the engine's errors, as [`DocInput::run`] does for a write. Here there is no
//! transaction to roll back, because a read writes nothing.

use super::DocInput;
use super::document::{merge, sort_document_messages};
use crate::document::Document;
use crate::error::{Error, FieldError, Result};
use crate::platform::api::interactive::{InteractiveReads, platform_reads};

impl DocInput {
    /// Runs the read `f` on the document. If there are no format errors, it just runs. If there
    /// are, it still runs and fails with them merged into the engine's validation errors (or with
    /// the engine's other error: an unknown type, a document not found).
    pub fn run_read<R>(self, f: impl FnOnce(Document) -> Result<R>) -> Result<R> {
        let (doc, pending, tables) = self.into_parts();
        read_with_pending(pending, &tables, || f(doc))
    }

    /// Runs the form command «Заповнити» `method` of the document's type, like
    /// [`DocInput::run_read`], after the single check of its availability: a blank field that the
    /// command needs, or the type's declared check
    /// ([`DocumentType::fill_check`](crate::document::DocumentType::fill_check)), rejects the press
    /// with the error that the form shows as the reason the command is unavailable. A type whose
    /// fill command is not `method` is passed to `f` as it is (`f` says which types it fills).
    ///
    /// `reads` are the reads of the query's class: a computation passes its whole context.
    pub fn fill_read<R>(
        self,
        reads: &dyn InteractiveReads,
        method: &str,
        f: impl FnOnce(Document) -> Result<R>,
    ) -> Result<R> {
        let (doc, pending, tables) = self.into_parts();
        read_with_pending(pending, &tables, || {
            let read = platform_reads(reads);
            if read.app().document_type(&doc.doc_type).is_ok() {
                crate::meta::actions::fill_press_check(read, &doc, method)?;
            }
            f(doc)
        })
    }
}

/// `f`, and the format errors `pending` merged into its validation errors when there are any.
fn read_with_pending<R>(
    pending: Vec<FieldError>,
    tables: &[String],
    f: impl FnOnce() -> Result<R>,
) -> Result<R> {
    if pending.is_empty() {
        return f();
    }
    let mut messages = match f() {
        // The rules are stricter than the engine for this value: report them.
        Ok(_) => pending,
        Err(Error::Validation { messages }) => merge(messages, pending),
        Err(other) => return Err(other),
    };
    sort_document_messages(&mut messages, tables);
    Err(Error::Validation { messages })
}
