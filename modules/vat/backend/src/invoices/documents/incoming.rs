//! The registered tax credit of a contract against the first event of purchases: shared by
//! the registration of incoming tax invoices and of incoming adjustments (п. 192.1 абз. 5, пп. «б» пп. 192.1.1, п. 198.6 ПКУ).

use engine::prelude::*;
use engine::typed::{AnyDocRef, Ref};

use crate::invoices::queries::first_event::{self, ContractKey, Direction};
use crate::model::rates::money;

use crate::registers::vat_invoices::{
    self as register, InvoiceKind, VatInvoiceRecord, VatInvoiceRecordFields,
};

const R: VatInvoiceRecordFields = VatInvoiceRecord::F;

fn in_filter(key: ContractKey) -> DimFilter {
    register::credit_filter(key.counterparty.map(Ref::new), key.contract.map(Ref::new))
}

/// Registered incoming tax invoices of a contract (gross, posted, excluding one document)
/// through a date.
pub fn registered_incoming(
    ctx: &dyn engine::PostingReads,
    org: &Id,
    key: ContractKey,
    through: MomentBound,
    exclude: Option<&AnyDocRef>,
) -> Result<Amount> {
    let filter = in_filter(key);
    let movements = ctx.movements(
        &MovementQuery::new(register::REGISTER, *org)
            .filter(filter)
            .through(through),
    )?;
    movements
        .iter()
        .filter(|m| exclude.is_none_or(|e| e.id() != m.recorder_id))
        .map(|m| {
            let gross = register::gross_of(&m.row)?;
            Ok(if m.sign < 0 { -gross } else { gross })
        })
        .sum::<Result<Amount>>()
}

/// The posted incoming documents of a contract through a date, as gross amounts and excluding one
/// document: `(receipts, decreases)`, that is, tax invoices with increasing adjustments, and
/// decreasing adjustments.
pub(super) fn registered_incoming_parts(
    ctx: &dyn engine::PostingReads,
    org: &Id,
    key: ContractKey,
    through: MomentBound,
    exclude: Option<&AnyDocRef>,
) -> Result<(Amount, Amount)> {
    let filter = in_filter(key);
    let movements = ctx.movements(
        &MovementQuery::new(register::REGISTER, *org)
            .filter(filter)
            .through(through),
    )?;
    let mut out = (Amount::ZERO, Amount::ZERO);
    for m in movements
        .iter()
        .filter(|m| exclude.is_none_or(|e| e.id() != m.recorder_id))
    {
        let gross = register::gross_of(&m.row)?;
        // The credit of an invoice taken back to the date of its first event (the calculator
        // `vat.input_credit`, kind `INVOICE`) is not a decreasing adjustment.
        if m.sign < 0 && m.row.dim(R.kind.name()) == Some(InvoiceKind::Adjustment.code()) {
            out.1 += gross;
        } else if m.sign < 0 {
            out.0 -= gross;
        } else {
            out.0 += gross;
        }
    }
    Ok(out)
}

/// The cover of purchases that a further tax invoice (or increasing adjustment) of a contract may
/// reach: the first event through the date, plus the falls of the cover (returns to the supplier,
/// refunds of prepayments) whose decreasing adjustments are not registered yet. The supplier issued
/// its invoices against the higher cover, and the tax credit is decreased only when its adjustment
/// is registered (п. 192.1 абз. 5, пп. «б» пп. 192.1.1 ПКУ). Returns `(limit, cover)`.
pub(super) fn invoice_limit(
    ctx: &dyn engine::PostingReads,
    doc: &Document,
    key: ContractKey,
    through: MomentBound,
) -> Result<(Amount, Amount)> {
    let (cover, _, falls) =
        first_event::cover_moves_of(ctx, &doc.org, Direction::In, key, through)?;
    let (_, decreased) =
        registered_incoming_parts(ctx, &doc.org, key, through, Some(&AnyDocRef(doc.id)))?;
    Ok((cover + (falls - decreased).max_of(Amount::ZERO), cover))
}

/// The amount shown as the first event in the messages: the cover, with the falls still to be
/// adjusted when there are such.
pub(super) fn limit_text(limit: Amount, cover: Amount) -> String {
    if limit == cover {
        money(cover)
    } else {
        format!(
            "{} з урахуванням повернень на {}, до яких РК постачальника ще не зареєстровано",
            money(limit),
            money(limit - cover)
        )
    }
}
