//! «Накладна-вимога на відпуск (внутрішнє переміщення) матеріалів» is the default form of
//! `production.material_issue`. It follows the structure of the former standard form М-11 that
//! accountants are used to (наказ Мінстату № 193 lost force on 22.10.2021, наказ Держстату від
//! 22.10.2021 № 266; the form is free, with the mandatory details of Art. 9 of Law 996-XIV):
//! number, date, the operation code, the sender (warehouse), the receiver (division), the
//! corresponding account with its analytics, the materials with item numbers, units, requested and
//! issued quantities, price and amount without VAT, and the cost article. The signatures
//! «Затребував», «Дозволив», «Відпустив», «Одержав» come from the requisition's employee records:
//! the position on its date and the name of the person card (ст. 9 ч. 2 Закону № 996-XIV). The
//! price and the amount are the cost the costing wrote (an estimate for a draft); until the month
//! is closed the form notes that the closing refines the valuation.

use engine::prelude::*;
use engine::typed::FieldSet;
use print::correspondence::{self, Correspondence};
use print::data::{self, Col, Frame, Signature, Table};
use print::{format, words};
use serde::Serialize;

use crate::documents::MATERIAL_ISSUE;
use crate::documents::material_issue::{IssueAccount, MaterialIssueHeader, MaterialIssueTables};
use crate::print::common::{document, item_text, name, person_sign};

pub const MATERIAL_REQUISITION: &str = "production.material_requisition";
const TITLE: &str = "Накладна-вимога на відпуск (внутрішнє переміщення) матеріалів";
const TEMPLATE: &str = include_str!("../../../../templates/material_requisition.typ");

