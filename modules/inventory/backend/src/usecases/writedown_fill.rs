//! `inventory.writedown.fill {doc}` is a command of the form «Уцінка запасів до чистої вартості
//! реалізації». It adds every item in stock in the warehouse, with its book unit cost as the net
//! realisable value (П(С)БО 9 п. 24), and returns the document recalculated (not saved).

use engine::access::DocAction;
use engine::prelude::*;
use engine::usecase::DocInput;
use engine::usecase::{Access, Rule, Target};

use super::FilledDocument;
use engine::typed::Kind;

use crate::documents::{FILL_WRITEDOWN, InventoryWritedown, fill_writedown};

pub struct WritedownFill;

impl Query for WritedownFill {
    const NAME: &'static str = FILL_WRITEDOWN;
    /// A command of the form: needs `EDIT` on the document's type, or `CREATE` for an unsaved
    /// document. A document the body newly refers to needs its own `READ` (checked at the object
    /// stage).
    const ACCESS: Access =
        Access::document(DocAction::Edit, Target::Body("doc")).rule(Rule::New("doc"));
    const DESCRIPTION: &'static str =
        "Рядки уцінки запасів з товарів із залишком на складі, без запису";
    /// A form command builds the document and stores nothing, so it is a read. It reads the
    /// balances of every item in the warehouse, which makes it a computation.
    type Speed = SlowOnLargeData;
    type Input = DocInput;
    type Output = FilledDocument;

    fn execute(&self, input: DocInput, ctx: &ReadCtx<'_>) -> Result<FilledDocument> {
        input.run_read(|mut doc| {
            if doc.doc_type != InventoryWritedown::CODE {
                return Err(Error::field(
                    "doc.type",
                    "Заповнити за залишками можна лише уцінку запасів",
                ));
            }
            fill_writedown(ctx, &mut doc)?;
            let doc = ctx.draft_recalc(doc, &[])?.0;
            engine::actions::document_response(ctx, &doc).map(FilledDocument)
        })
    }
}
