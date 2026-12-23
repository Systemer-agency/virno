//! `vat.incomingInvoice.fill {doc}`: the «Заповнити за надходженням» command (Alt+F) of the «Вхідна
//! податкова накладна» form. It fills the supplier, the contract, the tax invoice date (when blank)
//! and the rows with VAT from the purchase named in the field «Документ надходження», as «Ввести на
//! підставі» does. The rows are replaced and the document is returned recalculated, not saved. Only
//! the part of the purchase's first event that no other registration of it has taken is filled; if
//! nothing is left, error 1001 is reported on the field.

use engine::access::DocAction;
use engine::prelude::*;
use engine::usecase::Access;
use engine::usecase::DocInput;
use engine::usecase::{Rule, Target};

use super::{FilledDocument, INCOMING_INVOICE_FILL};
use crate::invoices::documents::INCOMING;
use crate::invoices::documents::incoming_tax_invoice::{
    PURCHASE_FIELD, fill_from_source, purchase_fill_refusal, purchase_of, purchase_source,
    registered,
};

pub struct IncomingInvoiceFill;

impl Query for IncomingInvoiceFill {
    const NAME: &'static str = INCOMING_INVOICE_FILL;
    /// A form command: needs `EDIT` on the type of the document in the body, or `CREATE` if it is
    /// unsaved (the access plan baseline). A document that the body newly points to needs its
    /// `READ` (the object stage).
    const ACCESS: Access =
        Access::document(DocAction::Edit, Target::Body("doc")).rule(Rule::New("doc"));
    const DESCRIPTION: &'static str = "Реєстрація вхідної ПН з документа надходження: постачальник, договір, дата ПН і рядки з ПДВ, без запису";
    /// A form command builds the document and stores nothing, so it is a read. It reads the posted
    /// registrations of the purchase and the first events of its contract, which makes it a
    /// computation.
    type Speed = SlowOnLargeData;
    type Input = DocInput;
    type Output = FilledDocument;

    fn execute(&self, input: DocInput, ctx: &ReadCtx<'_>) -> Result<FilledDocument> {
        input.fill_read(ctx, INCOMING_INVOICE_FILL, |mut doc| {
            if doc.doc_type != INCOMING {
                return Err(Error::field(
                    "doc.type",
                    "За надходженням заповнюється лише реєстрація вхідної податкової накладної",
                ));
            }
            let Some(purchase) = purchase_of(ctx, &doc)? else {
                return Err(Error::field(
                    format!("doc.header.{PURCHASE_FIELD}"),
                    "Оберіть документ надходження: рядки заповнюються з нього",
                ));
            };
            // If nothing is left of the purchase's first event, say why instead of returning an
            // empty table.
            if let Some(text) = purchase_fill_refusal(ctx, &purchase, Some(doc.id))? {
                return Err(Error::field(format!("doc.header.{PURCHASE_FIELD}"), text));
            }
            // What the posted registrations of the purchase took, this one aside.
            let taken =
                engine::typed::Taken::of(ctx, engine::typed::AnyDocRef(purchase.id), &doc.id)?;
            fill_from_source(
                ctx,
                &purchase_source(ctx, &purchase)?,
                &mut doc,
                &registered(taken.docs()?),
            )?;
            let doc = ctx.draft_recalc(doc, &[])?.0;
            engine::actions::document_response(ctx, &doc).map(FilledDocument)
        })
    }
}
