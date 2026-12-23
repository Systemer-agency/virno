//! `payroll.maternity_calc`: «Розрахунок допомоги у зв'язку з вагітністю та пологами» for the
//! document `payroll.maternity_leave`.
//!
//! There is no standard form, so it carries the mandatory details of a primary document (ст. 9
//! Закону № 996-XIV).

use engine::prelude::*;
use engine::typed::{FieldSet, TypedRow};

use crate::payroll::documents::maternity_leave::{MaternityLeaveHeader, PARTS};
use print::data::{self, Align, Col, Table};
use print::{format, words};

use crate::hr::doc_types;
use crate::payroll::domain::rules::average::avg_reasons::AVG_BY_SALARY;
use crate::payroll::model::catalogs::accrual_kind::{Kinds, kind_codes};
use crate::payroll::print::common::{OrderData, employee_block};
use crate::payroll::print::traced;
use crate::print::common::{expect_document, hryvnias, kind_text};

/// Form `payroll.maternity_calc`.
pub struct MaternityCalc;

impl PrintForm for MaternityCalc {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(
            "payroll.maternity_calc",
            "Розрахунок допомоги у зв'язку з вагітністю та пологами",
        )
        .document(doc_types::MATERNITY_LEAVE)
        .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let doc = expect_document(
            input,
            "Розрахунок допомоги у зв'язку з вагітністю та пологами",
        )?;
        let f = MaternityLeaveHeader::F;
        let h = MaternityLeaveHeader::read_draft(&doc.header).strict()?;
        let start = doc.header.read_req(f.start_date)?;
        // saturate: print: a missing or unreadable value prints as a blank cell (the document was
        // checked when posted)
        let days = h.days.map_or(0, |d| d.get());
        let mut d = OrderData::new(
            "Розрахунок допомоги у зв'язку з вагітністю та пологами",
            false,
        );
        d.subtitle = "Закон «Про відпустки», ст. 17; Порядок обчислення середньої заробітної плати для розрахунку виплат за загальнообов'язковим державним соціальним страхуванням (постанова КМУ від 26.09.2001 № 1266)".into();
        (d.employee, d.department) = employee_block(ctx, doc, start)?;
        d.head = false;
        d.line(
            "Листок непрацездатності (ЕЛН)",
            // saturate: print: a missing or unreadable value prints as a blank cell (the document was
            // checked when posted)
            h.certificate.clone().unwrap_or_default(),
            None,
        );
        d.line(
            "Відпустка",
            format!(
                "з {} по {}, {}",
                format::date(start),
                // saturate: print: a missing or unreadable value prints as a blank cell (the document was
                // checked when posted)
                h.end_date.map(format::date).unwrap_or_default(),
                kernel::words::counted(
                    days.unsigned_abs(),
                    ["календарний день", "календарні дні", "календарних днів"]
                )
            ),
            Some("70 + 56 (126), 70 + 70 (140) або 90 + 90 (180) днів; продовження — окремим документом"),
        );
        let mut t = Table::new(vec![
            Col::text("Місяць", 1),
            Col::fixed("З", 22, Align::Center),
            Col::fixed("По", 22, Align::Center),
            Col::fixed("Днів", 14, Align::Right),
            Col::fixed("Сума, грн", 26, Align::Right),
        ]);
        let mut total = Amount::ZERO;
        for r in doc.table_draft(PARTS).strict()? {
            // saturate: print: a missing or unreadable value prints as a blank cell (the document was
            // checked when posted)
            let amount = r.amount.unwrap_or_default();
            total += amount;
            t.row(vec![
                // saturate: print: a missing or unreadable value prints as a blank cell (the document was
                // checked when posted)
                r.action_period.map(format::period).unwrap_or_default(),
                // saturate: print: a missing or unreadable value prints as a blank cell (the document was
                // checked when posted)
                r.date_from.map(format::date).unwrap_or_default(),
                // saturate: print: a missing or unreadable value prints as a blank cell (the document was
                // checked when posted)
                r.date_to.map(format::date).unwrap_or_default(),
                // saturate: print: a missing or unreadable value prints as a blank cell (the document was
                // checked when posted)
                r.days.map_or(0, |d| d.get()).to_string(),
                format::amount(amount),
            ]);
        }
        t.bold_row(vec![
            "Разом".into(),
            String::new(),
            String::new(),
            days.to_string(),
            format::amount(total),
        ]);
        t.fit_width(data::PORTRAIT_WIDTH_MM);
        // The average and the benefit of the stored explanation of the printed version; a version
        // without it prints the values and the note the document stored.
        let app = ctx.app();
        let avg = traced::field(ctx, doc, f.avg_daily.name())?;
        let benefit = traced::field(ctx, doc, f.amount.name())?;
        if let Some(a) = &avg {
            let mut lines = vec![json!(["Розрахунковий період", traced::base_period(a)])];
            if let Value::Array(l) = traced::average_lines(app, a) {
                lines.extend(l);
            }
            d.sections.push(json!({
                "title": "Середня заробітна плата (Порядок № 1266)",
                // saturate: print: a missing or unreadable value prints as a blank cell (the document was
                // checked when posted)
                "table": if a.reason(AVG_BY_SALARY).is_some() { Value::Null } else { traced::months_table(app, a).unwrap_or(Value::Null) },
                "lines": lines,
                "note": traced::reasons_note(app, a),
            }));
        }
        let note = match &benefit {
            Some(b) => {
                let mut norms = vec![b];
                norms.extend(avg.as_ref());
                let mut parts = vec![format!("Розрахунок: {}.", traced::line(app, b))];
                parts.push(traced::norms_text(app, &norms, doc.date));
                parts.retain(|p| !p.is_empty());
                parts.join(" ")
            }
            // saturate: print: a missing or unreadable value prints as a blank cell (the document was
            // checked when posted)
            None => h.calculation.clone().unwrap_or_default(),
        };
        d.sections.push(json!({
            "title": "Розрахунок",
            "lines": [
                // saturate: print: a missing or unreadable value prints as a blank cell (the document was
                // checked when posted)
                ["Середньоденна заробітна плата", hryvnias(h.avg_daily.unwrap_or_default())],
                ["Відсоток оплати (незалежно від страхового стажу)", "100 %"],
                // saturate: print: a missing or unreadable value prints as a blank cell (the document was
                // checked when posted)
                ["Сума допомоги", hryvnias(h.amount.unwrap_or_default())],
                // saturate: print: a missing or unreadable value prints as a blank cell (the document was
                // checked when posted)
                ["Дата рішення комісії із соціального страхування", h.commission_date.map(format::date).unwrap_or_default()],
                // saturate: print: a missing or unreadable value prints as a blank cell (the document was
                // checked when posted)
                ["Заява-розрахунок до ПФУ", format!("{} {}", h.application_number.clone().unwrap_or_default(), h.application_date.map(format::date).unwrap_or_default()).trim().to_string()],
            ],
            "note": note,
        }));
        // The employer assigns and pays the benefit at the expense of the Pension Fund (ч. 1 і 3
        // ст. 22, ст. 26 Закону № 1105-XIV) and charges ESV on it by months (Інструкція № 449,
        // розд. IV п. 2 пп. 2).
        let entry = kind_text(&Kinds::load(ctx)?, kind_codes::MATERNITY)?;
        d.sections.push(json!({
            "title": "Розподіл за місяцями відпустки",
            "table": t.to_json(),
            "note": format!("Допомогу призначає і виплачує роботодавець за основним місцем роботи коштом Пенсійного фонду України: її нараховують у заробітній платі за місяць початку відпустки ({entry}) і виплачують у найближчий строк виплати заробітної плати; кошти ПФУ надходять за заявою-розрахунком (ст. 26 Закону № 1105-XIV). ПДФО і військовий збір не утримуються (пп. 165.1.1 ПКУ). Єдиний внесок 22 % роботодавець нараховує своїм коштом окремо за кожен місяць відпустки (Інструкція № 449, розд. IV п. 2 пп. 2); у Д1 — рядки за місяцями з категорією 42, у розділі I податкового розрахунку — рядок 1.5."),
        }));
        d.words = words::words_uah(total);
        d.words_label = "Сума допомоги";
        d.build(ctx, doc)
    }
}
