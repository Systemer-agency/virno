//! `inventory.count.fill {doc}` is a command of the inventory count form. It fills the document
//! with every item that has a book balance in its warehouse and returns it recalculated (not
//! saved).

use engine::access::DocAction;
use engine::prelude::*;
use engine::usecase::DocInput;
use engine::usecase::{Access, Rule, Target};

use super::FilledDocument;
use engine::typed::Kind;

use crate::documents::{FILL_COUNT, InventoryCount, fill_count};

pub struct CountFill;

impl Query for CountFill {
    const NAME: &'static str = FILL_COUNT;
    /// A command of the form: needs `EDIT` on the document's type, or `CREATE` for an unsaved
    /// document. A document the body newly refers to needs its own `READ` (checked at the object
    /// stage).
    const ACCESS: Access =
        Access::document(DocAction::Edit, Target::Body("doc")).rule(Rule::New("doc"));
    const DESCRIPTION: &'static str =
        "Рядки інвентаризації з облікових залишків складу, без запису";
    /// A form command builds the document and stores nothing, so it is a read. It reads the
    /// balances of every item in the warehouse, which makes it a computation.
    type Speed = SlowOnLargeData;
    type Input = DocInput;
    type Output = FilledDocument;

    fn execute(&self, input: DocInput, ctx: &ReadCtx<'_>) -> Result<FilledDocument> {
        input.run_read(|mut doc| {
            if doc.doc_type != InventoryCount::CODE {
                return Err(Error::field(
                    "doc.type",
                    "Заповнити за залишками можна лише інвентаризацію товарів",
                ));
            }
            fill_count(ctx, &mut doc)?;
            let doc = ctx.draft_recalc(doc, &[])?.0;
            engine::actions::document_response(ctx, &doc).map(FilledDocument)
        })
    }
}
