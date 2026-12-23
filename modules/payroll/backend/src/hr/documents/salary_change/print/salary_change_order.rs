//! `hr.salary_change_order` — «Наказ про зміну посадових окладів», document `hr.salary_change`.
//! There is no standard form, so the order has the mandatory details of ст. 9 Закону № 996-XIV and
//! follows ДСТУ 4163:2020; it is marked «(перевірити)».
//!
//! The table lists every employee of the document: full name, personnel number, position, the
//! salary before (`oldSalary`, from the terms on the day before `effectiveDate`), the new salary,
//! the rate if it changes and the date; the last column is for the signature of acknowledgement
//! (the employee is informed of the new terms of pay, ст. 103 КЗпП).

use crate::hr::print::common::data_value;
use engine::prelude::*;
use engine::typed::TypedRow;
use print::data::{self, Align, Col, Table};
use print::format;
use serde::Serialize;

use crate::hr::documents::salary_change::{
    SALARY_CHANGE, SalaryChangeHeader, SalaryChangeRow, T_ROWS,
};
use crate::hr::model::catalogs::employee::Employee;
use crate::hr::model::work_rate::WorkRate;
use crate::hr::print::common::{executor, hr_officer, position_on, unverified};
use crate::print::common::{
    date_quoted, expect_document, head_signature, org_block, rate_text, source,
};

pub const SALARY_CHANGE_ORDER: &str = "hr.salary_change_order";

const TEMPLATE: &str = include_str!("../../../../../templates/salary_change_order.typ");

/// «Наказ про зміну посадових окладів».
pub struct SalaryChangeOrder;

/// The data for the template of the salary change order.
#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
struct SalaryChangeOrderData {
    frame: Value,
    org: Value,
    number: String,
    date: String,
    subtitle: String,
    from: String,
    count: String,
    rows: Value,
    indexation: String,
    basis: String,
    comment: String,
    head: Value,
    signatures: [Value; 2],
}

impl PrintForm for SalaryChangeOrder {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(SALARY_CHANGE_ORDER, "Наказ про зміну посадових окладів")
            .document(SALARY_CHANGE)
            .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let doc = expect_document(input, "Наказ про зміну посадових окладів")?;
        let title = "Наказ про зміну посадових окладів";
        let org = ctx.organization(&doc.org, doc.date)?;
        // A draft prints too: the fields are read one by one.
        let (h, f) = (SalaryChangeHeader::F, SalaryChangeRow::F);
        let effective = doc.header.read_req(h.effective_date)?;
        let mut t = Table::new(vec![
            Col::fixed("№ з/п", 8, Align::Center),
            Col::text("Прізвище, ім'я, по батькові", 3),
            Col::fixed("Табель\u{ad}ний номер", 13, Align::Center),
            Col::text("Посада (професія)", 2),
            Col::fixed("Оклад був, грн", 20, Align::Right),
            Col::fixed("Оклад став, грн", 20, Align::Right),
            Col::fixed("Ставка", 12, Align::Center),
            Col::fixed("З дати", 17, Align::Center),
            Col::fixed("Ознайомлений (підпис)", 22, Align::Center),
        ])
        .size(75)
        .numbers();
        let mut n = 0;
        for r in doc.rows(T_ROWS) {
            let Some(id) = r.read(f.employee)? else {
                continue;
            };
            n += 1;
            let emp = Employee::load(ctx, &id.id())?;
            let old_rate = r.read(f.old_rate)?.map(WorkRate::value);
            let new_rate = r.read(f.new_rate)?.map(WorkRate::value);
            let rate = match (old_rate, new_rate) {
                (Some(a), Some(b)) if a != b => format!("{} → {}", rate_text(a), rate_text(b)),
                (_, Some(b)) => rate_text(b),
                (Some(a), None) => rate_text(a),
                (None, None) => String::new(),
            };
            t.row(vec![
                n.to_string(),
                emp.name.clone(),
                emp.code.clone(),
                position_on(ctx, &doc.org, &emp, effective)?,
                // saturate: print: a missing or unreadable value prints as a blank cell (the
                // document was checked when posted)
                format::amount(r.read(f.old_salary)?.unwrap_or_default()),
                // saturate: print: a missing or unreadable value prints as a blank cell (the
                // document was checked when posted)
                format::amount(r.read(f.new_salary)?.unwrap_or_default()),
                rate,
                format::date(effective),
                String::new(),
            ]);
        }
        t.fit_width(data::PORTRAIT_WIDTH_MM);
        let data = data_value(&SalaryChangeOrderData {
            frame: data::document_frame(ctx, doc, title),
            org: org_block(&org),
            number: doc.number.clone(),
            date: format::date(doc.date),
            subtitle: unverified("Довільна форма (ст. 9 Закону № 996-XIV, ДСТУ 4163:2020)"),
            from: date_quoted(effective),
            count: n.to_string(),
            rows: t.to_json(),
            indexation: (if doc.header.read(h.indexation_raise)?.is_some_and(|b| b) {
                "У місяці підвищення окладів індекс споживчих цін приймається за 100 відсотків (п. 5 Порядку проведення індексації грошових доходів населення, затвердженого постановою КМУ від 17.07.2003 № 1078)"
            } else {
                ""
            }).to_string(),
            // ст. 103 КЗпП: the day the employees were told of the change
            basis: match (doc.header.read(h.basis)?, doc.header.read(h.notice_date)?) {
                (Some(b), Some(n)) => format!(
                    "{b}; працівників повідомлено {} (ст. 103 КЗпП)",
                    format::date(n)
                ),
                (None, Some(n)) => {
                    format!("Працівників повідомлено {} (ст. 103 КЗпП)", format::date(n))
                }
                (Some(b), None) => b,
                (None, None) => String::new(),
            },
            comment: (doc.comment.trim()).to_string(),
            head: head_signature(&org),
            signatures: [
                executor(ctx, "Виконавець"),
                hr_officer(ctx, &doc.org, doc.date, "Працівник кадрової служби")?,
            ],
        });
        Ok(source(TEMPLATE, data, data::document_file_name(title, doc)))
    }
}
