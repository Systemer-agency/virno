//! `production.wipCount.fill {doc}` is a command of the «Інвентаризація незавершеного виробництва»
//! form: it adds the division's products that have costs or a balance on 23 and returns the
//! document recalculated, not saved.

use engine::access::DocAction;
use engine::prelude::*;
use engine::usecase::DocInput;
use engine::usecase::{Access, Rule, Target};

use super::{FILL_WIP_COUNT, FilledDocument};
use crate::documents::WIP_COUNT;
use crate::documents::wip_count::fill_wip_count;

pub struct WipCountFill;

impl Query for WipCountFill {
    const NAME: &'static str = FILL_WIP_COUNT;
    /// A command of the form: needs `EDIT` on the document's type, or `CREATE` for an unsaved
    /// document. A document the body newly refers to needs its own `READ` (checked at the object
    /// stage).
    const ACCESS: Access =
        Access::document(DocAction::Edit, Target::Body("doc")).rule(Rule::New("doc"));
    const DESCRIPTION: &'static str = "Рядки інвентаризації НЗВ з продуктів підрозділу з витратами або залишком на рахунку 23, без запису";
    /// A form command builds the document and stores nothing, so it is a read. It reads the balance
    /// and the entries of account 23 for a division, which makes it a computation.
    type Speed = SlowOnLargeData;
    type Input = DocInput;
    type Output = FilledDocument;

    fn execute(&self, input: DocInput, ctx: &ReadCtx<'_>) -> Result<FilledDocument> {
        input.run_read(|mut doc| {
            if doc.doc_type != WIP_COUNT {
                return Err(Error::field(
                    "doc.type",
                    "Заповнити так можна лише інвентаризацію незавершеного виробництва",
                ));
            }
            fill_wip_count(ctx, &mut doc)?;
            let doc = ctx.draft_recalc(doc, &[])?.0;
            engine::actions::document_response(ctx, &doc).map(FilledDocument)
        })
    }
}
