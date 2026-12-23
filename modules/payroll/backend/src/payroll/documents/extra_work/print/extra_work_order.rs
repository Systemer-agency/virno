//! `payroll.extra_work_order`: «Наказ про залучення до роботи понад норму» for the document
//! `payroll.extra_work`.
//!
//! There is no standard form, so it carries the mandatory details of a primary document (ст. 9
//! Закону № 996-XIV).

use engine::prelude::*;
use print::data::{self, Align, Col, Table};
use print::format;

use crate::hr::Employee;
use crate::payroll::documents::extra_work::{ExtraKind, ExtraWorkHeader, ROWS};
use crate::payroll::print::common::OrderData;
use crate::print::common::expect_document;
use engine::typed::TypedRow;

/// Form `payroll.extra_work_order`.
pub struct ExtraWorkOrder;

impl PrintForm for ExtraWorkOrder {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new("payroll.extra_work_order", "Наказ про роботу понад норму")
            .document(crate::payroll::documents::extra_work::EXTRA_WORK_DOC)
            .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let doc = expect_document(input, "Наказ про роботу понад норму")?;
        let mut d = OrderData::new("Наказ про роботу понад норму", true);
        d.subject = "про залучення до надурочних робіт, роботи в нічний час і у вихідні дні".into();
        d.line(
            "Підстава",
            doc.header
                .read(ExtraWorkHeader::F.basis)?
                // saturate: print: a missing or unreadable value prints as a blank cell (the
                // document was checked when posted)
                .unwrap_or_default(),
            Some("виробнича потреба; погодження з виборним органом профспілки (ст. 64 КЗпП)"),
        );
        let mut t = Table::new(vec![
            Col::text("Працівник", 1),
            Col::fixed("Дата", 22, Align::Center),
            Col::text("Вид роботи", 1),
            Col::fixed("Годин", 14, Align::Right),
            Col::text("Компенсація", 1),
        ]);
        for r in doc.table_draft(ROWS).strict()? {
            let name = match r.employee {
                Some(e) => Employee::load(ctx, &e.id())?.name,
                None => String::new(),
            };
            t.row(vec![
                name,
                // saturate: print: a missing or unreadable value prints as a blank cell (the
                // document was checked when posted)
                r.date.map(format::date).unwrap_or_default(),
                // saturate: print: a missing or unreadable value prints as a blank cell (the
                // document was checked when posted)
                r.kind.map(|k| k.label().to_string()).unwrap_or_default(),
                r.hours
                    .map(|h| format::decimal(h.value(), 0, 2))
                    // saturate: print: a missing or unreadable value prints as a blank cell (the
                    // document was checked when posted)
                    .unwrap_or_default(),
                match (r.kind, r.compensation) {
                    (Some(ExtraKind::Weekend), Some(c)) => c.label().to_string(),
                    _ => String::new(),
                },
            ]);
        }
        t.fit_width(data::PORTRAIT_WIDTH_MM);
        d.sections.push(json!({
            "table": t.to_json(),
            "note": "Надурочна робота оплачується в подвійному розмірі годинної ставки (ст. 106 КЗпП), робота в нічний час — не менше 20 % годинної ставки (ст. 108), робота у вихідний день — у подвійному розмірі або в одинарному з наданням іншого дня відпочинку (ст. 72). Нараховується в заробітній платі за місяць роботи.",
        }));
        d.build(ctx, doc)
    }
}
