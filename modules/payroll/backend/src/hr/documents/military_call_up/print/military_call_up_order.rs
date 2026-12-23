//! `hr.military_call_up_order` — the order of the document `hr.military_call_up`: «Наказ про
//! збереження місця роботи на час військової служби» or, for the return, «Наказ про повернення до
//! роботи після військової служби» (the title depends on which order is printed).
//!
//! There is no standard form, so the order has the mandatory details of a primary document (ст. 9
//! Закону № 996-XIV): the name of the organization, the title, the number and the date, the content
//! of the operation (the employee, the event, the period, the basis), and the signatures of the
//! head and of the employee.

use crate::hr::print::common::data_value;
use engine::prelude::*;
use engine::typed::TypedRow;
use print::format;
use serde::Serialize;

use crate::hr::documents::military_call_up::{CallUpEvent, MilitaryCallUpHeader};
use crate::hr::queries::employment::doc_types;
use crate::payroll::{OrderData, employee_block};
use crate::print::common::expect_document;

/// A text field of the draft: blank when not filled.
fn text(v: Option<String>) -> String {
    // saturate: a blank field of a draft prints as an empty line of the order
    v.unwrap_or_default()
}

/// Form `hr.military_call_up_order`.
pub struct MilitaryCallUpOrder;

/// The note section of the order.
#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
struct CallUpNote {
    note: String,
}

impl PrintForm for MilitaryCallUpOrder {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(
            "hr.military_call_up_order",
            "Наказ про збереження місця роботи на час військової служби",
        )
        .document(doc_types::MILITARY_CALL_UP)
        .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let doc = expect_document(
            input,
            "Наказ про збереження місця роботи на час військової служби",
        )?;
        // A draft prints too: the fields are read one by one, only the start date is required.
        let f = MilitaryCallUpHeader::F;
        let start = doc.header.read_req(f.start_date)?;
        let back = doc.header.read(f.event)? == Some(CallUpEvent::Return);
        // No amounts, so no «Розрахунок склав» (`OrderData::calc`).
        let (title, subject) = if back {
            (
                "Наказ про повернення до роботи після військової служби",
                "про повернення до роботи після військової служби",
            )
        } else {
            (
                "Наказ про збереження місця роботи на час військової служби",
                "про збереження місця роботи і посади на час військової служби",
            )
        };
        let mut d = OrderData::new(title, true);
        d.subject = subject.into();
        (d.employee, d.department) = employee_block(ctx, doc, start)?;
        d.line(
            "Підстава",
            match doc.header.read(f.event)? {
                Some(e) => e.label().to_string(),
                None => String::new(),
            },
            None,
        );
        let period = match doc.header.read(f.end_date)? {
            _ if back => format!("стати до роботи з {}", format::date(start)),
            Some(end) => format!("з {} по {}", format::date(start), format::date(end)),
            // ч. 3 ст. 119 КЗпП: the end is an event, not a date
            None => format!(
                "з {} на строк до закінчення особливого періоду або до дня фактичного звільнення з військової служби",
                format::date(start)
            ),
        };
        d.line("Період", period, None);
        d.line("Документ-підстава", text(doc.header.read(f.basis)?), None);
        if !back {
            d.line("ТЦК та СП", text(doc.header.read(f.tck)?), None);
        }
        let kept = doc.header.read(f.average_kept_until)?;
        let note = if back {
            "Працівник приступає до роботи з дати повернення; місце роботи і посаду за ним збережено на час військової служби (ч. 3 ст. 119 КЗпП). З цього дня час оплачується і враховується як звичайно.".to_string()
        } else if let Some(until) = kept {
            // The redaction of ч. 3 ст. 119 КЗпП before Закон № 2352-IX (norm
            // `hr.military_service_keeps_average`).
            format!(
                "Місце роботи, посада і середній заробіток зберігаються (ч. 3 ст. 119 КЗпП у ред. до Закону № 2352-IX); середній заробіток — по {}, його нараховує розрахунок зарплати за кожен місяць. Після цієї дати час не оплачується; у табелі — ІН.",
                format::date(until)
            )
        } else {
            "Місце роботи і посада зберігаються (ч. 3 ст. 119 КЗпП); середній заробіток з 19.07.2022 не зберігається. Час не оплачується; у табелі — ІН.".to_string()
        };
        d.sections.push(data_value(&CallUpNote { note }));
        d.build(ctx, doc)
    }
}
