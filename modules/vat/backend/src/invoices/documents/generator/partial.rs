//! The two consolidated tax invoices of ст. 199 ПКУ: the compensating liabilities of п. 199.1 are
//! one amount by one share (п. 199.2), and Порядок № 1307 п. 11 wants «окремі зведені податкові
//! накладні» for the use in the supplies that are not an object of VAT (type 08) and in the exempt
//! ones (type 09), both with the code 2. The amount is divided in proportion to the untaxed
//! volumes of each kind of the period of the share ([`compensating::untaxed_kinds`]).

use engine::prelude::*;
use engine::typed::AnyDocRef;

use super::lookup::{kept, reason_of, special_invoices_for, special_invoices_of_month, total_of};
use crate::invoices::queries::compensating::{self, UntaxedKinds};
use crate::invoices::queries::first_event::{self, SpecialEvent, SpecialKind};
use crate::model::reasons::ReasonType;

/// The parts of the liabilities of a purchase by the type of the consolidated tax invoice.
pub(crate) type Parts = Vec<(ReasonType, Vec<SpecialEvent>)>;

/// The events of the partial use of one purchase divided between the consolidated tax invoices of
/// type 08 and 09: the VAT of the exempt part to the kopeck, its base in the same proportion, the
/// rest — not an object. One kind of untaxed supplies — one part.
pub(crate) fn parts_of(kinds: &UntaxedKinds, events: &[SpecialEvent]) -> Parts {
    let (mut not_object, mut exempt) = (Vec::new(), Vec::new());
    for e in events {
        let (base, vat) = kinds.exempt_sums(e.gross - e.vat, e.vat);
        let part = |gross: Amount, vat: Amount| SpecialEvent {
            gross,
            vat,
            ..e.clone()
        };
        if !vat.is_zero() {
            exempt.push(part(base + vat, vat));
        }
        if vat != e.vat {
            not_object.push(part(e.gross - base - vat, e.vat - vat));
        }
    }
    [
        (ReasonType::NotObjectSupplies, not_object),
        (ReasonType::ExemptSupplies, exempt),
    ]
    .into_iter()
    .filter(|(_, list)| !list.is_empty())
    .collect()
}

/// The untaxed volumes by kind the events of the purchase `recorder` are divided by — of the period
/// of the share of its date, the one the liabilities were charged with.
pub(crate) fn kinds_for(
    ctx: &dyn PostingReads,
    org: &Id,
    recorder: AnyDocRef,
    period: Period,
) -> Result<UntaxedKinds> {
    let on = match ctx.document_opt(&recorder.id())? {
        Some(d) => d.date,
        None => period.last_day(),
    };
    compensating::untaxed_kinds(ctx, org, on)
}

/// The parts ([`parts_of`]) of the liabilities `events` of the purchase `recorder` in `period`
/// without their consolidated tax invoice, and the tax invoices of the others. A tax invoice on the
/// whole amount (drawn up before the liabilities were divided, or for a purchase of one kind)
/// covers both parts.
pub(crate) fn missing_parts(
    ctx: &dyn PostingReads,
    org: &Id,
    recorder: AnyDocRef,
    period: Period,
    events: &[SpecialEvent],
) -> Result<(Parts, Vec<Document>)> {
    let existing = special_invoices_of_month(ctx, org, SpecialKind::PartialUse, &recorder, period)?;
    let parts = parts_of(&kinds_for(ctx, org, recorder, period)?, events);
    if existing.is_empty() {
        return Ok((parts, existing));
    }
    let mut missing = Vec::new();
    for (reason, list) in parts {
        if kept(existing.iter(), |d| Ok(reason_of(d)? == Some(reason)))?.is_empty() {
            missing.push((reason, list));
        }
    }
    if !missing.is_empty() {
        // Of every purchase of the period the tax invoices name.
        let mut whole = Amount::ZERO;
        for e in first_event::load_special(ctx, org, period.first_day(), period.last_day())? {
            if e.kind == SpecialKind::PartialUse
                && special_invoices_for(ctx, org, SpecialKind::PartialUse, &AnyDocRef(e.recorder))?
                    .iter()
                    .any(|d| existing.iter().any(|x| x.id == d.id))
            {
                whole += e.gross;
            }
        }
        if existing.iter().map(total_of).sum::<Result<Amount>>()? >= whole {
            missing.clear();
        }
    }
    Ok((missing, existing))
}
