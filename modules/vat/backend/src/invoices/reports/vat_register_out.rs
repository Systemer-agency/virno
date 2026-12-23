//! Report `vat.register_out`: the issued tax invoices and adjustments with their ЄРПН states.

use engine::prelude::*;
use engine::report::{ColumnKey, period_subtitle, std_params};
use engine::typed::{FieldSet, ReportParams, TypedRow};

use crate::invoices::documents::TAX_INVOICE;
use crate::invoices::documents::rows::InvoiceTotals;
use crate::invoices::documents::tax_adjustment::TaxAdjustmentHeader;
use crate::invoices::documents::tax_invoice::TaxInvoiceHeader;
use crate::invoices::registers::erpn::simulator::{issued_documents, status_line};
use crate::invoices::reports::{
    BASE, COUNTERPARTY, DATE, KIND, NUMBER, RegisterDocKind, RegisterParams, TOTAL, VAT,
};

pub struct RegisterOut;

const STATUS: ColumnKey<String> = ColumnKey::flow("status");
const DEADLINE: ColumnKey<Date> = ColumnKey::flow("deadline");
const REG_NUMBER: ColumnKey<String> = ColumnKey::flow("regNumber");
const PENALTY: ColumnKey<Amount> = ColumnKey::flow("penalty");

impl Report for RegisterOut {
    fn meta(&self) -> ReportMeta {
        ReportMeta::of(
            "vat.register_out",
            "Реєстр виданих податкових накладних і РК",
        )
        .params(RegisterParams::field_metas())
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let p = RegisterParams::from_params(params)?;
        let org = p.period.org();
        let (from, to) = p.period.range()?;
        let cp_filter = p.counterparty();
        let mut r = ReportResult::new(
            "Реєстр виданих податкових накладних і РК",
            period_subtitle(from, to),
            vec![
                DATE.column("Дата"),
                NUMBER.column("Номер"),
                KIND.column("Вид"),
                COUNTERPARTY.column("Покупець"),
                BASE.column("Обсяг без ПДВ"),
                VAT.column("ПДВ"),
                TOTAL.column("Сума з ПДВ"),
                STATUS.column("Стан у ЄРПН"),
                DEADLINE.column("Граничний строк"),
                REG_NUMBER.column("Реєстраційний №"),
                PENALTY.column("Штраф / прогноз"),
            ],
        );
        let today = ctx.today();
        let t = InvoiceTotals::F;
        let mut totals = (Amount::ZERO, Amount::ZERO, Amount::ZERO, Amount::ZERO);
        for d in issued_documents(ctx, &org, from, to)? {
            if !d.is_posted() {
                continue;
            }
            // The recipient of a tax invoice or an adjustment (one name in both headers).
            if cp_filter.is_some()
                && d.header
                    .read(TaxInvoiceHeader::F.counterparty)?
                    .map(|c| c.id())
                    != cp_filter
            {
                continue;
            }
            let line = status_line(ctx, &d, today)?;
            // The totals of an adjustment as the rows hold them: «−» of a decrease, the signed
            // totals of a change of the nomenclature as they are.
            let sign = if d.doc_type == TAX_INVOICE
                || crate::invoices::documents::tax_adjustment::row_sign(
                    d.header.read(TaxAdjustmentHeader::F.kind)?,
                ) > 0
            {
                Amount::from_int(1)
            } else {
                -Amount::from_int(1)
            };
            let sum = |f| -> Result<Amount> {
                Ok(d.totals
                    .read(f)?
                    // saturate: a blank total of a saved document is zero, as the form shows it
                    .unwrap_or(Amount::ZERO)
                    .mul_dec(sign.decimal()))
            };
            let base = sum(t.amount)?;
            let vat = sum(t.vat)?;
            let total = sum(t.total)?;
            totals.0 += base;
            totals.1 += vat;
            totals.2 += total;
            totals.3 += line.penalty;
            let drill = Drill::document(d.id);
            let decrease = crate::invoices::documents::tax_adjustment::is_decrease(&d)?;
            let kind = if d.doc_type == TAX_INVOICE {
                RegisterDocKind::Invoice
            } else {
                RegisterDocKind::adjustment(decrease)
            };
            let mut row = ReportRow::new(0)
                .put(&DATE, &d.date)
                .put(&NUMBER, &d.number)
                .put(&KIND, &kind.label())
                .put(&COUNTERPARTY, &line.counterparty_repr)
                .put(&BASE, &base)
                .put(&VAT, &vat)
                .put(&TOTAL, &total)
                .put(&STATUS, &line.status_label)
                .put(&DEADLINE, &line.deadline)
                .put(&PENALTY, &line.penalty)
                .drill_row(
                    NUMBER.key(),
                    &[BASE.key(), VAT.key(), TOTAL.key(), STATUS.key()],
                    &drill,
                );
            row = row.put_opt(&REG_NUMBER, line.reg_number.as_ref());
            if let Some(cp) = line.counterparty {
                row = row.drill(
                    COUNTERPARTY.key(),
                    Drill::report(
                        "vat.register_out",
                        std_params(&org, from, to, json!({"counterparty": cp})),
                    ),
                );
            }
            r.rows.push(row);
        }
        r.totals.put(BASE.key(), totals.0);
        r.totals.put(VAT.key(), totals.1);
        r.totals.put(TOTAL.key(), totals.2);
        r.totals.put(PENALTY.key(), totals.3);
        Ok(r)
    }
}
