//! A damaged stored document has a body value that its field cannot read, written by an earlier
//! version of the program or around the API (the core save rejects such a value). Damage is a state
//! of the document, not an error of the call that finds it:
//!
//! * the journal (`doc.list`) keeps the document's row, marked `damaged` with the fields named; an
//!   amount and currency the journal cannot read stay empty, and the amount sums and sort skip the
//!   row and report how many rows they skipped;
//! * `doc.get` opens the document with the field errors (`damaged`): the accountant fixes them and
//!   writes the document, and since the save checks every field, it does not keep the damage;
//! * posting, printing and creating a document on its basis reject it with the field named
//!   ([`ensure_intact`], [`crate::error::Error::Damaged`], code 1010, not 1001 as for parameters).

use crate::document::Document;
use crate::error::{Error, FieldError, Result};
use crate::platform::typed::Currencies;

/// The damaged values of `doc`, each with its field named (code [`crate::error::DAMAGED`]); empty
/// if every value reads ([`crate::platform::typed::bodies::damaged_fields`]).
pub fn damaged(ctx: &dyn crate::posting::BoundedReads, doc: &Document) -> Vec<FieldError> {
    crate::platform::typed::bodies::damaged_fields(ctx.app(), doc, &Currencies::of(ctx))
}

/// `Ok` if every stored value of `doc` reads, otherwise [`Error::Damaged`] naming the fields.
/// Posting by id, printing and creating a document on its basis run this check before reading the
/// document.
pub fn ensure_intact(ctx: &dyn crate::posting::BoundedReads, doc: &Document) -> Result<()> {
    let messages = damaged(ctx, doc);
    if messages.is_empty() {
        return Ok(());
    }
    Err(Error::Damaged {
        document: Some(doc.id),
        messages,
    })
}

/// Splits a reading of a stored document into its value or the damage it found. A field error
/// ([`Error::Validation`] from a strict reader, [`Error::Damaged`]) counts as document damage,
/// which the caller shows on the document instead of failing the whole response. Every other error
/// (database, program) stays an error.
pub fn split<T>(read: Result<T>) -> Result<std::result::Result<T, Vec<FieldError>>> {
    match read {
        Ok(v) => Ok(Ok(v)),
        Err(Error::Validation { messages } | Error::Damaged { messages, .. }) => Ok(Err(messages
            .into_iter()
            .map(|m| m.with_code(crate::error::DAMAGED))
            .collect())),
        Err(e) => Err(e),
    }
}

/// `doc` without the values `damage` names: the derived values of a damaged document (the
/// names of its references, its roles, its actions) are read from what is intact.
pub fn without_damaged(doc: &Document, damage: &[FieldError]) -> Document {
    let mut clean = doc.clone();
    super::posting::pipeline::without_refused(
        &mut clean,
        &Error::Validation {
            messages: damage.to_vec(),
        },
    );
    clean
}

/// Adds the messages of `more` that `into` has not got (one per field and text).
pub fn merge(into: &mut Vec<FieldError>, more: Vec<FieldError>) {
    for m in more {
        if !into
            .iter()
            .any(|g| g.field == m.field && g.message == m.message)
        {
            into.push(m);
        }
    }
}
