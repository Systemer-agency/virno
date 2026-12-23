//! The invariants of «Рахунок покупцю», checked on its structure (`engine::typed::DocInvariants`):
//! the rows, their amounts and items, and the buyer's contract. The pipeline runs them on posting
//! together with the generic checks and reports all errors at once (1001).

use engine::prelude::*;
use engine::typed::{DocDraft, DocInvariants};

use super::model::{CustomerInvoice, CustomerInvoiceHeader, CustomerInvoiceTables};
use crate::documents::common::{Side, check_lines, collect, load_deal, no_rows};

/// Read as a draft: its errors are reported together with the generic ones.
impl DocInvariants for CustomerInvoice {
    type Reading = DocDraft<CustomerInvoice>;

    // Invariants run when the document is saved or posted (Phase::Commit), with posting reads.
    fn check_reads(
        doc: &Self::Reading,
        ctx: &dyn engine::PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        let (t, date) = (CustomerInvoiceTables::F, doc.doc.date);
        if doc.tables.goods.is_empty() && doc.tables.services.is_empty() {
            errors.push(no_rows(t.goods, true));
        }
        check_lines(ctx, date, t.goods, &doc.tables.goods, errors)?;
        check_lines(ctx, date, t.services, &doc.tables.services, errors)?;
        let h = CustomerInvoiceHeader::F;
        collect(
            errors,
            load_deal(
                ctx,
                &doc.doc,
                Side::Customer,
                h.counterparty.name(),
                h.contract.name(),
            ),
        )?;
        Ok(())
    }
}
