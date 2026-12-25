//! `hr.allowance_order_print` — «Наказ про доплати й надбавки», document `hr.allowance_order`.
//!
//! No standard form: details of ст. 9 Закону № 996-XIV and ДСТУ 4163:2020; the layout carries
//! «(перевірити)» in its subtitle.

use engine::prelude::*;
use engine::typed::TypedRow;
use print::data::{self, Align, Col, Table};
use print::format;
use serde::Serialize;

use crate::hr::documents::allowance_order::{
    ALLOWANCE_ORDER, AllowanceLine, AllowanceOperation, AllowanceOrderHeader, T_ROWS,
};
use crate::hr::model::catalogs::employee::Employee;
use crate::hr::print::common::{
    FREE_FORM, data_value, executor, hr_officer, position_on, unverified,
};
use crate::print::common::{expect_document, head_signature, org_block, source};

pub const ALLOWANCE_ORDER_PRINT: &str = "hr.allowance_order_print";

const TEMPLATE: &str = include_str!("../../../../../templates/allowance_order.typ");

/// «Наказ про доплати й надбавки».
pub struct AllowanceOrderPrint;

/// The data of the template.
#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
struct AllowanceOrderData {
    frame: Value,
    org: Value,
    number: String,
    date: String,
    subtitle: String,
    rows: Value,
    basis: String,
    head: Value,
    signatures: [Value; 2],
}

impl PrintForm for AllowanceOrderPrint {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(ALLOWANCE_ORDER_PRINT, "Наказ про доплати й надбавки")
            .document(ALLOWANCE_ORDER)
            .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let title = "Наказ про доплати й надбавки";
        let doc = expect_document(input, title)?;
        let org = ctx.organization(&doc.org, doc.date)?;
        let mut t = Table::new(vec![
            Col::fixed("№ з/п", 8, Align::Center),
            Col::text("Прізвище, ім'я, по батькові", 3),
            Col::fixed("Табель\u{ad}ний номер", 13, Align::Center),
            Col::text("Посада (професія)", 2),
            Col::text("Операція", 2),
            Col::text("Вид доплати чи надбавки", 3),
            Col::text("Розмір", 2),
            Col::text("Строк", 2),
        ])
        .size(80)
        .numbers();
        let f = AllowanceLine::F;
        for (i, r) in doc.rows(T_ROWS).iter().enumerate() {
            let Some(id) = r.read(f.employee)?.map(|e| e.id()) else {
                continue;
            };
            let emp = Employee::load(ctx, &id)?;
            let operation = r.read(f.operation)?;
            let from = r.read(f.date_from)?;
            let kind = match r.read(f.accrual_kind)? {
                Some(k) => ctx.catalog_item(&k.0)?.name,
                None => String::new(),
            };
            let (size, term) = match operation {
                Some(AllowanceOperation::Stop) => (
                    String::new(),
                    from.map(|d| format!("з {}", format::date(d)))
                        // saturate: print: an absent or unreadable value prints as a blank cell of the form (the document was checked when posted)
                        .unwrap_or_default(),
                ),
                Some(AllowanceOperation::Assign) | None => {
                    // The terms of an incomplete month are of the row: the accrual follows them.
                    let incomplete = if r.read(f.full_month)? == Some(true) {
                        "за неповний місяць — повна сума"
                    } else {
                        "за неповний місяць — пропорційно відпрацьованому часу"
                    };
                    let size = match (r.read(f.percent)?, r.read(f.amount)?) {
                        (Some(p), _) => format!(
                            "{} % посадового окладу; {incomplete}",
                            format::decimal(p.value(), 0, 4)
                        ),
                        (None, Some(a)) => {
                            format!("{} грн на місяць; {incomplete}", format::amount(a))
                        }
                        (None, None) => String::new(),
                    };
                    let term = match (from, r.read(f.date_to)?) {
                        (Some(d), Some(to)) => {
                            format!("з {} по {}", format::date(d), format::date(to))
                        }
                        (Some(d), None) => format!("з {}", format::date(d)),
                        (None, _) => String::new(),
                    };
                    (size, term)
                }
            };
            t.row(vec![
                (i + 1).to_string(),
                emp.name.clone(),
                emp.code.clone(),
                position_on(ctx, &doc.org, &emp, doc.date)?,
                // saturate: print: an absent or unreadable value prints as a blank cell of the form (the document was checked when posted)
                operation.map_or("", AllowanceOperation::label).to_string(),
                kind,
                size,
                term,
            ]);
        }
        t.fit_width(data::PORTRAIT_WIDTH_MM);
        let data = data_value(&AllowanceOrderData {
            frame: data::document_frame(ctx, doc, title),
            org: org_block(&org),
            number: doc.number.clone(),
            date: format::date(doc.date),
            subtitle: unverified(FREE_FORM),
            rows: t.to_json(),
            basis: doc
                .header
                .read(AllowanceOrderHeader::F.basis)?
                // saturate: print: an absent or unreadable value prints as a blank cell of the form (the document was checked when posted)
                .unwrap_or_default(),
            head: head_signature(&org),
            signatures: [
                executor(ctx, "Виконавець"),
                hr_officer(ctx, &doc.org, doc.date, "Працівник кадрової служби")?,
            ],
        });
        Ok(source(TEMPLATE, data, data::document_file_name(title, doc)))
    }
}
