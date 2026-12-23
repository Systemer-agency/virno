//! The movements and the entry of a part of the tax credit of an incoming tax invoice: Дт 641
//! (ПДВ) Кт 644 (supplier, contract) with the `vat.invoices` movements `IN` / `INVOICE` /
//! `OTHER` by rate; a negative part (the cover on the date of the invoice fell after it was
//! posted) is the reverse entry Дт 644 Кт 641 with expense movements.

use std::collections::BTreeMap;

use engine::prelude::*;

use engine::acc;
use engine::typed::TypedRow;
use engine::vat::VatRate;

use crate::domain::rows::RateSums;
use crate::invoices::documents::common::vat_tax_ref;
use crate::invoices::documents::incoming_tax_invoice::IncomingTaxInvoiceHeader;
use crate::model::rates::ua_date;
use crate::registers::vat_invoices::{
    self as register, InvoiceBasis, InvoiceDirection, InvoiceKind, InvoiceMovement,
};

/// The text of the credit entry of `doc` («ПДВ: податковий кредит за ПН №15 від 01.03.2026»), with
/// the date of the first event for a part recognized after the document.
pub fn content(doc: &Document, first_event: Option<chrono::NaiveDate>) -> Result<String> {
    let h = IncomingTaxInvoiceHeader::F;
    let base = format!(
        "ПДВ: податковий кредит за ПН № {} від {}",
        // saturate: an invoice without the supplier's number names none in the content
        doc.header.read(h.supplier_number)?.unwrap_or_default(),
        doc.header
            .read(h.supplier_date)?
            .map(ua_date)
            // saturate: an invoice without the supplier's date names none in the content
            .unwrap_or_default()
    );
    Ok(match first_event {
        Some(d) => format!("{base}, перша подія {} (п. 198.2 ПКУ)", ua_date(d)),
        None => base,
    })
}

/// Adds a part of the credit to `set`: the entry and the movements by rate, at `moment` (`None`
/// means the moment of the document) and on `line` (`None` means the set numbers it).
pub fn add_part(
    ctx: &ReadCtx<'_>,
    doc: &Document,
    sums: &BTreeMap<String, RateSums>,
    moment: Option<Moment>,
    line: Option<i64>,
    content: String,
    set: &mut MovementSet,
) -> Result<()> {
    let vat: Amount = sums.values().map(|s| s.vat).sum();
    let gross: Amount = sums.values().map(RateSums::gross).sum();
    if gross.is_zero() && vat.is_zero() {
        return Ok(());
    }
    let positive = !gross.is_negative() && !vat.is_negative();
    let h = IncomingTaxInvoiceHeader::F;
    let cp = Some(doc.header.read_req(h.counterparty)?);
    let contract = doc.header.read(h.contract)?;
    let (credit, taxes) = (
        acc::TAX_CREDIT.with((cp, contract)),
        acc::TAXES.with(Some(vat_tax_ref(ctx)?)),
    );
    let mut entry = if positive {
        acc::entry(taxes, credit, vat)
    } else {
        acc::entry(credit, taxes, vat.abs())
    }
    .content(content);
    if let Some(m) = moment {
        entry = entry.at(m);
    }
    if let Some(l) = line {
        entry = entry.line(l);
    }
    if !vat.is_zero() {
        set.entry(entry);
    }
    let mut abs = Vec::with_capacity(sums.len());
    for (r, s) in sums {
        let rate = VatRate::parse(r).ok_or_else(|| {
            Error::internal(format!("the rows of the tax credit have the rate «{r}»"))
        })?;
        abs.push((
            rate,
            RateSums {
                base: s.base.abs(),
                vat: s.vat.abs(),
            },
        ));
    }
    for mut m in register::movements(
        &InvoiceMovement {
            counterparty: cp,
            contract,
            direction: InvoiceDirection::In,
            kind: InvoiceKind::Invoice,
            basis: InvoiceBasis::Other,
            positive,
        },
        &abs,
    ) {
        if let Some(at) = moment {
            m = m.at(at);
        }
        if let Some(l) = line {
            m = m.line(l);
        }
        set.movement(m);
    }
    Ok(())
}
