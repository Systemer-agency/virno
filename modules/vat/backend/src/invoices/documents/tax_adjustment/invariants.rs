//! The invariants of «Розрахунок коригування» on its structure (`engine::typed::DocInvariants`):
//! the organization and the contract, the rows, the sequential number, the adjusted tax invoice (of
//! the organization, posted, of the same buyer) and the open amount of a decrease. An adjustment
//! that ЄРПН has frozen is not changed. The pipeline runs these invariants on posting together with
//! the generic checks and reports every error at once (1001).

use engine::prelude::*;
use engine::typed::{AnyDocRef, DocDraft, DocInvariants};

use super::{TaxAdjustment, TaxAdjustmentHeader};
use crate::invoices::documents::common::{
    check_contract, check_vat_payer, draft_of_ref, open_amount,
};
use crate::invoices::documents::numbering;
use crate::invoices::documents::rows::{self, ROWS};
use crate::invoices::documents::tax_invoice::TaxInvoice;
use crate::invoices::registers::erpn;
use crate::model::codes::AdjustmentKind;
use crate::model::rates::money;

/// Checks a change of the nomenclature: the reason is «Зміна номенклатури» (code 104 of every row,
/// п. 23 Порядку № 1307: a group has one reason), and every row with «−» names the row of the tax
/// invoice it takes out.
fn check_nomenclature(doc: &DocDraft<TaxAdjustment>, errors: &mut Vec<FieldError>) {
    let f = TaxAdjustmentHeader::F;
    if doc.header.reason != Some(crate::model::codes::AdjustmentReason::Nomenclature) {
        errors.push(f.reason.error(
            "Для виду «Зміна номенклатури (ставки)» причина коригування — «Зміна номенклатури» (код 104)",
        ));
    }
    let mut minus = false;
    for (i, r) in doc.tables.goods.iter().enumerate() {
        let negative = r.line.amount.is_some_and(|a| a.amount().is_negative());
        minus |= negative;
        if negative && r.invoice_line.is_none() {
            errors.push(rows::AdjustmentTables::F.goods.row_error(
                i,
                crate::invoices::documents::rows::AdjustmentRow::F.invoice_line,
                "рядок зі знаком «−» — рядок податкової накладної, що коригується: вкажіть його номер",
            ));
        }
    }
    if !minus && !doc.tables.goods.is_empty() {
        errors.push(FieldError::new(
            ROWS,
            "Зміна номенклатури — це рядок податкової накладної зі знаком «−» і новий рядок (п. 23 Порядку № 1307): додайте рядок ПН зі знаком «−»",
        ));
    }
}

/// The document is read as a draft (the reading of the hand-written checks): its errors come with
/// the generic ones.
impl DocInvariants for TaxAdjustment {
    type Reading = DocDraft<TaxAdjustment>;

