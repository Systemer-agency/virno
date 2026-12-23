//! The port for the payments of invoices for payment issued to customers. An invoice
//! (`Cap::InvoiceForPayment`, «Рахунок покупцю» of the trade module) is not a primary document and
//! makes no entries (Закон № 996-XIV ст. 1, ст. 9 ч. 1): the books keep settlements by contract, so
//! «what is paid against an invoice» is a convention of the program, not an accounting figure. The
//! whole program uses one convention, the same as the matching of a bank statement: the posted
//! receipts of money whose field «Рахунок на оплату» names the invoice or that were entered on its
//! basis, from the invoice's payer and in its contract's currency. A payment by contract without a
//! reference, an offset and a refund of a payment do not pay an invoice.
//!
//! The money documents belong to the money module, which provides the port; the trade module (the
//! signal and the report «Рахунки покупцям без оплати») calls `ctx.port::<dyn InvoicePayments>()`.
//! Without a provider there are no payment documents in the build, so nothing is paid.

use std::collections::HashMap;

use kernel::{Amount, Date, Id};

use crate::ReadCtx;
use crate::error::Result;

/// The payments of an organization's invoices for payment.
#[engine_macros::scoped]
pub trait InvoicePayments: Send + Sync {
    /// How much the posted money receipts of `org` dated up to and including `to` paid against each
    /// invoice for payment, in the invoice currency (matched by the field «Рахунок на оплату» or
    /// «на підставі» the invoice, from its payer, in its contract's currency). An invoice with
    /// nothing paid is absent.
    fn paid(&self, ctx: &ReadCtx<'_>, org: &Id, to: Date) -> Result<HashMap<Id, Amount>>;

    /// How much the posted money receipts (of any date) paid against `invoice`, by the same
    /// convention as [`InvoicePayments::paid`]. The related documents tree («оплачено X з Y») reads
    /// one invoice, not every receipt of the organization.
    fn paid_for(&self, ctx: &ReadCtx<'_>, invoice: &crate::document::Document) -> Result<Amount>;
}
