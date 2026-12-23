//! `production.waste.fill {doc}` is a command of the «Звіт виробництва» form: it fills the
//! «Зворотні відходи» table from the specifications of the products (norm × output / qtyBase, the
//! price of possible use; НП(С)БО 16 п. 12) and returns the document recalculated, not saved. It
//! does not touch the materials or the backflush (BAS «Заповнити → Зворотні відходи за
//! специфікаціями»).

use engine::access::DocAction;
use engine::prelude::*;
use engine::usecase::DocInput;
use engine::usecase::{Access, Rule, Target};

use super::{FILL_WASTE, FilledDocument};
use crate::documents::{PRODUCTION_OUTPUT, production_output};

pub struct WasteFill;

impl Query for WasteFill {
    const NAME: &'static str = FILL_WASTE;
    /// A form command: it requires `EDIT` on the document type in the body (`CREATE` for an unsaved
    /// one); a document that the body newly points to needs its `READ`.
    const ACCESS: Access =
        Access::document(DocAction::Edit, Target::Body("doc")).rule(Rule::New("doc"));
    const DESCRIPTION: &'static str =
        "Зворотні відходи звіту виробництва за специфікаціями продуктів, без запису";
    /// A form command builds the document and stores nothing, so it is a read. It finds the
    /// specification of a product among all the specifications of the organization, which makes it
    /// a computation.
    type Speed = SlowOnLargeData;
    type Input = DocInput;
    type Output = FilledDocument;

    fn execute(&self, input: DocInput, ctx: &ReadCtx<'_>) -> Result<FilledDocument> {
        input.run_read(|mut doc| {
            if doc.doc_type != PRODUCTION_OUTPUT {
                return Err(Error::field(
                    "doc.type",
                    "Заповнити відходи за специфікаціями можна лише у звіті виробництва",
                ));
            }
            production_output::fill_waste_by_spec(ctx, &mut doc)?;
            let doc = ctx.draft_recalc(doc, &[])?.0;
            engine::actions::document_response(ctx, &doc).map(FilledDocument)
        })
    }
}
