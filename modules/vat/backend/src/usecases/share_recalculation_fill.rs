//! `vat.shareRecalculation.fill {doc}`: the command «Заповнити» of the form «Річний перерахунок
//! частки ПДВ (п. 199.4 ПКУ)». From the books of the year it fills the actual share of the year,
//! the rows by the incoming tax invoices with the partial use and the change of the liabilities
//! (the plan of the document; saving does not run it), and returns the document recalculated, not
//! saved. The form runs it by itself on a new draft (`onNew`), because `doc.new` reads by a key
//! only.

use engine::access::DocAction;
use engine::prelude::*;
use engine::usecase::Access;
use engine::usecase::DocInput;
use engine::usecase::{Rule, Target};

use super::{FilledDocument, SHARE_RECALC_FILL};
use crate::vat_return::documents::share_recalc::{SHARE_RECALC, fill_plan};

pub struct ShareRecalculationFill;

impl Query for ShareRecalculationFill {
    const NAME: &'static str = SHARE_RECALC_FILL;
    /// A form command: needs `EDIT` on the type of the document in the body, or `CREATE` if it is
    /// unsaved.
    const ACCESS: Access =
        Access::document(DocAction::Edit, Target::Body("doc")).rule(Rule::New("doc"));
    const DESCRIPTION: &'static str = "Річний перерахунок частки ПДВ з даних обліку року: частка й рядки вхідних ПН з частковим використанням, без запису";
    /// A form command builds the document and stores nothing, so it is a read. It reads the year's
    /// returns and purchases, which makes it a computation.
    type Speed = SlowOnLargeData;
    type Input = DocInput;
    type Output = FilledDocument;

    fn execute(&self, input: DocInput, ctx: &ReadCtx<'_>) -> Result<FilledDocument> {
        input.fill_read(ctx, SHARE_RECALC_FILL, |mut doc| {
            if doc.doc_type != SHARE_RECALC {
                return Err(Error::field(
                    "doc.type",
                    "Цією командою заповнюється лише річний перерахунок частки ПДВ",
                ));
            }
            fill_plan(ctx, &mut doc)?;
            let doc = ctx.draft_recalc(doc, &[])?.0;
            engine::actions::document_response(ctx, &doc).map(FilledDocument)
        })
    }
}
