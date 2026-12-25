//! Report `vat.register_in`: the registered incoming tax invoices and adjustments.

use engine::prelude::*;
use engine::report::{ColumnKey, period_subtitle};
use engine::typed::{FieldSet, ReportParams, TypedRow};

use crate::invoices::documents::incoming_tax_adjustment::IncomingTaxAdjustmentHeader;
use crate::invoices::documents::incoming_tax_invoice::IncomingTaxInvoiceHeader;
use crate::invoices::documents::rows::InvoiceTotals;
use crate::invoices::documents::{INCOMING, INCOMING_ADJUSTMENT};
use crate::invoices::reports::{
    BASE, COUNTERPARTY, DATE, KIND, NUMBER, RegisterDocKind, RegisterParams, TOTAL, VAT,
};

pub struct RegisterIn;

const SUPPLIER_NUMBER: ColumnKey<String> = ColumnKey::flow("supplierNumber");
const SUPPLIER_DATE: ColumnKey<Date> = ColumnKey::flow("supplierDate");
const REGISTRATION_DATE: ColumnKey<Date> = ColumnKey::flow("registrationDate");

impl Report for RegisterIn {
    fn meta(&self) -> ReportMeta {
        ReportMeta::of("vat.register_in", "Реєстр отриманих податкових накладних")
            .params(RegisterParams::field_metas())
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let p = RegisterParams::from_params(params)?;
        let org = p.period.org();
        let (from, to) = p.period.range()?;
        let docs = ctx.all_documents(&DocFilter {
            org: Some(org),
            types: Some(vec![INCOMING.into(), INCOMING_ADJUSTMENT.into()]),
            from: Some(from),
            to: Some(to),
            status: Some(DocStatus::Posted),
            include_deleted: Some(false),
            counterparty: p.counterparty(),
            ascending: true,
            ..Default::default()
        })?;
        let mut r = ReportResult::new(
            "Реєстр отриманих податкових накладних",
            period_subtitle(from, to),
            vec![
                DATE.column("Дата"),
                NUMBER.column("Номер документа"),
                KIND.column("Вид"),
                SUPPLIER_NUMBER.column("№ ПН / РК постачальника"),
                SUPPLIER_DATE.column("Дата складання"),
                REGISTRATION_DATE.column("Дата реєстрації в ЄРПН"),
                COUNTERPARTY.column("Постачальник"),
                BASE.column("Обсяг без ПДВ"),
                VAT.column("ПДВ (податковий кредит)"),
                TOTAL.column("Сума з ПДВ"),
            ],
        );
        let names = ctx.names();
        let t = InvoiceTotals::F;
        // The supplier, its number and dates: one name in the headers of both documents.
        let h = IncomingTaxInvoiceHeader::F;
        let mut totals = (Amount::ZERO, Amount::ZERO, Amount::ZERO);
        for d in docs {
            // An invoice not registered in ЄРПН yet gives no credit: the journal shows its state.
            if crate::invoices::documents::incoming_tax_invoice::awaits(&d)? {
                continue;
            }
            // A decrease shows its totals with «−»; a change of the nomenclature already holds them
            // signed.
            let decrease = d.doc_type == INCOMING_ADJUSTMENT
                && crate::invoices::documents::tax_adjustment::row_sign(
                    d.header.read(IncomingTaxAdjustmentHeader::F.kind)?,
                ) < 0;
            let sum = |f| -> Result<Amount> {
                // saturate: a blank total of a saved document is zero, as the form shows it
                let a = d.totals.read(f)?.unwrap_or(Amount::ZERO);
                Ok(if decrease { -a } else { a })
            };
            let base = sum(t.amount)?;
            let vat = sum(t.vat)?;
            let total = sum(t.total)?;
            totals.0 += base;
            totals.1 += vat;
            totals.2 += total;
            let drill = Drill::document(d.id);
            let supplier = d
                .header
                .read(h.counterparty)?
                .map(|c| c.id().to_string())
                // saturate: a document without a counterparty shows blank
                .unwrap_or_default();
            let mut row = ReportRow::new(0)
                .put(&DATE, &d.date)
                .put(&NUMBER, &d.number)
                .put(
                    &KIND,
                    &if d.doc_type == INCOMING {
                        RegisterDocKind::Invoice
                    } else {
                        RegisterDocKind::adjustment(decrease)
                    }
                    .label(),
                )
                .put(
                    &SUPPLIER_NUMBER,
                    // saturate: an invoice without the supplier's number shows blank
                    &d.header.read(h.supplier_number)?.unwrap_or_default(),
                )
                .put(&COUNTERPARTY, &names.get(&supplier))
                .put(&BASE, &base)
                .put(&VAT, &vat)
                .put(&TOTAL, &total)
                .drill_row(
                    NUMBER.key(),
                    &[SUPPLIER_NUMBER.key(), BASE.key(), VAT.key(), TOTAL.key()],
                    &drill,
                );
            row = row.put_opt(&SUPPLIER_DATE, d.header.read(h.supplier_date)?.as_ref());
            row = row.put_opt(
                &REGISTRATION_DATE,
                d.header.read(h.registration_date)?.as_ref(),
            );
            r.rows.push(row);
        }
        r.totals.put(BASE.key(), totals.0);
        r.totals.put(VAT.key(), totals.1);
        r.totals.put(TOTAL.key(), totals.2);
        Ok(r)
    }
}
