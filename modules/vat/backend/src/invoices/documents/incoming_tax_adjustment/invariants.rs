//! The structural invariants of «Вхідний розрахунок коригування» (`engine::typed::DocInvariants`):
//! the organization and the contract, the rows, the dates of the adjustment, the adjusted incoming
//! tax invoice, a duplicate, the registered tax credit against the first event of purchases. The
//! pipeline runs them on posting together with the generic checks and reports every error at once
//! (1001).

use engine::prelude::*;
use engine::typed::{AnyDocRef, DocDraft, DocInvariants, FieldSet, TypedRow};

use super::{IncomingTaxAdjustment, IncomingTaxAdjustmentHeader};
use crate::invoices::documents::INCOMING_ADJUSTMENT;
use crate::invoices::documents::common::{
    check_contract, check_vat_payer, contract_key, draft_of_ref, duplicate_error, open_amount,
    opt_str, supplier_duplicate,
};
use crate::invoices::documents::incoming::{
    invoice_limit, limit_text, registered_incoming, registered_incoming_parts,
};
use crate::invoices::documents::incoming_tax_invoice::IncomingTaxInvoice;
use crate::invoices::documents::rows::{self, InvoiceTotals, ROWS};
use crate::invoices::documents::tax_adjustment::Effect;
use crate::invoices::queries::first_event::{self, ContractKey, Direction};
use crate::model::codes::{AdjustmentKind, AdjustmentReason};
use crate::model::rates::{money, ua_date};

const H: <IncomingTaxAdjustmentHeader as FieldSet>::Ids = IncomingTaxAdjustmentHeader::F;

/// A change of the nomenclature (код 104) is the supplier's adjustment of the tax invoice on an
/// advance: the reason «Зміна номенклатури» and the row of the tax invoice with «−» (Порядок № 1307
/// п. 21, 23).
fn check_nomenclature(doc: &DocDraft<IncomingTaxAdjustment>, errors: &mut Vec<FieldError>) {
    if doc.header.reason != Some(AdjustmentReason::Nomenclature) {
        errors.push(H.reason.error(
            "Для виду «Зміна номенклатури (ставки)» причина коригування — «Зміна номенклатури» (код 104)",
        ));
    }
    let minus = doc
        .tables
        .goods
        .iter()
        .any(|r| r.amount.is_some_and(|a| a.amount().is_negative()));
    if !minus && !doc.tables.goods.is_empty() {
        errors.push(FieldError::new(
            ROWS,
            "Зміна номенклатури — це рядок податкової накладної зі знаком «−» і новий рядок (п. 23 Порядку № 1307): додайте рядок ПН зі знаком «−», як у розрахунку коригування постачальника",
        ));
    }
}

/// The document is read as a draft (the reading of the hand-written checks), so its errors come
/// with the generic ones. A blank supplier's date, adjusted invoice or supplier raises only its own
/// error.
impl DocInvariants for IncomingTaxAdjustment {
    type Reading = DocDraft<IncomingTaxAdjustment>;

