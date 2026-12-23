//! «Графік погашення довгострокової заборгованості», the default print form of the document
//! `closing.loan_schedule`: the repayment schedule of a long-term loan by which its current part is
//! reclassified to 611 on the balance dates (Інструкція 291, субрахунок 611).
//!
//! Mandatory details (ст. 9 Закону № 996-XIV): the title, number and date, the organization, the
//! creditor, the contract and the account, the repayments by date with the total and the total in
//! words, the signatures of the persons who drew it up.

use engine::prelude::*;
use engine::typed::FieldSet;
use print::data::{self, Col, Frame, Signature, Table};
use print::{format, words};
use serde::Serialize;

use crate::documents::LOAN_SCHEDULE;
use crate::documents::loan_schedule::{ScheduleHeader, ScheduleTables};

/// Code of the form.
pub const LOAN_SCHEDULE_PRINT: &str = "closing.loan_schedule_print";

const TEMPLATE: &str = include_str!("../../../../templates/loan_schedule.typ");

/// Title of the form.
const TITLE: &str = "Графік погашення довгострокової заборгованості";

pub struct LoanSchedulePrint;

/// The data of the form (the keys of `loan_schedule.typ`).
#[derive(Serialize)]
pub struct ScheduleData {
    frame: Frame,
    title: &'static str,
    number: String,
    date: String,
    org: Party,
    /// «Кредитор», «Договір», «Рахунок»: label and value.
    info: [[String; 2]; 3],
    payments: Table,
    words: String,
    note: &'static str,
    signatures: [Signature; 2],
}

/// Form data.
pub fn schedule_data(ctx: &PrintCtx<'_>, doc: &Document) -> Result<ScheduleData> {
    let org = ctx.organization(&doc.org, doc.date)?;
    let names = ctx.names();
    let h = ScheduleHeader::read_draft(&doc.header).strict()?;
    let mut t = Table::new(vec![
        Col::center("№"),
        Col::center("Дата погашення"),
        Col::number("Сума погашення, грн"),
        Col::number("Залишок після погашення, грн"),
    ]);
    let mut payments: Vec<(Date, Amount)> = doc
        .table_draft(ScheduleTables::F.payments)
        .strict()?
        .into_iter()
        // saturate: a payment row without its amount prints as 0
        .filter_map(|r| Some((r.due_date?, r.amount.unwrap_or(Amount::ZERO))))
        .collect();
    payments.sort();
    let total: Amount = payments.iter().map(|(_, a)| *a).sum();
    let mut left = total;
    for (i, (d, a)) in payments.iter().enumerate() {
        left -= *a;
        t.row(vec![
            (i + 1).to_string(),
            format::date(*d),
            format::amount(*a),
            format::amount(left),
        ]);
    }
    t.bold_row(vec![
        String::new(),
        "Разом".to_string(),
        format::amount(total),
        String::new(),
    ]);
    t.fit_width(data::PORTRAIT_WIDTH_MM);
    // saturate: a schedule without its account prints an empty cell
    let account = h.account.map(|a| a.code().to_string()).unwrap_or_default();
    let account_text = match ctx.account(&account)? {
        Some(a) => format!("{} {}", a.code, a.name),
        None => account,
    };
    let name = |id: Option<Id>| names.opt(id.map(|i| i.to_string()).as_deref());
    Ok(ScheduleData {
        frame: Frame::document(ctx, doc, TITLE),
        title: TITLE,
        number: doc.number.clone(),
        date: format::date_long(doc.date),
        info: [
            ["Кредитор".to_string(), name(h.counterparty.map(|c| c.id()))],
            ["Договір".to_string(), name(h.contract.map(|c| c.id()))],
            ["Рахунок".to_string(), account_text],
        ],
        payments: t,
        words: words::words_uah(total),
        note: "На кожну квартальну дату балансу частина заборгованості, що погашається протягом 12 місяців після неї, переноситься на субрахунок 611 «Поточна заборгованість за довгостроковими зобов'язаннями в національній валюті».",
        signatures: [
            Signature::new("Склав", "Бухгалтер", &engine::kernel::SignatoryName::BLANK),
            Signature::new("Перевірив", "Головний бухгалтер", &org.accountant_name),
        ],
        org,
    })
}

impl PrintForm for LoanSchedulePrint {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(LOAN_SCHEDULE_PRINT, TITLE)
            .document(LOAN_SCHEDULE)
            .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let PrintInput::Document(doc) = input else {
            return Err(Error::internal(
                "графік друкується з документа «Графік погашення довгострокової заборгованості»",
            ));
        };
        data::source(
            TEMPLATE,
            &schedule_data(ctx, doc)?,
            data::document_file_name(TITLE, doc),
        )
    }
}