    fn check_reads(
        doc: &Self::Reading,
        ctx: &dyn engine::PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        let (h, f) = (&doc.header, TaxAdjustmentHeader::F);
        // The adjusted tax invoice is required: one of the program, or one of the previous program
        // by its number and date, one of the two. If it is blank, only its own error is reported.
        let previous = super::previous_invoice(&doc.doc)?;
        // Under a contract with an advance of the opening balances, the adjustment may be to the
        // advance's tax invoice of the previous program before the accountant gives its number and
        // date. ЄРПН rejects the adjustment until then (`erpn::simulator::submit`).
        let before_books = match (&h.tax_invoice, &previous, h.contract) {
            (None, None, Some(c)) => {
                crate::invoices::queries::previous::has_opening_advance(ctx, &doc.doc.org, &c)?
            }
            _ => false,
        };
        let ti_ref = match (&h.tax_invoice, &previous) {
            (None, Some(_)) => None,
            (None, None) if before_books => None,
            _ => Some(doc.required(&h.tax_invoice, f.tax_invoice)?),
        };
        if ti_ref.is_some()
            && (h.previous_invoice_number.is_some() || h.previous_invoice_date.is_some())
        {
            errors.push(f.previous_invoice_number.error(
                "Розрахунок коригування складають або до податкової накладної програми, або до ПН попередньої програми (номер і дата) — заповніть одне з двох",
            ));
        }
        if let Some(p) = &previous {
            if p.date > doc.doc.date {
                errors.push(f.previous_invoice_date.error(
                    "Податкова накладна попередньої програми складена пізніше за розрахунок коригування",
                ));
            }
            if p.serial()?.is_none() {
                errors.push(f.previous_invoice_number.error(
                    "Номер ПН — порядковий номер у ЄРПН (цифри, з номером філії через «/» за потреби)",
                ));
            }
        }
        let own = errors.len();
        check_vat_payer(ctx, &doc.doc.org, doc.doc.date, errors)?;
        check_contract(ctx, &doc.doc.org, h.contract, h.counterparty, errors)?;
        let no_change = h.kind == Some(AdjustmentKind::NoChange);
        let nomenclature = h.kind == Some(AdjustmentKind::Nomenclature);
        if nomenclature {
            check_nomenclature(doc, errors);
        }
        // Порядок № 1307 п. 22: the adjustment for an error in the heading part has no rows.
        let header_only = h.reason == Some(crate::model::codes::AdjustmentReason::HeaderError);
        if header_only && !no_change {
            errors.push(f.reason.error(
                "«Помилка в заголовній частині» — лише для виду «Виправлення без зміни суми»",
            ));
        }
        if header_only && no_change {
            if !doc.tables.goods.is_empty() {
                errors.push(FieldError::new(
                    ROWS,
                    "Розрахунок коригування до заголовної частини рядків товарів не містить (п. 22 Порядку № 1307): виправлені реквізити шапки, без розділів А і Б",
                ));
            }
        } else {
            rows::check_rows_of(
                doc.tables.goods.iter().map(|r| &r.line),
                if no_change {
                    rows::Change::Zero
                } else if nomenclature {
                    rows::Change::Signed
                } else {
                    rows::Change::Positive
                },
                errors,
            );
        }
        if no_change && !header_only {
            // п. 23 Порядку № 1307: the row of the tax invoice being corrected is named
            for (i, r) in doc.tables.goods.iter().enumerate() {
                if r.invoice_line.is_none() {
                    errors.push(rows::AdjustmentTables::F.goods.row_error(
                        i,
                        crate::invoices::documents::rows::AdjustmentRow::F.invoice_line,
                        "виправлення без зміни суми: вкажіть рядок податкової накладної, що виправляється",
                    ));
                }
            }
        }
        // A change of the quantity keeps the price of the tax invoice row.
        for m in super::groups::price_mismatches(ctx, &doc.doc)? {
            errors.push(rows::AdjustmentTables::F.goods.row_error(
                m.index,
                rows::InvoiceRow::F.price,
                format!(
                    "кількість змінюється за ціною рядка № {} податкової накладної — {}, а не {} (п. 23 Порядку № 1307: рядок ПН зі знаком «−» і новий рядок тієї самої ціни); зміну ціни оформіть окремим рядком з кодом причини 101",
                    m.line.no(),
                    m.line_price.shown(),
                    m.price.shown(),
                ),
            ));
        }
        crate::invoices::documents::unit_codes::format_errors(&doc.doc, errors);
        if !rows::rows_by_invoices(ctx, &doc.doc)? {
            let list = crate::invoices::documents::unit_codes::list_of(ctx, &doc.doc)?;
            crate::invoices::documents::unit_codes::check(
                ctx,
                &list,
                doc.tables.goods.iter().map(|r| &r.line),
                errors,
            )?;
        }
        numbering::validate(ctx, &doc.doc, errors)?;
        let found = match &ti_ref {
            Some(r) => Some(draft_of_ref::<TaxInvoice>(ctx, r.r())?),
            None => None,
        };
        match found {
            // For a tax invoice of the previous program, the program has nothing to check it
            // against.
            None => {}
            Some(Some(ti)) => {
                if ti.doc.org != doc.doc.org {
                    errors.push(
                        f.tax_invoice
                            .error("Податкова накладна належить іншій організації"),
                    );
                }
                if !ti.doc.is_posted() || ti.doc.deletion_mark {
                    errors.push(f.tax_invoice.error(format!(
                        "Податкова накладна {} ще не проведена: розрахунок коригування проводять після неї. Проведіть ПН — «Надіслати всі неподані» в реєстрі ПН проведе й надішле спершу ПН, потім РК",
                        ti.doc.number
                    )));
                }
                // This is the same rule as the choice condition of `taxInvoice`: the generic check
                // reports the field first, and this text is then dropped. The rule is kept here so
                // that posting stays correct whatever the client sends.
                if ti.header.counterparty != h.counterparty {
                    errors
                        .push(f.tax_invoice.error(
                            "Покупець у РК має збігатися з покупцем у податковій накладній",
                        ));
                }
                // The engine rejects a tax invoice dated after the adjustment
                // (`.base_date(…).field_on_date(H.tax_invoice.name())`).
                //
                // A blank kind is a decrease, as the form's default. A change of the nomenclature
                // keeps the amount with VAT of the rows it replaces (its «−» rows are checked
                // against the rows of the invoice by their groups).
                if matches!(h.kind, Some(AdjustmentKind::Decrease) | None) {
                    let open = open_amount(ctx, &ti.doc, Some(&AnyDocRef(doc.doc.id)))?;
                    let total = doc.totals.total_amount();
                    if total > open {
                        errors.push(FieldError::new(
                            ROWS,
                            format!(
                                "Сума зменшення {} перевищує залишок податкової накладної {} ({})",
                                money(total),
                                ti.doc.number,
                                money(open)
                            ),
                        ));
                    }
                }
            }
            Some(None) => errors.push(
                f.tax_invoice
                    .error("Податкову накладну, що коригується, не знайдено"),
            ),
        }
        if errors.len() == own {
            erpn::check_unchanged(ctx, &doc.doc, "Розрахунок коригування")?;
        }
        Ok(())
    }
}