    fn check_reads(
        doc: &Self::Reading,
        ctx: &dyn engine::PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        let (h, date) = (&doc.header, doc.doc.date);
        let supplier_date = doc.required(&h.supplier_date, H.supplier_date)?;
        let ti_ref = doc.required(&h.tax_invoice, H.tax_invoice)?;
        let cp = doc.required(&h.counterparty, H.counterparty)?;
        let own = errors.len();
        check_vat_payer(ctx, &doc.doc.org, date, errors)?;
        check_contract(ctx, &doc.doc.org, h.contract, Some(cp), errors)?;
        let nomenclature = h.kind == Some(AdjustmentKind::Nomenclature);
        if nomenclature {
            check_nomenclature(doc, errors);
        }
        rows::check_rows_of(
            doc.tables.goods.iter(),
            if nomenclature {
                rows::Change::Signed
            } else {
                rows::Change::Positive
            },
            errors,
        );
        // A blank registration date means the date of the document (`fill`).
        // saturate: a blank registration date means the date of the document (the comment above)
        let registration = h.registration_date.unwrap_or(date);
        if supplier_date > date {
            errors.push(
                H.supplier_date
                    .error("Дата складання РК не може бути пізнішою за дату документа"),
            );
        }
        if registration < supplier_date {
            errors.push(
                H.registration_date
                    .error("Дата реєстрації в ЄРПН не може бути ранішою за дату складання РК"),
            );
        }
        if registration > date {
            errors.push(H.registration_date.error(
                "Коригування податкового кредиту відображається не раніше реєстрації РК: дата реєстрації пізніша за дату документа",
            ));
        }
        // п. 198.6 абз. 4 ПКУ: the days of a suspension of the registration (п. 201.16) run from
        // the date of the suspension to the day before the registration by the decision.
        if let Some(suspended) = h.suspended_from {
            if suspended < supplier_date {
                errors.push(
                    H.suspended_from.error(
                        "Дата зупинення реєстрації не може бути ранішою за дату складання РК",
                    ),
                );
            }
            if suspended >= registration {
                errors.push(H.suspended_from.error(
                    "Дата зупинення реєстрації має бути ранішою за дату реєстрації в ЄРПН (за рішенням про реєстрацію)",
                ));
            }
        }
        // A blank kind is a decrease, as the form's default; for a change of the nomenclature, the
        // sign of its VAT decides (the shared rule of the supplier's adjustment, `super::effect`).
        let increase = super::effect(&doc.doc)? == Effect::Increase;
        if let Some(received) = h.received_date {
            if received < supplier_date {
                errors.push(
                    H.received_date
                        .error("Дата отримання РК не може бути ранішою за дату його складання"),
                );
            }
            if received > registration {
                errors.push(H.received_date.error(
                    "Дата отримання РК не може бути пізнішою за дату його реєстрації в ЄРПН",
                ));
            }
        }
        // п. 198.6 абз. 4, 5 ПКУ (an increase of the credit within 365 calendar days from the date
        // the adjustment is drawn up) is the rule `vat.credit_only_registered_in_term`
        // (`crate::control::rules::credit_term`, 1001 at `supplierDate`)
        match draft_of_ref::<IncomingTaxInvoice>(ctx, ti_ref.r())? {
            Some(ti) => {
                if ti.doc.org != doc.doc.org {
                    errors.push(
                        H.tax_invoice
                            .error("Вхідна податкова накладна належить іншій організації"),
                    );
                }
                if !ti.doc.is_posted() || ti.doc.deletion_mark {
                    errors.push(H.tax_invoice.error(format!(
                        "Вхідна податкова накладна {} не проведена: коригувати можна лише зареєстровану ПН",
                        ti.doc.number
                    )));
                }
                if crate::invoices::documents::incoming_tax_invoice::awaits(&ti.doc)? {
                    errors.push(H.tax_invoice.error(format!(
                        "Вхідну податкову накладну {} ще не зареєстровано в ЄРПН: розрахунок коригування реєструють лише до зареєстрованої (п. 192.1 ПКУ). Вкажіть у накладній «Дату реєстрації в ЄРПН»",
                        ti.doc.number
                    )));
                }
                // Checks the same rule as the choice condition of `taxInvoice` (see
                // `TaxAdjustment`).
                if ti.header.counterparty != Some(cp) {
                    errors.push(H.tax_invoice.error(
                        "Постачальник у РК має збігатися з постачальником у податковій накладній",
                    ));
                }
                if let Some(ti_date) = ti.header.supplier_date
                    && supplier_date < ti_date
                {
                    errors.push(H.supplier_date.error(format!(
                        "Дата складання РК не може бути раніше дати податкової накладної ({})",
                        ua_date(ti_date)
                    )));
                }
                if !increase {
                    let open = open_amount(ctx, &ti.doc, Some(&AnyDocRef(doc.doc.id)))?;
                    let total = doc.totals.total_amount();
                    if total > open {
                        errors.push(FieldError::new(
                            ROWS,
                            format!(
                                "Сума зменшення {} перевищує залишок податкової накладної № {} ({})",
                                money(total),
                                // saturate: an invoice without the supplier's number names none in the message
                                ti.header.supplier_number.as_deref().unwrap_or(""),
                                money(open)
                            ),
                        ));
                    }
                }
            }
            None => errors.push(
                H.tax_invoice
                    .error("Вхідну податкову накладну, що коригується, не знайдено"),
            ),
        }
        // saturate: a blank number is the error of the generic checks and the number of none here
        let number = h.supplier_number.as_deref().unwrap_or("");
        let other = supplier_duplicate(
            ctx,
            INCOMING_ADJUSTMENT,
            &doc.doc,
            &cp.id(),
            number,
            supplier_date,
        )?;
        if let Some(e) = duplicate_error("РК", number, supplier_date, other.as_ref()) {
            errors.push(H.supplier_number.error(e));
        }
        if errors.len() == own {
            check_adjustment_against_first_event(ctx, &doc.doc, increase)?;
        }
        Ok(())
    }
}

