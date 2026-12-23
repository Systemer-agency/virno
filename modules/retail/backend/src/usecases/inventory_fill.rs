//! `retail.inventory.fill {doc}` is a command of the store count form. It fills the count with
//! every item of the store's book balance and returns it recalculated (not saved).

use engine::access::DocAction;
use engine::prelude::*;
use engine::usecase::{Access, Rule, Target};
use engine::usecase::{DocInput, ErrorCode};

use super::FilledDocument;
use crate::documents::codes::RETAIL_INVENTORY;
use crate::documents::retail_inventory::{FILL_INVENTORY, fill_inventory};

pub struct InventoryFill;

impl Query for InventoryFill {
    const NAME: &'static str = FILL_INVENTORY;
    /// A command of the form: needs `EDIT` on the document's type, or `CREATE` for an unsaved
    /// document. A document the body newly refers to needs its own `READ` (checked at the object
    /// stage).
    const ACCESS: Access =
        Access::document(DocAction::Edit, Target::Body("doc")).rule(Rule::New("doc"));
    const DESCRIPTION: &'static str =
        "Рядки інвентаризації магазину з облікових залишків у цінах продажу, без запису";
    /// No such store (1004).
    const ERRORS: &'static [ErrorCode] = &[ErrorCode::NotFound];
    /// A form command builds the document and stores nothing, so it is a read; the book balance of
    /// the store is one key of `retail.stock`, so it is interactive.
    type Speed = Fast;
    type Input = DocInput;
    type Output = FilledDocument;

    fn execute(&self, input: DocInput, ctx: &dyn InteractiveReads) -> Result<FilledDocument> {
        input.run_read(|mut doc| {
            if doc.doc_type != RETAIL_INVENTORY {
                return Err(Error::field(
                    "doc.type",
                    "Заповнити за залишками можна лише інвентаризацію товарів у магазині",
                ));
            }
            fill_inventory(ctx, &mut doc)?;
            let doc = ctx.draft_recalc(doc, &[])?.0;
            engine::actions::document_response(ctx, &doc).map(FilledDocument)
        })
    }
}