/// The data of the form (`templates/material_requisition.typ`).
#[derive(Serialize)]
struct RequisitionData<'a> {
    frame: Frame,
    title: &'a str,
    number: &'a str,
    date: String,
    org: Party,
    info: Vec<(&'a str, String)>,
    lines: Table,
    count: usize,
    totals: [(&'a str, String); 1],
    words: String,
    note: String,
    signatures: [Signature; 4],
}

pub struct MaterialRequisition;

impl PrintForm for MaterialRequisition {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(MATERIAL_REQUISITION, TITLE)
            .document(MATERIAL_ISSUE)
            .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let doc = document(input, TITLE)?;
        let org = ctx.organization(&doc.org, doc.date)?;
        let h = MaterialIssueHeader::read_draft(&doc.header).strict()?;
        let rows = doc.table_draft(MaterialIssueTables::F.materials).strict()?;
        let account = h
            .expense
            .as_ref()
            .and_then(|a| IssueAccount::parse(a.account.code()));
        let header_product = h.product;
        let mut table = Table::new(vec![
            Col::center("№"),
            Col::text("Найменування матеріальних цінностей", 2),
            Col::center("Номенкл. номер"),
            Col::center("Од. вим."),
            Col::number("Затребувано"),
            Col::number("Відпущено"),
            Col::number("Ціна, грн"),
            Col::number("Сума без ПДВ, грн"),
            Col::text("Стаття витрат / продукт", 1),
        ])
        .numbers();
        let mut total = Amount::ZERO;
        for (i, row) in rows.iter().enumerate() {
            let it = item_text(ctx, row.item)?;
            // saturate: a blank field of a draft prints as zero, as the form shows it
            let qty = row.qty.unwrap_or(Qty::ZERO);
            // saturate: a blank requested quantity prints the issued one
            let requested = row.requested_qty.unwrap_or(qty);
            // The cost column of the type: a posted document is read with the cost of its entries
            // in the rows, a draft with the estimate of its fill.
            // saturate: a blank field of a draft prints as zero, as the form shows it
            let amount = row.amount_estimate.unwrap_or(Amount::ZERO);
            total += amount;
            // saturate: a zero quantity prints no price
            let price = amount.unit_price(qty).unwrap_or(Price::ZERO);
            let product = row.product.or(header_product);
            let mut analytics = name(ctx, row.expense_item)?;
            if account != Some(IssueAccount::Overhead)
                && let Some(p) = product
            {
                analytics = format!("{analytics}; {}", ctx.repr(&p.to_string())?);
            }
            table.row(vec![
                (i + 1).to_string(),
                it.name,
                it.code,
                it.unit,
                format::qty(requested),
                format::qty(qty),
                format::price(price),
                format::amount(amount),
                analytics,
            ]);
        }
        table.fit_width(data::PORTRAIT_WIDTH_MM);
        let division = name(ctx, h.division)?;
        let note = if month_closed(ctx, &doc.org, doc.date)? {
            String::new()
        } else {
            "Оцінка за собівартістю на дату документа; фактична собівартість уточнюється під час закриття місяця".to_string()
        };
        let operation = match account {
            Some(IssueAccount::Overhead) => "відпуск на загальновиробничі потреби",
            Some(IssueAccount::Defects) => "відпуск на виправлення браку",
            Some(IssueAccount::Production) | None => "відпуск у виробництво",
        };
        let account_text =
            corresponding_account(ctx, doc, h.expense.as_ref().map(|a| a.account.code()))?;
        let data = RequisitionData {
            frame: Frame::document(ctx, doc, TITLE),
            title: TITLE,
            number: &doc.number,
            date: format::date_long(doc.date),
            info: vec![
                ("Вид операції", operation.to_string()),
                ("Відправник (склад)", name(ctx, h.warehouse)?),
                ("Одержувач (структурний підрозділ)", division),
                ("Кореспондуючий рахунок", account_text),
                ("Продукт", name(ctx, header_product)?),
                (
                    "Виробниче замовлення",
                    match h.order {
                        // saturate: a document without a title (deleted) shows blank
                        Some(o) => ctx.document_title(&o.id())?.unwrap_or_default(),
                        None => String::new(),
                    },
                ),
                ("Підстава", doc.comment.clone()),
            ],
            org,
            lines: table,
            count: rows.len(),
            totals: [("Усього", format::amount(total))],
            words: words::words_uah(total),
            note,
            signatures: [
                // The requisition's employee records: the position on its date and «Власне ім'я
                // ПРІЗВИЩЕ» of the person card; blank lines if none is named.
                person_sign(ctx, "Затребував", "", h.requested_by, doc.date)?,
                person_sign(ctx, "Дозволив", "", h.approved_by, doc.date)?,
                person_sign(ctx, "Відпустив", "Комірник", h.issued_by, doc.date)?,
                person_sign(ctx, "Одержав", "", h.received_by, doc.date)?,
            ],
        };
        data::source(
            TEMPLATE,
            &data,
            data::document_file_name("Накладна-вимога", doc),
        )
    }
}

/// The «Кореспондуючий рахунок» of the requisition: the accounts that the document's entries debit
/// (Закон № 996-XIV ст. 9 ч. 2: the account the costs are put to). Under the policy «Класи 8 і 9»
/// that is 801, which the closing of the month writes off to the document's expense account: «801
/// «Витрати сировини й матеріалів» → 23 «Виробництво»» (the expense account of the document stays).
/// A draft has no entries before its costing, so it shows the expense account of the document.
fn corresponding_account(
    ctx: &PrintCtx<'_>,
    doc: &Document,
    expense: Option<&str>,
) -> Result<String> {
    let expense = match expense {
        Some(code) => Some(correspondence::account(ctx, code)?),
        None => None,
    };
    let debits: Vec<String> = Correspondence::document(ctx, doc)?
        .debits()
        .iter()
        .map(|a| match &expense {
            Some(e) if e.code() != a.code() => format!("{} → {}", a.text(), e.text()),
            _ => a.text(),
        })
        .collect();
    Ok(if debits.is_empty() {
        // saturate: a draft without the expense account prints blank, to fill in by hand
        expense.map(|e| e.text()).unwrap_or_default()
    } else {
        debits.join("; ")
    })
}

/// Whether the month of a date is closed (locked): the amounts at cost are final.
fn month_closed(ctx: &PrintCtx<'_>, org: &Id, date: Date) -> Result<bool> {
    Ok(ctx
        .lock_date(org)?
        .is_some_and(|l| l >= Period::of(date).last_day()))
}
