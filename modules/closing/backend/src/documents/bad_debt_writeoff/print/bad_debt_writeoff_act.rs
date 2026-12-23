//! «Акт списання безнадійної дебіторської заборгованості», the default print form of the document
//! `closing.bad_debt_writeoff`: the primary document on whose basis a bad debt is written off at
//! the expense of the reserve for doubtful debts or to the expenses (НП(С)БО 10 п. 11).
//!
//! Mandatory details of a primary document (ст. 9 Закону № 996-XIV): the title, number and date,
//! the organization, the basis, the content (every debtor with the account, the contract, the debt
//! on the date of the act, the amount written off, its source and the criterion of a bad debt of
//! пп. 14.1.11 ПКУ with the document that confirms it, the total and the total in words) and the
//! positions and names of the persons who drew it up (the commission) and approved it.

use engine::prelude::*;
use engine::typed::FieldSet;
use print::correspondence::Correspondence;
use print::data::{self, Col, Frame, Table};
use print::{format, words};
use serde::Serialize;

use crate::documents::bad_debt_writeoff::{
    BAD_DEBT_WRITEOFF, WriteoffHeader, WriteoffSource, WriteoffTables,
};

/// Code of the form.
pub const WRITEOFF_PRINT: &str = "closing.bad_debt_writeoff_act";

/// The layout of the act of the assessment: the same blocks (the info, the table, the total in
/// words, the note, the signatures).
const TEMPLATE: &str = include_str!("../../../../templates/doubtful_assessment.typ");

/// Title of the form.
const TITLE: &str = "Акт списання безнадійної дебіторської заборгованості";

pub struct BadDebtWriteoffAct;

/// The data of the form (the keys of `doubtful_assessment.typ`).
#[derive(Serialize)]
pub struct WriteoffData {
    frame: Frame,
    title: &'static str,
    number: String,
    date: String,
    org: Party,
    /// «Дата списання», «Підстава»: label and value.
    info: Vec<[String; 2]>,
    debts: Table,
    posted: bool,
    words: String,
    note: String,
    signatures: Vec<Value>,
}

/// Form data.
pub fn writeoff_data(ctx: &PrintCtx<'_>, doc: &Document) -> Result<WriteoffData> {
    let org = ctx.organization(&doc.org, doc.date)?;
    let names = ctx.names();
    let h = WriteoffHeader::read_draft(&doc.header).strict()?;
    let mut t = Table::new(vec![
        Col::center("№"),
        Col::center("Рахунок"),
        Col::text("Дебітор", 3),
        Col::text("Договір", 2),
        Col::number("Заборгованість, грн"),
        Col::number("Списано, грн"),
        Col::text("Джерело", 2),
        Col::text("Ознака пп. 14.1.11 ПКУ; підтвердження", 3),
    ])
    .size(80);
    let (mut balance, mut total) = (Amount::ZERO, Amount::ZERO);
    for (i, row) in doc
        .table_draft(WriteoffTables::F.debts)
        .strict()?
        .into_iter()
        .enumerate()
    {
        let b = or_zero(row.debt_balance);
        let a = or_zero(row.amount);
        balance += b;
        total += a;
        let name = |id: Option<Id>| names.opt(id.map(|i| i.to_string()).as_deref());
        let source = match row.writeoff_source {
            Some(WriteoffSource::Reserve) => "резерв".to_string(),
            Some(WriteoffSource::Expense) => "витрати".to_string(),
            None => String::new(),
        };
        let mut sign: Vec<String> = Vec::new();
        if let Some(s) = row.bad_debt_sign {
            sign.push(s.label().to_string());
        }
        if let Some(e) = row.evidence.filter(|e| !e.is_empty()) {
            sign.push(e);
        }
        let account = match &row.account {
            Some(a) => a.code().to_string(),
            None => String::new(),
        };
        t.row(vec![
            (i + 1).to_string(),
            account,
            name(row.counterparty.map(|c| c.id())),
            name(row.contract.map(|c| c.id())),
            format::amount(b),
            format::amount(a),
            source.to_string(),
            sign.join("; "),
        ]);
    }
    t.bold_row(vec![
        String::new(),
        String::new(),
        "Разом".to_string(),
        String::new(),
        format::amount(balance),
        format::amount(total),
        String::new(),
        String::new(),
    ]);
    t.fit_width(data::PORTRAIT_WIDTH_MM);
    let commission = doc.table(WriteoffTables::F.commission)?;
    let members = print::commission::members_of(ctx, &commission, doc.date)?;
    let mut signatures = print::commission::signatures(&members);
    signatures.push(data::signature(
        "Затверджую",
        "Керівник",
        &org.director_name,
    ));
    signatures.push(data::signature(
        "Головний бухгалтер",
        "",
        &org.accountant_name,
    ));
    let mut info = vec![["Дата списання".to_string(), format::date(doc.date)]];
    if let Some(basis) = h.basis.filter(|b| !b.is_empty()) {
        info.push(["Підстава".to_string(), basis]);
    }
    Ok(WriteoffData {
        frame: Frame::document(ctx, doc, TITLE),
        title: TITLE,
        number: doc.number.clone(),
        date: format::date_long(doc.date),
        org,
        info,
        debts: t,
        posted: doc.status == DocStatus::Posted,
        words: words::words_uah(total),
        note: written_off_note(&Correspondence::document(ctx, doc)?),
        signatures,
    })
}

/// An amount of a draft row; zero if blank.
fn or_zero(a: Option<Amount>) -> Amount {
    // saturate: a blank amount of a draft row prints as zero, as the act of the assessment does
    a.unwrap_or(Amount::ZERO)
}

impl PrintForm for BadDebtWriteoffAct {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(WRITEOFF_PRINT, TITLE)
            .document(BAD_DEBT_WRITEOFF)
            .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let PrintInput::Document(doc) = input else {
            return Err(Error::internal(
                "акт списання друкується з документа «Списання безнадійної дебіторської заборгованості»",
            ));
        };
        data::source(
            TEMPLATE,
            &writeoff_data(ctx, doc)?,
            data::document_file_name(TITLE, doc),
        )
    }
}

/// The note of the act: the write-off entries (with the accounts from the entries of the document:
/// Дт 38 for the part covered by the reserve, Дт 944 for the rest), the norm and the tax criterion.
fn written_off_note(entries: &Correspondence) -> String {
    let how = if entries.is_empty() {
        "Безнадійну заборгованість списують з балансу за рахунок резерву сумнівних боргів або на інші операційні витрати".to_string()
    } else {
        format!(
            "Безнадійну заборгованість списано з балансу: {}",
            entries.text()
        )
    };
    format!(
        "{how} — НП(С)БО 10, п. 11. Ознака пп. 14.1.11 ПКУ визначає різниці податку на прибуток (пп. 139.2.1, 139.2.2 ПКУ)."
    )
}
