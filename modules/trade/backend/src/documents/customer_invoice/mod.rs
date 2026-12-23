//! «Рахунок покупцю» (`trade.customer_invoice`): no movements; the basis for a sale and for incoming
//! payments. Its print form «Рахунок на оплату» also prints a sale.

mod invariants;
pub mod model;

pub mod print {
    pub mod invoice;
}

use engine::prelude::*;

use super::codes::CUSTOMER_INVOICE;
use super::common::{GOODS, SERVICES, recalc_tables};
use super::model::TradeTotals;
pub use model::{CustomerInvoice, CustomerInvoiceHeader, CustomerInvoiceTables};

/// Registers the document type.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.document(CustomerInvoiceType)
        .typed::<CustomerInvoice>()
        .seller_invoice_for_payment()
        .invariants();
}

/// «Рахунок покупцю»: no movements; the basis for a sale and for incoming payments.
pub struct CustomerInvoiceType;

impl DocumentType for CustomerInvoiceType {
    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::of(CUSTOMER_INVOICE, "Рахунок покупцю", "Рахунки покупцям")
            .total_labels(&crate::documents::model::TradeTotals::LABELS)
            .number_prefix("РП-")
            .not_postable()
            .printable()
            .header_of::<CustomerInvoiceHeader>()
            .tables_of::<CustomerInvoiceTables>()
            .totals_of::<TradeTotals>()
    }

    fn fill(&self, ctx: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        // The account the buyer pays to is derived (`engine::cash::receiving`).
        recalc_tables(ctx, doc, &[GOODS, SERVICES])
    }

    /// Shows the contract's «Оплатити до» under the blank field.
    fn view(
        &self,
        ctx: &dyn engine::BoundedReads,
        doc: &Document,
        out: &mut DocView,
    ) -> Result<()> {
        out.states(super::common::due_date_state(ctx, doc)?);
        Ok(())
    }
}
