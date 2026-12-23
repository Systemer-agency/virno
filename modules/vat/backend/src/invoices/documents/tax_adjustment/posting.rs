//! Posting of `vat.tax_adjustment`: an increase on the document date, a decrease on its
//! registration in ЄРПН, the tax credit of an adjustment of a tax invoice of type 14.

use engine::acc;
use engine::prelude::*;
use engine::typed::{FieldSet, TypedRow};

use super::TaxAdjustmentHeader;
use crate::invoices::documents::TAX_ADJUSTMENT;
use crate::invoices::documents::common::{
    invoice_basis, invoice_content, register_sums, vat_tax_ref,
};
use crate::invoices::documents::rows::ROWS;
use crate::invoices::documents::tax_invoice::TaxInvoiceHeader;
use crate::invoices::registers::erpn;
use crate::model::rates::ua_date;
use crate::model::reasons::ReasonType;
use crate::registers::vat_invoices::{
    self as register, InvoiceBasis, InvoiceDirection, InvoiceKind, InvoiceMovement,
};

const H: <TaxAdjustmentHeader as FieldSet>::Ids = TaxAdjustmentHeader::F;

/// Date on which a decreasing adjustment reduces the liabilities: the date of its registration
/// in ЄРПН (by the buyer, or by the supplier itself for a buyer that is not a VAT payer).
/// `None` while it is not registered (ПКУ пп. 192.1.1, останній абзац).
pub fn decrease_registered_on(ctx: &dyn PostingReads, doc: &Document) -> Result<Option<Date>> {
    Ok(
        erpn::submission_in(ctx, &doc.org, engine::typed::AnyDocRef(doc.id))?
            .filter(|r| r.status == erpn::Submitted::Registered)
            .and_then(|r| r.registered_at),
    )
}

/// Entry of a registered decreasing adjustment: Dt 641 (ПДВ) Ct 643 (counterparty, contract),
/// dated with the registration date (`None` before the registration, and for an adjustment of
/// the annual recalculation of the share, which books nothing).
pub fn decrease_entry(ctx: &dyn PostingReads, doc: &Document) -> Result<Option<GlEntry>> {
    // An adjustment of a redundant tax invoice (тип причини 20) books nothing: the correct tax
    // invoice carries the liabilities of its supply.
    if doc.doc_type != TAX_ADJUSTMENT || !super::is_decrease(doc)? || super::is_redundant(doc)? {
        return Ok(None);
    }
    // An adjustment of the annual recalculation of the share (п. 199.4 ПКУ): the recalculation
    // booked the decrease (red storno Дт 949 Кт 641) in the last period of the year (п. 199.5).
    if crate::vat_return::share_recalc::is_recalc_adjustment(ctx, doc)? {
        return Ok(None);
    }
    let Some(on) = decrease_registered_on(ctx, doc)? else {
        return Ok(None);
    };
    let cp = doc.header.read(H.counterparty)?;
    let contract = doc.header.read(H.contract)?;
    // The VAT the liabilities decrease by: the total of a decrease, the negative total VAT of a
    // change of the nomenclature (20 % → 7 %: 607,48).
    let vat = -super::signed_change(doc)?.0;
    let moment = if on == doc.date {
        doc.moment()
    } else {
        Moment::new(on, doc.seq)
    };
    // The registration closes «зменшення, що чекає реєстрації РК» for any reason (a return, a lower
    // price, a refunded advance, the minimum base).
    let pending =
        engine::vat::balance_kind::kind_ref(ctx, engine::vat::Kind643::PendingAdjustment)?;
    Ok(Some(
        acc::entry(
            acc::TAXES.with(Some(vat_tax_ref(ctx)?)),
            acc::TAX_LIABILITIES.with((cp, contract, pending)),
            vat,
        )
        .content(format!(
            "{}, зареєстровано в ЄРПН {}",
            invoice_content("розрахунок коригування", doc),
            ua_date(on)
        ))
        .at(moment),
    ))
}

