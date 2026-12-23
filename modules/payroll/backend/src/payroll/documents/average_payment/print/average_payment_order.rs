//! `payroll.average_payment_order`: «Наказ про оплату за середнім заробітком» for the document
//! `payroll.average_payment`.
//!
//! There is no standard form, so it carries the mandatory details of a primary document (ст. 9
//! Закону № 996-XIV).

use engine::prelude::*;
use engine::typed::{FieldSet, TypedRow};

use crate::payroll::documents::average_payment::AveragePaymentHeader;
use print::format;

use crate::hr::doc_types;
use crate::payroll::domain::rules::average::avg_reasons::AVG_BY_SALARY;
use crate::payroll::print::common::{OrderData, employee_block};
use crate::payroll::print::traced;
use crate::print::common::{expect_document, hryvnias};

/// Form `payroll.average_payment_order`.
pub struct AveragePaymentOrder;

impl PrintForm for AveragePaymentOrder {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(
            "payroll.average_payment_order",
            "Наказ про оплату за середнім заробітком",
        )
        .document(doc_types::AVERAGE_PAYMENT)
        .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let doc = expect_document(input, "Наказ про оплату за середнім заробітком")?;
        let f = AveragePaymentHeader::F;
        let h = AveragePaymentHeader::read_draft(&doc.header).strict()?;
        let start = doc.header.read_req(f.start_date)?;
        // saturate: print: a missing or unreadable value prints as a blank cell (the document was
        // checked when posted)
        let sum = h.amount.unwrap_or_default();
        let mut d = OrderData::new("Наказ про оплату за середнім заробітком", true);
        // The order includes the calculation of the amount.
        d.calc = true;
        d.subject = "про оплату часу за середнім заробітком".into();
        (d.employee, d.department) = employee_block(ctx, doc, start)?;
        d.line(
            "Підстава збереження середнього заробітку",
            // saturate: print: a missing or unreadable value prints as a blank cell (the document was
            // checked when posted)
            h.reason.map(|r| r.label().to_string()).unwrap_or_default(),
            None,
        );
        d.line(
            "Період",
            format!(
                "з {} по {}, {}",
                format::date(start),
                // saturate: print: a missing or unreadable value prints as a blank cell (the document was
                // checked when posted)
                h.end_date.map(format::date).unwrap_or_default(),
                kernel::words::counted(
                    // saturate: print: a missing or unreadable value prints as a blank cell (the document was
                    // checked when posted)
                    h.working_days.map_or(0, |d| d.get().unsigned_abs()),
                    ["робочий день", "робочі дні", "робочих днів"]
                )
            ),
            None,
        );
        d.line(
            "Підстава",
            // saturate: print: a missing or unreadable value prints as a blank cell (the document was
            // checked when posted)
            h.basis.clone().unwrap_or_default(),
            Some("наказ про відрядження, повістка, довідка"),
        );
        let title = "Розрахунок середнього заробітку (Порядок № 100, п. 2, 8: два місяці)";
        // The average and the amount of the stored explanation of the printed version; a version
        // without it prints the values and the note the document stored.
        let app = ctx.app();
        match (
            traced::field(ctx, doc, f.avg_daily.name())?,
            traced::field(ctx, doc, f.amount.name())?,
        ) {
            (Some(avg), Some(amount)) => {
                let mut lines = vec![json!(["Розрахунковий період", traced::base_period(&avg)])];
                if let Value::Array(l) = traced::average_lines(app, &avg) {
                    lines.extend(l);
                }
                lines.push(json!([
                    format!(
                        "Сума до нарахування: {}",
                        traced::formula_only(app, &amount)
                    ),
                    hryvnias(sum)
                ]));
                let note = [
                    traced::reasons_note(app, &avg),
                    traced::reasons_note(app, &amount),
                    traced::norms_text(app, &[&avg, &amount], doc.date),
                ]
                .into_iter()
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(" ");
                d.sections.push(json!({
                    "title": title,
                    // saturate: print: a missing or unreadable value prints as a blank cell (the document was
                    // checked when posted)
                    "table": if avg.reason(AVG_BY_SALARY).is_some() { Value::Null } else { traced::months_table(app, &avg).unwrap_or(Value::Null) },
                    "lines": lines,
                    "note": note,
                }));
            }
            _ => d.sections.push(json!({
                "title": title,
                "lines": [
                    // saturate: print: a missing or unreadable value prints as a blank cell (the document was
                    // checked when posted)
                    ["Середньоденна заробітна плата", hryvnias(h.avg_daily.unwrap_or_default())],
                    ["Сума до нарахування", hryvnias(sum)],
                ],
                // saturate: print: a missing or unreadable value prints as a blank cell (the document was
                // checked when posted)
                "note": h.calculation.clone().unwrap_or_default(),
            })),
        }
        d.build(ctx, doc)
    }
}
