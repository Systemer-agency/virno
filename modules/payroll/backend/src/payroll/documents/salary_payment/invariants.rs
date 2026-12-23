//! The invariants of «Виплата зарплати» on its structure (`engine::typed::DocInvariants`).
//!

use engine::cash::{BankAccountData, BankAccountKind};
use engine::kinds::{BankAccount, CashDesk};
use engine::prelude::*;
use engine::typed::{DocDraft, DocInvariants, FieldSet, Kind, TypedRow};

use super::{
    PAYMENTS, PaymentAccount, PaymentLine, PaymentMethod, SalaryPayment, SalaryPaymentHeader,
    T_PAYMENTS, act_of_row, acts,
};

/// Invariants of the payment (`engine::typed::DocInvariants`): a payment by an act pays no more
/// than is left of it ([`acts::act_errors`]); the month, the holder of the method (of the
/// organization, not a VAT or deposit account, in hryvnias: Закон «Про оплату праці», ст. 23 ч. 1);
/// at least one row; the taxes of a row are not negative and only for an advance of a fee before
/// the act; positive amounts; employees of the organization. The payment is read as a draft: a
/// malformed month is reported with its own text, a malformed method or account reads as blank, and
/// a malformed holder, employee, act or amount is reported as the error of its field and stops the
/// document's own checks.
impl DocInvariants for SalaryPayment {
    type Reading = DocDraft<SalaryPayment>;

    fn check_reads(
        doc: &Self::Reading,
        ctx: &dyn engine::PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        let h = SalaryPaymentHeader::F;
        let l = PaymentLine::F;
        let cash = doc.header.method == Some(PaymentMethod::Cash);
        let holder_field = if cash {
            h.cash_desk.erased()
        } else {
            h.bank_account.erased()
        };
        doc.strict_fields(
            &[holder_field],
            &[
                PAYMENTS.column(l.employee),
                PAYMENTS.column(l.act),
                PAYMENTS.column(l.amount),
                PAYMENTS.column(l.pdfo),
                PAYMENTS.column(l.military_levy),
            ],
        )?;
        // A payment by an act pays no more than is left of it.
        errors.extend(acts::act_errors(ctx, &doc.doc)?);
        if doc.malformed(h.period) {
            errors.push(h.period.error("Місяць має формат РРРР-ММ"));
        }
        let (field, label, holder_type, id) = if cash {
            let f = h.cash_desk;
            (
                f.name(),
                f.label(),
                CashDesk::CODE,
                doc.header.cash_desk.map(|r| r.id()),
            )
        } else {
            let f = h.bank_account;
            (
                f.name(),
                f.label(),
                BankAccount::CODE,
                doc.header.bank_account.map(|r| r.id()),
            )
        };
        match id {
            None => errors.push(FieldError::new(
                field,
                format!("Не заповнено поле «{label}»"),
            )),
            Some(id) => {
                let holder = ctx.catalog_item_of(holder_type, &id)?;
                if holder.org.is_some_and(|o| o != doc.doc.org) {
                    errors.push(FieldError::new(
                        field,
                        format!("«{}» належить іншій організації", holder.name),
                    ));
                }
                // A cash desk has no kind of account.
                if matches!(
                    holder.data.read(<BankAccountData as FieldSet>::F.kind)?,
                    Some(BankAccountKind::Vat | BankAccountKind::Deposit)
                ) {
                    errors.push(FieldError::new(
                        field,
                        format!(
                            "З рахунку «{}» (СЕА ПДВ або депозитного) зарплату не виплачують: оберіть поточний рахунок",
                            holder.name
                        ),
                    ));
                }
                // The currency of the bank account or cash desk (the core service «Валюта»).
                let currency = engine::fx::currency_of(ctx, &holder)?;
                if currency != "UAH" {
                    errors.push(FieldError::new(
                        field,
                        format!(
                            "Зарплата виплачується в гривнях, а «{}» — у валюті {currency}",
                            holder.name
                        ),
                    ));
                }
            }
        }
        let rows = &doc.tables.payments;
        if rows.is_empty() {
            errors.push(FieldError::new(T_PAYMENTS, "Додайте хоча б одну виплату"));
        }
        let stored = doc.doc.rows(T_PAYMENTS);
        for (i, row) in rows.iter().enumerate() {
            // A blank tax counts as zero.
            let taxes = |test: fn(Amount) -> bool| {
                row.pdfo.is_some_and(test) || row.military_levy.is_some_and(test)
            };
            // A blank or unknown account reads as blank.
            let wages = row.account == Some(PaymentAccount::Wages);
            if taxes(Amount::is_negative) {
                errors.push(PAYMENTS.row_error(
                    i,
                    l.pdfo,
                    "утримані податки не можуть бути від'ємними",
                ));
            }
            if taxes(Amount::is_positive) && wages {
                errors.push(PAYMENTS.row_error(
                    i,
                    l.pdfo,
                    "ПДФО і військовий збір із заробітної плати утримує документ нарахування, а при виплаті — лише з винагороди за ЦПХ (663 або 685)",
                ));
            }
            // The act withholds the taxes of its fee (ПКУ пп. 168.1.1, 168.1.5).
            if taxes(|a| !a.is_zero())
                && !wages
                && act_of_row(ctx, &doc.doc, stored.len(), row.act.map(|a| a.id()), || {
                    Ok(row.employee.map(|e| e.id()))
                })?
                .is_some()
            {
                errors.push(PAYMENTS.row_error(
                    i,
                    l.pdfo,
                    "ПДФО і військовий збір з винагороди за актом утримує сам акт у своїй даті — у день нарахування доходу (ПКУ пп. 168.1.1, 168.1.5); виплата за актом проводить лише суму до виплати. Очистьте ПДФО і військовий збір у рядку",
                ));
            }
            if !row.amount.is_some_and(|a| a.is_positive()) {
                errors.push(PAYMENTS.row_error(
                    i,
                    l.amount,
                    "сума виплати має бути більшою за нуль",
                ));
            }
            if let Some(emp) = row.employee
                && let Some(item) = ctx.catalog_item_opt(&emp.id())?
                && item.org != Some(doc.doc.org)
            {
                errors.push(PAYMENTS.row_error(
                    i,
                    l.employee,
                    format!("працівник «{}» належить іншій організації", item.name),
                ));
            }
        }
        Ok(())
    }
}
