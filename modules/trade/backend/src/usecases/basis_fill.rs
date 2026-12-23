//! `trade.basis.fill {doc}`: the «Заповнити за …» command (Alt+F) in the forms of documents whose
//! rows follow a base document chosen in a header field (`documents::common::basis`): «Повернення
//! товарів від покупця» from its sale and «Повернення товарів постачальнику» from its receipt (what
//! is left to return, at the prices of the base document), «Коригування реалізації» from the rows
//! of its sale. The rows are replaced by those of the base document; the document is returned
//! recalculated and not saved.

use engine::access::DocAction;
use engine::prelude::*;
use engine::usecase::{Access, Rule, Target};

use super::{BASIS_FILL, FilledDocument};
use crate::documents::codes::{CUSTOMER_RETURN, SALES_ADJUSTMENT, SUPPLIER_RETURN};
use engine::typed::{BasisFieldFill, fill_from_basis_field};
use engine::usecase::DocInput;

pub struct BasisFill;

impl Query for BasisFill {
    const NAME: &'static str = BASIS_FILL;
    /// A form command needs `EDIT` on the type of the document in the body, or `CREATE` for an
    /// unsaved one (the baseline access rule). A document that the body newly points to needs its
    /// `READ` (the object stage).
    const ACCESS: Access =
        Access::document(DocAction::Edit, Target::Body("doc")).rule(Rule::New("doc"));
    const DESCRIPTION: &'static str =
        "Рядки повернення чи коригування реалізації з документа-підстави, без запису";
    const DETAILS: &'static str = "Заповнити рядки документа з документа-підстави шапки: повернення — товарами, ще не поверненими за реалізацією (надходженням), за її цінами, коригування — рядками реалізації. Рядки замінюються; документ не записується.";
    /// A form command builds the document and stores nothing, so it is a read. It reads the base
    /// document through the «на підставі» factory (`fill_from_basis_field` over the whole read
    /// context), so it counts as a computation.
    type Speed = SlowOnLargeData;
    type Input = DocInput;
    type Output = FilledDocument;

    fn execute(&self, input: DocInput, ctx: &ReadCtx<'_>) -> Result<FilledDocument> {
        input.run_read(|mut doc| {
            let unsupported = || {
                Error::field(
                    "doc.type",
                    "З документа-підстави шапки заповнюються лише повернення товарів і коригування реалізації",
                )
            };
            // Names the field's base document for the text «Оберіть …».
            let label = match doc.doc_type.as_str() {
                CUSTOMER_RETURN | SALES_ADJUSTMENT => "реалізацію",
                SUPPLIER_RETURN => "надходження",
                _ => return Err(unsupported()),
            };
            // Uses the type's «на підставі» factory, the same as «Ввести на підставі» and the
            // choice of the base document in the field (`basis_field` of the type's handle).
            match fill_from_basis_field(ctx, &mut doc)? {
                BasisFieldFill::Filled => {}
                BasisFieldFill::Blank { field } => {
                    return Err(Error::field(
                        format!("doc.header.{field}"),
                        format!("Оберіть {label}: рядки заповнюються з неї"),
                    ));
                }
                BasisFieldFill::NoField => return Err(unsupported()),
            }
            let doc = ctx.draft_recalc(doc, &[])?.0;
            engine::actions::document_response(ctx, &doc).map(FilledDocument)
        })
    }
}
