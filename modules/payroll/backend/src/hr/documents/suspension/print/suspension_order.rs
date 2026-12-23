//! `hr.suspension_order` — «Наказ про призупинення дії трудового договору», document
//! `hr.suspension`.
//!
//! There is no standard form. It prints the mandatory details of a primary document (ст. 9 Закону
//! № 996-XIV) and, in the order the law lists them, what ч. 2 ст. 13 Закону № 2136-IX has required
//! of the order since 19.07.2022 (Закон № 2352-IX; the norm `hr.suspension_order_content`): the
//! reasons, the term, the number, categories, names and РНОКПП of the employees, how the parties
//! exchange information, and the conditions of resumption. An order under the first version of the
//! law prints the lines it has.

use crate::hr::print::common::data_value;
use engine::prelude::*;
use engine::typed::TypedRow;
use print::format;
use serde::Serialize;

use crate::hr::documents::suspension::norms::RESUME_NOTICE_DAYS;
use crate::hr::documents::suspension::{SuspensionHeader, SuspensionInitiative};
use crate::hr::model::catalogs::employee::Employee;
use crate::hr::queries::employment::doc_types;
use crate::payroll::{OrderData, employee_block};
use crate::print::common::expect_document;

/// Form `hr.suspension_order`.
pub struct SuspensionOrder;

/// The note section of the suspension order.
#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
struct SuspensionNote {
    note: String,
}

/// A text field of the draft that is filled.
fn filled(v: Option<String>) -> Option<String> {
    v.filter(|s| !s.trim().is_empty())
}

impl PrintForm for SuspensionOrder {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(
            "hr.suspension_order",
            "Наказ про призупинення дії трудового договору",
        )
        .document(doc_types::SUSPENSION)
        .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let doc = expect_document(input, "Наказ про призупинення дії трудового договору")?;
        // A draft prints too: the fields are read one by one, only the start date is required.
        let f = SuspensionHeader::F;
        let start = doc.header.read_req(f.start_date)?;
        // No amounts, so no «Розрахунок склав» (`OrderData::calc`).
        let mut d = OrderData::new("Наказ про призупинення дії трудового договору", true);
        d.subject = "про призупинення дії трудового договору".into();
        (d.employee, d.department) = employee_block(ctx, doc, start)?;
        d.line(
            "Підстава",
            "ст. 13 Закону України «Про організацію трудових відносин в умовах воєнного стану»",
            None,
        );
        if let Some(reasons) = filled(doc.header.read(f.reasons)?) {
            d.line("Причини призупинення", reasons, None);
        }
        if let Some(i) = doc.header.read(f.initiative)? {
            let who = match i {
                SuspensionInitiative::Employer => "роботодавця",
                SuspensionInitiative::Employee => "працівника",
            };
            d.line("Ініціатива", format!("з ініціативи {who}"), None);
        }
        if doc.header.read(f.agreement_extended)? == Some(true) {
            let basis = match filled(doc.header.read(f.agreement_basis)?) {
                Some(b) => format!(": {b}"),
                None => String::new(),
            };
            d.line(
                "Строк погоджено сторонами",
                format!("строк понад межу днів з ініціативи однієї сторони погоджено сторонами (абз. 4 ч. 1 ст. 13){basis}"),
                None,
            );
        }
        let mut period = match doc.header.read(f.end_date)? {
            Some(end) => format!("з {} по {}", format::date(start), format::date(end)),
            None => format!("з {}", format::date(start)),
        };
        if let (Some(end), Some(by_law)) = (
            doc.header.read(f.end_date)?,
            doc.header.read(f.effective_end)?,
        ) && by_law < end
        {
            period.push_str(&format!(
                "; за законом наказ діє по {} (абз. 2 ч. 2 ст. 13)",
                format::date(by_law)
            ));
        }
        d.line("Строк", period, None);
        d.line("Працівники", employees_line(ctx, doc, start)?, None);
        if let Some(way) = filled(doc.header.read(f.communication)?) {
            d.line("Спосіб обміну інформацією", way, None);
        }
        if let Some(cond) = filled(doc.header.read(f.resume_conditions)?) {
            let notice = match RESUME_NOTICE_DAYS.on(ctx, doc.date)? {
                Some(days) => format!(
                    "; про дострокове відновлення працівника повідомляють не пізніше ніж за {} календарних днів (абз. 5 ч. 1 ст. 13)",
                    days.get()
                ),
                None => String::new(),
            };
            d.line(
                "Умови відновлення дії трудового договору",
                format!("{cond}{notice}"),
                None,
            );
        }
        if let Some(basis) = filled(doc.header.read(f.basis)?) {
            d.line("Документ-підстава", basis, None);
        }
        d.sections.push(data_value(&SuspensionNote {
            note: "Призупинення дії трудового договору (ст. 13 Закону № 2136-IX): роботодавець не надає роботу, працівник її не виконує; час не оплачується; у табелі — ІН.".to_string(),
        }));
        d.build(ctx, doc)
    }
}

/// «Працівники»: the number, the category (the position and the division) and the name with the
/// РНОКПП (ч. 2 ст. 13 Закону № 2136-IX); one employee per order.
fn employees_line(ctx: &PrintCtx<'_>, doc: &Document, at: chrono::NaiveDate) -> Result<String> {
    let (person, department) = employee_block(ctx, doc, at)?;
    let field = |k: &str| match person.get(k).and_then(Value::as_str) {
        Some(s) => s.to_string(),
        None => String::new(),
    };
    let category: Vec<String> = [field("position"), department]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect();
    let rnokpp = match doc.header.read(SuspensionHeader::F.employee)? {
        Some(e) => {
            let r = Employee::load(ctx, &e.id())?.rnokpp;
            if r.trim().is_empty() {
                String::new()
            } else {
                format!(", РНОКПП {r}")
            }
        }
        None => String::new(),
    };
    Ok(format!(
        "кількість — 1; категорія — {}; {}{rnokpp}",
        category.join(", "),
        field("name")
    ))
}
