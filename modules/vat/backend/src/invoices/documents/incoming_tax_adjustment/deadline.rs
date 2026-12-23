//! The registration term of an incoming decreasing adjustment registered by the buyer
//! (п. 192.1 абз. 5, п. 201.10 ПКУ, ст. 120-1 ПКУ).

use engine::prelude::*;
use engine::typed::TypedRow;
use serde::Serialize;

use super::IncomingTaxAdjustmentHeader;
use crate::domain::rules::DeadlineRules;
use crate::invoices::documents::INCOMING_ADJUSTMENT;
use crate::invoices::documents::rows::InvoiceTotals;

/// Registration term of an incoming decreasing adjustment registered by us as the buyer
/// (п. 192.1 абз. 5, п. 201.10 ПКУ, ст. 120-1 ПКУ).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IncomingDeadline {
    pub received: Date,
    pub deadline: Date,
    pub registered: Date,
    pub days_late: i64,
    pub penalty: Amount,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// The buyer's number of days from the receipt ([`DeadlineRules::buyer_days`]); `None` if there
    /// is no term.
    #[serde(skip)]
    pub days: Option<i64>,
    /// The norm for the buyer's deadline (the article of the version it is read from).
    #[serde(skip)]
    pub deadline_basis: Option<String>,
    /// The paragraph that sets the penalty ([`DeadlineRules::buyer_penalty_basis`]); `None` if
    /// there is no penalty.
    #[serde(skip)]
    pub penalty_basis: Option<String>,
}

/// The term of an incoming decreasing adjustment: the buyer has 15 days (18 under martial law) from
/// the date of its receipt to register it, and the penalty for late registration follows the scale
/// of ст. 120-1 ПКУ. `None` for increases (the supplier registers them).
pub fn incoming_deadline(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
) -> Result<Option<IncomingDeadline>> {
    if doc.doc_type != INCOMING_ADJUSTMENT || super::is_increase(doc)? {
        return Ok(None);
    }
    let h = IncomingTaxAdjustmentHeader::F;
    let Some(supplier_date) = doc.header.read(h.supplier_date)? else {
        return Ok(None);
    };
    // saturate: an adjustment without the date it was received was received on the supplier's date
    let received = doc.header.read(h.received_date)?.unwrap_or(supplier_date);
    // saturate: a blank registration date means the date of the document (`fill`)
    let registered = doc.header.read(h.registration_date)?.unwrap_or(doc.date);
    let rules = DeadlineRules::load(ctx, supplier_date)?;
    let t = InvoiceTotals::F;
    // saturate: a blank document total is zero, as the form shows it
    let vat = doc.totals.read(t.vat)?.unwrap_or_default();
    let (days_late, penalty) = rules.buyer_penalty(
        received,
        registered,
        vat,
        // saturate: a blank document total is zero, as the form shows it
        doc.totals.read(t.amount)?.unwrap_or_default(),
    );
    Ok(Some(IncomingDeadline {
        received,
        deadline: rules.buyer_deadline(received),
        registered,
        days_late,
        penalty,
        note: (!rules.supported()).then(|| crate::domain::rules::TRANSITIONAL_NOTE.to_string()),
        days: rules.buyer_days.map(|d| d.get()),
        deadline_basis: rules.deadline_basis(received, true).map(str::to_string),
        penalty_basis: rules
            .buyer_penalty_basis(received, registered, vat)
            .map(str::to_string),
    }))
}