/// Scope label of a contract key for messages: «договором «…»» / «постачальником «…»».
fn supplier_scope(ctx: &dyn engine::BoundedReads, key: ContractKey) -> Result<String> {
    Ok(match key.contract {
        Some(c) => format!("договором «{}»", ctx.repr(&c.to_string())?),
        None => format!("постачальником «{}»", ctx.repr(&opt_str(key.counterparty))?),
    })
}

/// The registered tax credit of a contract after an incoming adjustment must stay on the
/// right side of the first event of purchases: a decrease follows a return to the supplier or a
/// refund of a prepayment (the first event fell), an increase follows more supplies or payments.
fn check_adjustment_against_first_event(
    ctx: &dyn engine::PostingReads,
    doc: &Document,
    increase: bool,
) -> Result<()> {
    let key = contract_key(doc)?;
    let through = MomentBound::end_of_day(doc.date);
    let others = registered_incoming(ctx, &doc.org, key, through, Some(&AnyDocRef(doc.id)))?;
    // saturate: a blank document total is zero, as the form shows it
    let total = doc.totals.read(InvoiceTotals::F.total)?.unwrap_or_default();
    if increase {
        let (limit, cover) = invoice_limit(ctx, doc, key, through)?;
        if others + total > limit {
            return Err(Error::field(
                ROWS,
                format!(
                    "Податковий кредит за {} після збільшення ({}) перевищить першу подію за даними обліку на {} ({}). \
                     Перевірте суму РК або проведіть надходження чи оплату постачальнику.",
                    supplier_scope(ctx, key)?,
                    money(others + total),
                    ua_date(doc.date),
                    limit_text(limit, cover)
                ),
            ));
        }
        return Ok(());
    }
    // A rise of the cover whose tax invoice is not registered yet does not hold a decrease back,
    // because the supplier's adjustment refers to the fall of the cover alone.
    let (cover, rises, _) =
        first_event::cover_moves_of(ctx, &doc.org, Direction::In, key, through)?;
    let (receipts, _) =
        registered_incoming_parts(ctx, &doc.org, key, through, Some(&AnyDocRef(doc.id)))?;
    let floor = cover - (rises - receipts).max_of(Amount::ZERO);
    if others - total < floor {
        let room = (others - floor).max_of(Amount::ZERO);
        return Err(Error::field(
            ROWS,
            format!(
                "Сума зменшення {} перевищує зменшення першої події за {}: зареєстровано ПН і РК на {}, перша подія на {} — {}, тож зменшити можна не більше ніж на {}. \
                 Спершу проведіть повернення товарів постачальнику або повернення авансу постачальником.",
                money(total),
                supplier_scope(ctx, key)?,
                money(others),
                ua_date(doc.date),
                if floor == cover {
                    money(cover)
                } else {
                    format!(
                        "{}, з них {} — без зареєстрованої ПН постачальника",
                        money(cover),
                        money(cover - floor)
                    )
                },
                money(room)
            ),
        ));
    }
    Ok(())
}
