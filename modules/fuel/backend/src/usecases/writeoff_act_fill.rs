//! `fuel.writeoffAct.fill {doc}` — the command «Заповнити за подорожніми листами» of the write-off
//! act: fills the rows with the posted waybills of the organization in the period of the act (and
//! of its vehicle, when chosen), by date; returns the recalculated act (not saved).

use engine::access::DocAction;
use engine::prelude::*;
use engine::usecase::DocInput;
use engine::usecase::{Access, Rule, Target};

use super::{ACT_FILL, FilledDocument};
use crate::documents::fuel_writeoff_act::{self as act, DOC_TYPE};

pub struct WriteoffActFill;

impl Query for WriteoffActFill {
    const NAME: &'static str = ACT_FILL;
    /// A command of the form: needs `EDIT` on the document's type, or `CREATE` for an unsaved
    /// document. A document the body newly refers to needs its own `READ` (checked at the object
    /// stage).
    const ACCESS: Access =
        Access::document(DocAction::Edit, Target::Body("doc")).rule(Rule::New("doc"));
    const DESCRIPTION: &'static str =
        "Рядки акта списання ПММ з проведених подорожніх листів періоду, без запису";
    /// A form command that builds the document and stores nothing is a read; reading the posted
    /// waybills of the period makes it a computation.
    type Speed = SlowOnLargeData;
    type Input = DocInput;
    type Output = FilledDocument;

    fn execute(&self, input: DocInput, ctx: &ReadCtx<'_>) -> Result<FilledDocument> {
        input.run_read(|mut doc| {
            if doc.doc_type != DOC_TYPE {
                return Err(Error::field(
                    "doc.type",
                    "Заповнити за подорожніми листами можна лише акт списання ПММ",
                ));
            }
            act::fill(ctx, &mut doc)?;
            let doc = ctx.draft_recalc(doc, &[])?.0;
            engine::actions::document_response(ctx, &doc).map(FilledDocument)
        })
    }
}
