//! «Звіт допоміжного виробництва» про надані послуги is the default form of
//! `production.aux_service_report`. No standard form exists, so it is a free-form one with the
//! mandatory details of ст. 9 ч. 2 Закону № 996-XIV: the name of the document, the date, the name
//! of the enterprise, the content and volume of the operation with its unit (the service, its
//! consumers, the quantities at the planned price), and the positions, names and signatures of the
//! persons responsible for the operation and for its record. These are «Здав», the head of the
//! auxiliary division; «Прийняли», the heads of the consumers or a responsible person (from the
//! employee records of the document: the position on its date and the name on the person card); and
//! «Перевірив», the accountant.

use engine::assets::FixedAsset;
use engine::kinds::{Division, ExpenseItem, Item};
use engine::prelude::*;
use engine::typed::FieldSet;
use engine::typed::{Kind, Ref};
use print::data::{self, Col, Frame, Signature, Table};
use print::{format, words};
use serde::Serialize;

use crate::documents::AUX_SERVICE_REPORT;
use crate::documents::aux_service_report::{AuxServiceHeader, AuxServiceTables};
use crate::model::plan::planned;
use crate::print::common::{cell, document, item_text, name, person_sign};

/// The code of the form (names-for-owner, row 35: not `…_form`, which nearly coincides with the
/// report `production.aux_services_report`).
pub const AUX_SERVICE_REPORT_PRINT: &str = "production.aux_service_report_print";
const TITLE: &str = "Звіт допоміжного виробництва";
const SUBTITLE: &str = "про надані послуги (виконані роботи)";
const TEMPLATE: &str = include_str!("../../../../templates/aux_service_report.typ");

/// The data of the form (`templates/aux_service_report.typ`).
#[derive(Serialize)]
struct AuxReportData<'a> {
    frame: Frame,
    title: &'a str,
    subtitle: &'a str,
    number: &'a str,
    date: String,
    org: Party,
    info: Vec<(&'a str, String)>,
    lines: Table,
    totals: [(&'a str, String); 2],
    words: String,
    note: &'a str,
    handed: Vec<Signature>,
    accepted: Vec<Signature>,
    checked: Vec<Signature>,
}

pub struct AuxServiceReportPrint;

impl PrintForm for AuxServiceReportPrint {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(AUX_SERVICE_REPORT_PRINT, TITLE)
            .document(AUX_SERVICE_REPORT)
            .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let doc = document(input, TITLE)?;
        let org = ctx.organization(&doc.org, doc.date)?;
        let h = AuxServiceHeader::read_draft(&doc.header).strict()?;
        let rows = doc.table_draft(AuxServiceTables::F.consumers).strict()?;
        let service = item_text(ctx, h.service)?;
        let price = match h.service {
            Some(s) => planned(ctx, &doc.org, s, doc.date)?.map(|p| p.unit_cost()),
            None => None,
        };
        let mut table = Table::new(vec![
            Col::center("№"),
            Col::text(
                "Споживач: підрозділ, продукт / об'єкт капітальних інвестицій / стаття витрат",
                3,
            ),
            Col::center("Рахунок"),
            Col::center("Од. вим."),
            Col::number("Кількість"),
            Col::number("Планова ціна, грн"),
            Col::number("Сума, грн"),
        ])
        .numbers();
        let mut total = Amount::ZERO;
        let mut qty_total = Qty::ZERO;
        for (i, row) in rows.iter().enumerate() {
            if let Some(q) = row.qty {
                qty_total += q;
            }
            if let Some(a) = row.planned_amount {
                total += a;
            }
            // The consumer's analytics in column order: the division, the product, the object of
            // capital investments, the expense item.
            let values = row.expense.as_ref().map(|a| &a.analytics);
            let value = |kind: &str| values.and_then(|v| v.get(kind));
            let consumer: Vec<String> = [
                name(ctx, value(Division::CODE).map(Ref::<Division>::new))?,
                name(ctx, value(Item::CODE).map(Ref::<Item>::new))?,
                name(ctx, value(FixedAsset::CODE).map(Ref::<FixedAsset>::new))?,
                name(ctx, value(ExpenseItem::CODE).map(Ref::<ExpenseItem>::new))?,
            ]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect();
            table.row(vec![
                (i + 1).to_string(),
                consumer.join("; "),
                cell(row.expense.as_ref(), |a| a.account.code().to_string()),
                service.unit.clone(),
                cell(row.qty, format::qty),
                cell(price, format::price),
                cell(row.planned_amount, format::amount),
            ]);
        }
        table.bold_row(vec![
            String::new(),
            "Разом".into(),
            String::new(),
            String::new(),
            format::qty(qty_total),
            String::new(),
            format::amount(total),
        ]);
        table.fit_width(data::PORTRAIT_WIDTH_MM);
        // «Прийняли»: one signature per person in the table; if there are none, one empty line to
        // sign by hand.
        let acceptors = doc.table_draft(AuxServiceTables::F.accepted_by).strict()?;
        let mut accepted = Vec::with_capacity(acceptors.len().max(1));
        for a in &acceptors {
            accepted.push(person_sign(ctx, "", "", a.employee, doc.date)?);
        }
        if accepted.is_empty() {
            accepted.push(person_sign(ctx, "", "", None, doc.date)?);
        }
        let data = AuxReportData {
            frame: Frame::document(ctx, doc, TITLE),
            title: TITLE,
            subtitle: SUBTITLE,
            number: &doc.number,
            date: format::date_long(doc.date),
            info: vec![
                ("Допоміжний підрозділ", name(ctx, h.aux_division)?),
                (
                    "Послуга (робота)",
                    if service.unit.is_empty() {
                        service.name.clone()
                    } else {
                        format!("{}, одиниця виміру — {}", service.name, service.unit)
                    },
                ),
                ("Період надання", format::period(Period::of(doc.date))),
            ],
            org,
            lines: table,
            totals: [
                (
                    "Усього кількість",
                    format!("{} {}", format::qty(qty_total), service.unit),
                ),
                ("Усього сума", format::amount(total)),
            ],
            words: words::words_uah(total),
            note: "Послуги оцінено за плановою собівартістю; фактичну собівартість послуг допоміжного виробництва споживачам доводить закриття місяця (Інструкція № 291, рахунок 23).",
            handed: vec![person_sign(ctx, "", "", h.handed_by, doc.date)?],
            accepted,
            checked: vec![Signature::new(
                "",
                "Бухгалтер",
                &engine::kernel::SignatoryName::BLANK,
            )],
        };
        data::source(TEMPLATE, &data, data::document_file_name(TITLE, doc))
    }
}
