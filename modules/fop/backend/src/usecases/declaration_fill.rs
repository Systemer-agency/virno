//! `fop.declaration.fill {doc}` — a command of the declaration form: fills the rows,
//! КВЕД and annex 1 from the data and returns the document recalculated (not saved).

use engine::access::DocAction;
use engine::prelude::*;
use engine::usecase::Access;
use engine::usecase::{DocInput, ErrorCode};
use engine::usecase::{Rule, Target};

use super::FilledDocument;
use crate::documents::fop_declaration::{FILL_COMMAND, fill_document};
use crate::documents::{FOP_DECLARATION, LEGAL_DECLARATION};

pub struct DeclarationFill;

impl Query for DeclarationFill {
    const NAME: &'static str = FILL_COMMAND;
    /// A command of the form: needs `EDIT` on the document's type, or `CREATE` for an unsaved
    /// document. A document the body newly refers to needs its own `READ` (checked at the object
    /// stage).
    const ACCESS: Access =
        Access::document(DocAction::Edit, Target::Body("doc")).rule(Rule::New("doc"));
    const DESCRIPTION: &'static str =
        "Рядки декларації платника єдиного податку з даних обліку, без запису";
    /// The document of the wrong type for the organization or a clarifying declaration without
    /// the filed one (1006); no such organization (1004).
    const ERRORS: &'static [ErrorCode] = &[ErrorCode::NotFound, ErrorCode::Business];
    /// A form command that builds the document and stores nothing is a read; computing the income
    /// and tax of the declaration period makes it a computation.
    type Speed = SlowOnLargeData;
    type Input = DocInput;
    type Output = FilledDocument;

    fn execute(&self, input: DocInput, ctx: &ReadCtx<'_>) -> Result<FilledDocument> {
        input.fill_read(ctx, FILL_COMMAND, |mut doc| {
            if doc.doc_type != FOP_DECLARATION && doc.doc_type != LEGAL_DECLARATION {
                return Err(Error::field(
                    "doc.type",
                    "Заповнити за даними обліку можна лише декларацію платника єдиного податку",
                ));
            }
            fill_document(ctx, &mut doc)?;
            let doc = ctx.draft_recalc(doc, &[])?.0;
            engine::actions::document_response(ctx, &doc).map(FilledDocument)
        })
    }
}
