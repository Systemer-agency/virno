//! Document lifecycle and the posting pipeline.
//!
//! Posting, unposting, the deletion mark and reposting of a document run through one sequence of
//! named stages inside the request transaction ([`pipeline`]):
//!
//! | № | stage | what |
//! |---|---|---|
//! | 1 | guard | postable, deletion mark, period lock of the old and the new date |
//! | 2 | validate | metadata, choice, `requiredWhen`, `DocumentType::check(Phase::Commit)`: all errors at once |
//! | 3 | build | `DocumentType::post` on a read-only connection ([`PostingCtx::build`]) |
//! | 4 | structural | rules of the entries and movements themselves; empty so far |
//! | 5 | write | the movements of the document are replaced (`source = 'primary'`) |
//! | 6 | derive | calculators for the dirty keys, run to a fixed point |
//! | 7 | control | negative balance control (on posting), receipts spent by others; the keys a calculator changed are checked before the commit (`engine.derived_balance_not_negative`) |
//! | 8 | integrity | the rules of the books for the touched recorders, in the dispatcher, before the commit |
//! | 9 | seal | version, `pri_core_document_versions`, journal of changes, `notify.changed`; at the commit, the monthly totals and the journal of the movements (`platform::ledger::seal`) |
//!
//! Any error rolls the whole call back. The files are [`ctx`] (the read-only view `post()` gets),
//! [`reads`] (the reads a posting may do, [`PostingReads`]), [`pipeline`] (the stages),
//! [`lifecycle`] (the operations of `doc.*` built on them), [`json`] (the API representation of a
//! document) and [`memo`] (the memo of one read pass of a call).

mod ctx;
mod json;
mod lifecycle;
pub mod memo;
pub(crate) mod pipeline;
pub(crate) mod reads;
pub(crate) mod refine;

pub use ctx::PostingCtx;

/// The token of the posting pipeline that opens the writer of the books
/// ([`crate::platform::ledger::writer::LedgerCap`]). Its constructor is private to this module, so
/// only the pipeline writes the rows of a document in the books.
pub struct PostingCap(());

impl PostingCap {
    /// Creates the token of the pipeline (this module only).
    fn new() -> Self {
        PostingCap(())
    }
}
pub(crate) use ctx::{ReadOnlyPhase, ReadOnlyWindow, is_readonly_refusal};
pub use lifecycle::{BasedOnOption, NewDraft, RepostAfter, RepostError, RepostResult};
pub(crate) use pipeline::with_type_errors;
pub(crate) use reads::check_read_ctx;
pub(crate) use reads::reads_of;
pub use reads::{BoundedReads, OrgStatement, OrgTables, OwnStatement, OwnTables, PostingReads};
pub(crate) use reads::{bounded_read_ctx, read_ctx};

use crate::app::App;
use crate::document::DocumentType;
use crate::error::{Error, Result};
use crate::meta::DocumentTypeMeta;

/// The registered type of `code` and its metadata, both of one entry of the registry: an
/// unknown type is the error of [`App::document_type`] (no «registered» assumption later).
pub(crate) fn registered<'a>(
    app: &'a App,
    code: &str,
) -> Result<(&'a dyn DocumentType, &'a DocumentTypeMeta)> {
    let ty = app.document_type(code)?;
    let meta = app
        .document_meta(code)
        .ok_or_else(|| Error::internal(format!("Тип документа «{code}» без метаданих")))?;
    Ok((ty, meta))
}
