//! `vat.correction.fill {doc}`: the command «Заповнити» of the form «Уточнюючий розрахунок з ПДВ».
//! From the books and the filed return it fills columns 4–6, the underpayment, the fine and the
//! forecast of the interest for the period chosen (the plan of the document; saving does not run
//! it), and returns the document recalculated, not saved. It needs the period; the form runs it on
//! a new draft that has one (`onNew`).

use engine::access::DocAction;
use engine::prelude::*;
use engine::usecase::Access;
use engine::usecase::DocInput;
use engine::usecase::{Rule, Target};

use super::{CORRECTION_FILL, FilledDocument};
use crate::vat_return::documents::vat_correction::{VAT_CORRECTION, fill_plan};

pub struct CorrectionFill;

impl Query for CorrectionFill {
    const NAME: &'static str = CORRECTION_FILL;
    /// A form command: needs `EDIT` on the type of the document in the body, or `CREATE` if it is
    /// unsaved.
    const ACCESS: Access =
        Access::document(DocAction::Edit, Target::Body("doc")).rule(Rule::New("doc"));
    const DESCRIPTION: &'static str =
        "Уточнюючий розрахунок з ПДВ за даними обліку й поданою декларацією періоду, без запису";
    /// A form command builds the document and stores nothing, so it is a read. It reads the period
    /// from the books, the filed returns and the payments, which makes it a computation.
    type Speed = SlowOnLargeData;
    type Input = DocInput;
    type Output = FilledDocument;

    fn execute(&self, input: DocInput, ctx: &ReadCtx<'_>) -> Result<FilledDocument> {
        input.fill_read(ctx, CORRECTION_FILL, |mut doc| {
            if doc.doc_type != VAT_CORRECTION {
                return Err(Error::field(
                    "doc.type",
                    "Цією командою заповнюється лише уточнюючий розрахунок з ПДВ",
                ));
            }
            fill_plan(ctx, &mut doc)?;
            let doc = ctx.draft_recalc(doc, &[])?.0;
            engine::actions::document_response(ctx, &doc).map(FilledDocument)
        })
    }
}