pub(super) fn post(ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
    let h = TaxAdjustmentHeader::read(&doc.header)?;
    let (cp, contract) = (h.counterparty, h.contract);
    let effect = super::effect(doc)?;
    // Takes the VAT by which the liabilities change as a positive amount; a change of the
    // nomenclature holds it signed.
    let vat = super::signed_change(doc)?.0.abs();
    let tax = Some(vat_tax_ref(ctx)?);
    let increase = effect == super::Effect::Increase;
    let mut set = MovementSet::new();
    // Under п. 192.1 абз. 6 ПКУ, correcting an error without changing the compensation changes
    // neither the liabilities nor the volumes, so there is no entry and no movement of
    // `vat.invoices`.
    if effect == super::Effect::NoChange {
        return Ok(set);
    }
    // An increase was booked Кт 641 by the document of the event (the adjustment of the sale, the
    // price increase) or by a manual operation, so an adjustment drawn up by hand books nothing
    // either.
    //
    // A tax invoice of the previous program is an ordinary one: no type 14, the basis of an
    // ordinary tax invoice.
    let ti = match &h.tax_invoice {
        Some(link) => ctx.document_opt(&link.id())?,
        None => None,
    };
    let ti_header = match &ti {
        Some(t) => Some(TaxInvoiceHeader::read_draft(&t.header).strict()?),
        None => None,
    };
    // The liability of an adjustment of a tax invoice of type 14 is on 644 (the credit not
    // confirmed till the registration, `engine::vat::liability::reverse_charge_on_644`).
    let type14 = ti
        .as_ref()
        .map(crate::invoices::documents::is_reverse_charge)
        .transpose()?
        == Some(true)
        && engine::vat::liability::reverse_charge_on_644();
    if increase && type14 {
        set.entry(
            acc::entry(
                acc::TAX_CREDIT.with((cp, contract)),
                acc::TAXES.with(tax),
                vat,
            )
            .content(invoice_content("розрахунок коригування", doc)),
        );
    } else if increase && crate::invoices::documents::tax_invoice::books_liability(doc)? {
        set.entry(
            acc::entry(
                acc::TAX_LIABILITIES.with((
                    cp,
                    contract,
                    engine::vat::balance_kind::tax_invoice_scheme_kind(ctx)?,
                )),
                acc::TAXES.with(tax),
                vat,
            )
            .content(invoice_content("розрахунок коригування", doc)),
        );
    } else if let Some(mut entry) = decrease_entry(ctx, doc)? {
        if type14 {
            entry.cr = acc::TAX_CREDIT.account();
            // 644 keeps (counterparty, contract): the kind of 643 is not its analytics
            entry.cr_sub[2] = None;
        }
        set.entry(entry);
    }
    let basis = match &ti {
        Some(t) => invoice_basis(t)?,
        // An adjustment that names no invoice of the books (one issued before them) has the basis
        // «інше».
        None => InvoiceBasis::Other,
    };
    let reason = ti_header.and_then(|t| t.reason_type);
    for m in register::movements(
        &InvoiceMovement {
            counterparty: cp,
            contract,
            direction: InvoiceDirection::Out,
            kind: InvoiceKind::Adjustment,
            basis,
            positive: increase,
        },
        &adjustment_sums(doc, &h, increase)?,
    ) {
        set.movement(m);
    }
    if reason == Some(ReasonType::NonresidentServices) {
        reverse_charge_adjustment_credit(ctx, doc, &mut set, &h, (vat, increase))?;
    }
    Ok(set)
}

