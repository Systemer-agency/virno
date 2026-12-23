//! `vat.complaint.fill {doc}`: the «Заповнити» command of the «Заява зі скаргою (Д6)» form
//! (п. 201.10 ПКУ). It proposes rows from the history of the books: purchases whose supplier did
//! not register his tax invoice in time, incoming tax invoices registered late, and decreasing
//! adjustments the buyer did not register in time, all within the 365 days of the right and not in
//! another posted application ([`candidates`]). The rows are replaced and the document is returned
//! recalculated, not saved. The form runs it by itself on a new draft (`onNew`): `doc.new` reads by
//! a key only, and the candidates are a computation over the history, so the application opens
//! already filled.

use engine::access::DocAction;
use engine::prelude::*;
use engine::usecase::Access;
use engine::usecase::DocInput;
use engine::usecase::{Rule, Target};

use super::{COMPLAINT_FILL, FilledDocument};
use crate::vat_return::documents::complaint::{COMPLAINT, fill_rows};

pub struct ComplaintFill;

impl Query for ComplaintFill {
    const NAME: &'static str = COMPLAINT_FILL;
    /// A form command: needs `EDIT` on the type of the document in the body, or `CREATE` if it is
    /// unsaved.
    const ACCESS: Access =
        Access::document(DocAction::Edit, Target::Body("doc")).rule(Rule::New("doc"));
    const DESCRIPTION: &'static str = "Рядки заяви зі скаргою (Д6), які пропонує програма: несвоєчасно зареєстровані ПН і РК у межах 365 днів права, без запису";
    /// A form command builds the document and stores nothing, so it is a read. It reads the
    /// purchases, registrations and adjustments of the history, which makes it a computation.
    type Speed = SlowOnLargeData;
    type Input = DocInput;
    type Output = FilledDocument;

    fn execute(&self, input: DocInput, ctx: &ReadCtx<'_>) -> Result<FilledDocument> {
        input.fill_read(ctx, COMPLAINT_FILL, |mut doc| {
            if doc.doc_type != COMPLAINT {
                return Err(Error::field(
                    "doc.type",
                    "Цією командою заповнюється лише заява зі скаргою (Д6)",
                ));
            }
            fill_rows(ctx, &mut doc)?;
            let doc = ctx.draft_recalc(doc, &[])?.0;
            engine::actions::document_response(ctx, &doc).map(FilledDocument)
        })
    }
}
