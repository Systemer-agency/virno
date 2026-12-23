//! `production.materials.fill {doc}` is a command of the «Накладна-вимога» and «Звіт виробництва»
//! forms: it fills the materials (and the returnable waste of the output) from the specifications
//! of the products and returns the document recalculated but not saved (rows = norm × qty /
//! qtyBase).

use engine::access::DocAction;
use engine::prelude::*;
use engine::usecase::DocInput;
use engine::usecase::{Access, Rule, Target};

use super::{FILL_BY_SPEC, FilledDocument};
use crate::documents::{MATERIAL_ISSUE, PRODUCTION_OUTPUT, material_issue, production_output};

pub struct MaterialsFill;

impl Query for MaterialsFill {
    const NAME: &'static str = FILL_BY_SPEC;
    /// A command of the form: needs `EDIT` on the document's type, or `CREATE` for an unsaved
    /// document. A document the body newly refers to needs its own `READ` (checked at the object
    /// stage).
    const ACCESS: Access =
        Access::document(DocAction::Edit, Target::Body("doc")).rule(Rule::New("doc"));
    const DESCRIPTION: &'static str =
        "Матеріали накладної-вимоги або звіту виробництва за специфікаціями продуктів, без запису";
    /// A form command builds the document and stores nothing, so it is a read. It finds the
    /// specification of a product among all the specifications of the organization, which makes it
    /// a computation.
    type Speed = SlowOnLargeData;
    type Input = DocInput;
    type Output = FilledDocument;

    fn execute(&self, input: DocInput, ctx: &ReadCtx<'_>) -> Result<FilledDocument> {
        input.run_read(|mut doc| {
            match doc.doc_type.as_str() {
                MATERIAL_ISSUE => material_issue::fill_by_spec(ctx, &mut doc)?,
                PRODUCTION_OUTPUT => production_output::fill_by_spec(ctx, &mut doc)?,
                _ => {
                    return Err(Error::field(
                        "doc.type",
                        "Заповнити за специфікацією можна накладну-вимогу або звіт виробництва",
                    ));
                }
            }
            let doc = ctx.draft_recalc(doc, &[])?.0;
            engine::actions::document_response(ctx, &doc).map(FilledDocument)
        })
    }
}
