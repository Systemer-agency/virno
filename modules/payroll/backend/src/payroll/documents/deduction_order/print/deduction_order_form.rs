//! `payroll.deduction_order_form`: «Розпорядження про утримання із заробітної плати» for the
//! document `payroll.deduction_order`.
//!
//! There is no standard form, so it carries the mandatory details of a primary document (ст. 9
//! Закону № 996-XIV).

use engine::prelude::*;
use print::format;

use crate::payroll::documents::deduction_order::{
    DeductionKind, DeductionMethod, DeductionOrderHeader,
};
use crate::payroll::print::common::{OrderData, employee_block};
use crate::print::common::{expect_document, hryvnias};
use engine::typed::FieldSet;

/// Form `payroll.deduction_order_form`.
pub struct DeductionOrderForm;

impl PrintForm for DeductionOrderForm {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(
            "payroll.deduction_order_form",
            "Розпорядження про утримання із заробітної плати",
        )
        .document(crate::payroll::documents::deduction_order::DEDUCTION_DOC)
        .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let doc = expect_document(input, "Розпорядження про утримання із заробітної плати")?;
        let f = DeductionOrderHeader::F;
        let h = DeductionOrderHeader::read_draft(&doc.header).strict()?;
        let start = h.start_date.ok_or_else(|| {
            Error::field(
                f.start_date.name(),
                format!("Не заповнено поле «{}»", f.start_date.label()),
            )
        })?;
        let mut d = OrderData::new("Розпорядження про утримання із заробітної плати", true);
        // The order includes the calculation of the amount.
        d.calc = true;
        d.subject = "про утримання із заробітної плати".into();
        (d.employee, d.department) = employee_block(ctx, doc, start)?;
        d.line(
            "Вид утримання",
            // saturate: print: a missing or unreadable value prints as a blank cell (the document
            // was checked when posted)
            h.kind.map(|k| k.label().to_string()).unwrap_or_default(),
            None,
        );
        // saturate: print: a missing or unreadable value prints as a blank cell (the document
        // was checked when posted)
        let amount = h.amount.unwrap_or_default();
        // saturate: print: a missing or unreadable value prints as a blank cell (the document
        // was checked when posted)
        let debt_total = h.debt_total.unwrap_or_default();
        let size = match h.method {
            Some(DeductionMethod::Share) => format!(
                "{} заробітку",
                // saturate: print: a missing or unreadable value prints as a blank cell (the document
                // was checked when posted)
                h.share.map(|s| s.format_ua()).unwrap_or_default()
            ),
            Some(DeductionMethod::Percent) => format!(
                "{} %",
                h.percent
                    .map(|s| s.decimal().normalize().to_string())
                    // saturate: print: a missing or unreadable value prints as a blank cell (the document
                    // was checked when posted)
                    .unwrap_or_default()
            ),
            Some(DeductionMethod::Total) => format!("{} загалом", hryvnias(debt_total)),
            // A fixed sum; a blank method is printed the same way.
            Some(DeductionMethod::Fixed) | None => format!("{} на місяць", hryvnias(amount)),
        };
        d.line("Розмір", size, None);
        if h.min_guaranteed.is_some_and(|b| b) {
            d.line(
                "",
                "не менше мінімального гарантованого розміру аліментів (ст. 182 СК)".to_string(),
                None,
            );
        }
        if debt_total.is_positive() && h.method != Some(DeductionMethod::Total) {
            d.line("Загальна сума боргу", hryvnias(debt_total), None);
        }
        // A damage recovery order (ст. 136 КЗпП) shows the day the damage was found (it sets the
        // order term and the day of the average monthly earnings), the notice, the liability and
        // the limit of the order.
        if h.kind == Some(DeductionKind::Damage136) {
            d.line(
                f.damage_found_on.label(),
                date_text(h.damage_found_on),
                Some("розпорядження — не пізніше двох тижнів від цієї дати (ч. 2 ст. 136 КЗпП)"),
            );
            d.line(
                "Дата повідомлення працівника",
                date_text(h.notified_on),
                Some("до виконання — не раніше семи днів від цієї дати (ч. 2 ст. 136 КЗпП)"),
            );
            let liability = match h.liability {
                Some(l) => l.label().to_string(),
                None => String::new(),
            };
            d.line(f.liability.label(), liability, None);
            if let (Some(found), Some(emp)) = (h.damage_found_on, h.employee) {
                // Uses the same amount that the order check compares the damage with.
                let monthly = crate::payroll::documents::average_payment::average_monthly_on(
                    ctx,
                    doc,
                    &emp.id(),
                    found,
                )?;
                d.line(
                    "Середній місячний заробіток на дату виявлення",
                    hryvnias(monthly),
                    Some("межа покриття шкоди за розпорядженням (ч. 1 ст. 136 КЗпП; Порядок № 100, п. 8)"),
                );
            }
        }
        let recipient = match h.recipient {
            Some(r) => ctx
                .catalog_item_opt(&r.id())?
                .map(|c| c.name)
                // saturate: print: a missing or unreadable value prints as a blank cell (the document
                // was checked when posted)
                .unwrap_or_default(),
            None => String::new(),
        };
        d.line("Одержувач", recipient, None);
        d.line(
            "Період",
            format!(
                "з {}{}",
                format::date(start),
                h.end_date
                    .map(|e| format!(" по {}", format::date(e)))
                    // saturate: print: a missing or unreadable value prints as a blank cell (the document
                    // was checked when posted)
                    .unwrap_or_default()
            ),
            None,
        );
        d.line(
            "Підстава",
            format!(
                "{} {} {} {}",
                // saturate: print: a missing or unreadable value prints as a blank cell (the document
                // was checked when posted)
                h.basis.unwrap_or_default(),
                // saturate: print: a missing or unreadable value prints as a blank cell (the document
                // was checked when posted)
                h.basis_number.unwrap_or_default(),
                // saturate: print: a missing or unreadable value prints as a blank cell (the document
                // was checked when posted)
                h.basis_date.map(format::date).unwrap_or_default(),
                // saturate: print: a missing or unreadable value prints as a blank cell (the document
                // was checked when posted)
                h.issued_by.unwrap_or_default()
            )
            .trim()
            .to_string(),
            Some("виконавчий лист, постанова виконавця, заява працівника, наказ"),
        );
        let mut note = String::from(
            "Утримання провадяться із суми, що належить до виплати після утримання податків, у межах ст. 128 КЗпП і ст. 70 Закону «Про виконавче провадження»: разом не більше 70 % за наявності аліментів на неповнолітніх дітей, інакше 50 %; утримання за наказом роботодавця — не більше 20 % кожної виплати.",
        );
        if h.kind == Some(DeductionKind::Damage136) {
            note.push_str(" Покриття шкоди в розмірі, що не перевищує середнього місячного заробітку, провадиться за розпорядженням роботодавця, зробленим не пізніше двох тижнів з дня виявлення шкоди і зверненим до виконання не раніше семи днів з дня повідомлення працівника; у разі незгоди працівника — у порядку розгляду трудових спорів, у решті випадків — позовом до суду (ст. 136 КЗпП).");
        }
        d.sections.push(json!({ "note": note }));
        d.build(ctx, doc)
    }
}

/// A date on the form; an empty line if there is none.
fn date_text(v: Option<chrono::NaiveDate>) -> String {
    match v {
        Some(d) => format::date(d),
        None => String::new(),
    }
}
