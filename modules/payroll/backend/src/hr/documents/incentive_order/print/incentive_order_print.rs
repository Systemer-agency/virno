//! `hr.incentive_order_print` — «Наказ про заохочення», document `hr.incentive_order`.
//!
//! There is no standard form, so the order has the mandatory details of ст. 9 Закону № 996-XIV and
//! follows ДСТУ 4163:2020; the layout carries «(перевірити)» in its subtitle.

use crate::hr::print::common::data_value;
use engine::prelude::*;
use engine::typed::TypedRow;
use print::data::{self, Align, Col, Table};
use print::format;
use serde::Serialize;

use crate::hr::documents::incentive_order::{
    INCENTIVE_ORDER, IncentiveLine, T_ROWS as INCENTIVE_ROWS, row_kind_label,
};
use crate::hr::model::catalogs::employee::Employee;
use crate::hr::print::common::{FREE_FORM, executor, hr_officer, position_on, unverified};
use crate::print::common::{expect_document, head_signature, org_block, source};

pub const INCENTIVE_ORDER_PRINT: &str = "hr.incentive_order_print";

const INCENTIVE_TEMPLATE: &str = include_str!("../../../../../templates/incentive_order.typ");

/// «Наказ про заохочення».
pub struct IncentiveOrderPrint;

/// The data for the incentive order template.
#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
struct IncentiveOrderData {
    frame: Value,
    org: Value,
    number: String,
    date: String,
    subtitle: String,
    rows: Value,
    union: String,
    pay: String,
    book: String,
    basis: String,
    head: Value,
    signatures: [Value; 2],
}

impl PrintForm for IncentiveOrderPrint {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(INCENTIVE_ORDER_PRINT, "Наказ про заохочення")
            .document(INCENTIVE_ORDER)
            .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let title = "Наказ про заохочення";
        let doc = expect_document(input, title)?;
        let org = ctx.organization(&doc.org, doc.date)?;
        let mut t = Table::new(vec![
            Col::fixed("№ з/п", 8, Align::Center),
            Col::text("Прізвище, ім'я, по батькові", 3),
            Col::fixed("Табель\u{ad}ний номер", 13, Align::Center),
            Col::text("Посада (професія)", 2),
            Col::text("Вид заохочення", 2),
            Col::text("За що", 3),
            Col::fixed("Сума, грн", 20, Align::Right),
        ])
        .size(80)
        .numbers();
        let mut total = Amount::ZERO;
        let mut n = 0;
        let f = IncentiveLine::F;
        for r in doc.rows(INCENTIVE_ROWS) {
            let Some(id) = r.read(f.employee)?.map(|e| e.id()) else {
                continue;
            };
            n += 1;
            let emp = Employee::load(ctx, &id)?;
            let amount = r.read(f.amount)?.filter(|a| a.is_positive());
            // saturate: print: a missing or unreadable value prints as a blank cell (the document
            // was checked when posted)
            total += amount.unwrap_or(Amount::ZERO);
            t.row(vec![
                n.to_string(),
                emp.name.clone(),
                emp.code.clone(),
                position_on(ctx, &doc.org, &emp, doc.date)?,
                row_kind_label(r)?.to_string(),
                r.read_or_default(f.reason)?,
                // saturate: print: a missing or unreadable value prints as a blank cell (the document
                // was checked when posted)
                amount.map(format::amount).unwrap_or_default(),
            ]);
        }
        if total.is_positive() {
            t.bold_row(vec![
                String::new(),
                "Разом".into(),
                String::new(),
                String::new(),
                String::new(),
                String::new(),
                format::amount(total),
            ]);
        }
        t.fit_width(data::PORTRAIT_WIDTH_MM);
        let data = data_value(&IncentiveOrderData {
            frame: data::document_frame(ctx, doc, title),
            org: org_block(&org),
            number: doc.number.clone(),
            date: format::date(doc.date),
            subtitle: unverified(FREE_FORM),
            rows: t.to_json(),
            union: doc
                .header
                .read(crate::hr::documents::incentive_order::IncentiveOrderHeader::F.union_agreement)?
                // saturate: print: a missing or unreadable value prints as a blank cell (the document
                // was checked when posted)
                .unwrap_or_default(),
            pay: (if total.is_positive() {
                "Премії нарахувати у відомості заробітної плати за місяць, указаний у наказі; витрати — на рахунок витрат працівника."
            } else {
                ""
            }).to_string(),
            book: "На вимогу працівника заохочення вноситься до трудової книжки (ст. 144, ч. 3 ст. 48 КЗпП).".to_string(),
            basis: (doc.comment.trim()).to_string(),
            head: head_signature(&org),
            signatures: [
                executor(ctx, "Виконавець"),
                hr_officer(ctx, &doc.org, doc.date, "Працівник кадрової служби")?,
            ],
        });
        Ok(source(
            INCENTIVE_TEMPLATE,
            data,
            data::document_file_name(title, doc),
        ))
    }
}
