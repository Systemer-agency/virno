//! The tax credit without a tax invoice (п. 201.11 ПКУ): the `CREDIT_DOCUMENT` events of
//! `vat_events` that a document writes for a transport ticket, a hotel bill, a bill for
//! communications or by meters, or a cash receipt within the daily limit (the advance report of
//! `mod-cash`). The return puts them in lines 10.1–10.3 by rate in the month of the event, that is,
//! by the date of the document that recognized the credit (a provisional decision: the date of the
//! advance report). Д1 т. 2.1 lists them by the seller's tax number and the month of the ticket or
//! receipt (графа 3, the document's «період складання») (unverified: the form names tax invoices,
//! and Порядок № 21 gives the п. 201.11 documents no separate rule).

use chrono::NaiveDate;
use engine::accounting::registers::vat_events::{VatDirection, VatEventKind, VatEventRecord};
use engine::prelude::*;
use engine::typed::RegisterRecord;
use engine::vat::VatRate;

/// One credit by a document of п. 201.11 ПКУ.
#[derive(Debug, Clone, PartialEq)]
pub struct DocumentCredit {
    /// The document that recognized the credit (the advance report): the source of the line in
    /// «Розшифровка декларації з ПДВ».
    pub recorder: Id,
    /// The seller.
    pub counterparty: Option<Id>,
    pub rate: VatRate,
    /// The amount without VAT (negative for a reversal).
    pub base: Amount,
    pub vat: Amount,
    /// The date of the ticket, the bill or the receipt.
    pub drawn_on: NaiveDate,
}

/// The credits by the documents of п. 201.11 ПКУ recognized in `period`.
pub fn document_credits(
    ctx: &dyn PostingReads,
    org: &Id,
    period: Period,
) -> Result<Vec<DocumentCredit>> {
    let f = VatEventRecord::F;
    let mut out = Vec::new();
    for m in ctx.movements(
        &MovementQuery::new(engine::vat::VAT_EVENTS, *org)
            .filter(
                DimFilter::new()
                    .dim(f.direction, &VatDirection::In)
                    .dim(f.event, &VatEventKind::DocumentCredit),
            )
            .after(MomentBound::start_of_day(period.first_day()))
            .through(MomentBound::end_of_day(period.last_day())),
    )? {
        let e = VatEventRecord::from_movement(&m)?;
        let attrs = m.attrs_as::<engine::vat::attrs::VatEventAttrs>()?;
        let Some(rate) = attrs.vat_rate else {
            continue;
        };
        let sign = if m.sign < 0 { -1 } else { 1 };
        // The writer puts the document's base and date in the attributes.
        let base: Amount = match attrs.base {
            Some(b) => b,
            None => e.amount_with_vat - e.vat_amount,
        };
        // saturate: an event posted before the writer recorded the document's date uses its own
        // date
        let drawn_on: NaiveDate = attrs.doc_date.unwrap_or(m.moment.date);
        out.push(DocumentCredit {
            recorder: m.recorder_id,
            counterparty: e.counterparty.map(|r| r.id()),
            rate,
            base: if sign < 0 { -base } else { base },
            vat: if sign < 0 {
                -e.vat_amount
            } else {
                e.vat_amount
            },
            drawn_on,
        });
    }
    Ok(out)
}