/// The sums by rate of an adjustment for `vat.invoices`, as the movement of its direction
/// (`increase`) holds them. The rows of a decrease or an increase go in as they are. The signed
/// rows of a change of the nomenclature are negated when it decreases the liabilities, so the
/// register holds one decrease (20 % −5 000,00 / −1 000,00 and 7 % +5 607,48 / +392,52 as an
/// expense: р. 7.1 А +607,48, Б −607,48 in the period that the registration rule of decreases
/// sets).
pub(crate) fn adjustment_sums(
    doc: &Document,
    h: &TaxAdjustmentHeader,
    increase: bool,
) -> Result<Vec<(engine::vat::VatRate, crate::domain::rows::RateSums)>> {
    let mut sums = register_sums(doc.rows(ROWS))?;
    if h.kind.signed_rows() && !increase {
        for (_, s) in sums.iter_mut() {
            s.base = -s.base;
            s.vat = -s.vat;
        }
    }
    Ok(sums)
}

/// An adjustment of a tax invoice of type 14 changes the service recipient's tax credit by the same
/// amount as its liabilities (п. 192.1, 198.6, 208.2 ПКУ). On registration in ЄРПН, a decrease
/// books Dt 644 Ct 641 and an increase books Dt 641 Ct 644. The liability of the adjustment is on
/// 644: an increase books Dt 644 Ct 641 on its date, and a decrease books Dt 641 Ct 644 on its
/// registration (the scheme through the tax invoice also passes it through 643). The `vat.invoices`
/// movements (in, adjustment, basis `REVERSE_CHARGE`) go to line 13.1 / 13.2 of the return, and the
/// liabilities to line 6.1 / 6.2 (Порядок № 21, розд. V п. 3 пп. 7, п. 4 пп. 1;
/// `crate::vat_return::queries::declaration::adjustment_in_line`).
fn reverse_charge_adjustment_credit(
    ctx: &dyn PostingReads,
    doc: &Document,
    set: &mut MovementSet,
    h: &TaxAdjustmentHeader,
    (vat, increase): (Amount, bool),
) -> Result<()> {
    let (cp, contract) = (h.counterparty, h.contract);
    let Some(rec) = erpn::submission(ctx, &doc.id)? else {
        return Ok(());
    };
    let Some(on) = rec
        .registered_at
        .filter(|_| rec.status == erpn::Submitted::Registered)
    else {
        return Ok(());
    };
    let moment = if on == doc.date {
        doc.moment()
    } else {
        Moment::new(on, doc.seq)
    };
    let tax = Some(vat_tax_ref(ctx)?);
    let content = format!(
        "{}, зареєстровано в ЄРПН {}",
        invoice_content("коригування податкового кредиту за ПН типу 14", doc),
        ua_date(on)
    );
    let on_644 = engine::vat::liability::reverse_charge_on_644();
    let credit = || acc::TAX_CREDIT.with((cp, contract));
    let scheme_kind = engine::vat::balance_kind::tax_invoice_scheme_kind(ctx)?;
    let liabilities = || acc::TAX_LIABILITIES.with((cp, contract, scheme_kind));
    let taxes = || acc::TAXES.with(tax);
    if increase {
        set.entry(
            acc::entry(taxes(), credit(), vat)
                .content(content.clone())
                .at(moment),
        );
        // The scheme «через податкову накладну» passes the liability through 643.
        if !on_644 {
            set.entry(
                acc::entry(credit(), liabilities(), vat)
                    .content(content)
                    .at(moment),
            );
        }
    } else {
        set.entry(
            acc::entry(credit(), taxes(), vat)
                .content(content.clone())
                .at(moment),
        );
        if !on_644 {
            set.entry(
                acc::entry(liabilities(), credit(), vat)
                    .content(content)
                    .at(moment),
            );
        }
    }
    for m in register::movements(
        &InvoiceMovement {
            counterparty: cp,
            contract,
            direction: InvoiceDirection::In,
            kind: InvoiceKind::Adjustment,
            basis: InvoiceBasis::ReverseCharge,
            positive: increase,
        },
        &adjustment_sums(doc, h, increase)?,
    ) {
        set.movement(m.at(moment));
    }
    Ok(())
}
