//! The accepted reading («аванс за звільнене від ПДВ постачання є першою подією»): an advance
//! received for a supply exempt from VAT is a first event.
//!
//! A customer payment at the rate «Звільнено від ПДВ» (`EXEMPT`: a contract «без ПДВ» of a VAT
//! payer, or marked by the accountant) writes the event `PAYMENT` of the rate without VAT (zero
//! VAT, `attrs.vatRate = EXEMPT`; `posting::settlement`). So the tax invoice «Без ПДВ» and lines 5
//! and 5.1 of the return follow the advance (п. 187.1 «а», 201.7 ПКУ; Порядок № 1307 п. 17, 18; ЗІР
//! 101.24 № 43202), and the shipment that offsets it gives no separate tax invoice for the covered
//! part. A refund of such a payment is the same event reversed. Not a first event: a payment under
//! an export contract (as for taxed payments, п. 187.11 ПКУ). A nonresident under a contract of an
//! ordinary mode is a buyer like any other. A payment «Не є об'єктом» writes nothing (not an
//! object, ст. 196 ПКУ).

use engine::prelude::*;

use crate::documents::money_common::shared::{MoneyShared, PaymentRate, id_at};
use crate::model::ops::Op;
use engine::vat::PaymentVatRate;

/// Whether a customer payment (or its refund) at the rate «Звільнено від ПДВ» is a first event of
/// the exempt supply: the organization is a VAT payer on the date, and the contract is not an
/// export one (the mode of the contract decides, not the residence of the buyer).
pub(super) fn first_event(ctx: &dyn BoundedReads, doc: &Document, op: Op) -> Result<bool> {
    if !matches!(op, Op::CustomerPayment | Op::CustomerRefund)
        || PaymentRate::of_doc(doc)? != Some(PaymentRate::One(PaymentVatRate::Exempt))
        || !ctx.is_vat_payer(&doc.org, doc.date)?
    {
        return Ok(false);
    }
    // An export contract: the first event is not the payment (п. 187.11 ПКУ).
    if let Some(c) = id_at(&doc.header, MoneyShared::F.contract)?
        && engine::core_catalogs::is_export_contract(ctx, &c)?
    {
        return Ok(false);
    }
    Ok(true)
}
