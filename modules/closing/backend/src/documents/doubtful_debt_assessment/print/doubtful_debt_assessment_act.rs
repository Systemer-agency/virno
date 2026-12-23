//! «Акт оцінки сумнівної дебіторської заборгованості», the default print form of the document
//! `closing.doubtful_debt_assessment`: the primary document on whose basis the reserve for doubtful
//! debts is accrued by the absolute-sum method (П(С)БО 10 «Дебіторська заборгованість», п. 8).
//!
//! Mandatory details of a primary document (ст. 9 Закону № 996-XIV): the title, number and date,
//! the organization, the basis (the order for the inventory of settlements), the content (every
//! debtor with the account, the contract, the debt on the date of the assessment, the doubtful
//! amount and the signs of doubtfulness, the totals and the doubtful total in words), and the
//! positions and names of the persons who drew it up (the commission) and approved it.

use engine::prelude::*;
use engine::typed::FieldSet;
use print::data::{self, Col, Frame, Table};
use print::{format, words};
use serde::Serialize;

use crate::documents::DOUBTFUL_ASSESSMENT;
use crate::documents::doubtful_debt_assessment::{AssessmentHeader, AssessmentTables};

/// Code of the form.
pub const ASSESSMENT_PRINT: &str = "closing.doubtful_debt_assessment_act";

const TEMPLATE: &str = include_str!("../../../../templates/doubtful_assessment.typ");

/// Title of the form.
const TITLE: &str = "Акт оцінки сумнівної дебіторської заборгованості";

pub struct DoubtfulAssessmentAct;

/// The data of the form (the keys of `doubtful_assessment.typ`).
#[derive(Serialize)]
pub struct AssessmentData {
    frame: Frame,
    title: &'static str,
    number: String,
    date: String,
    org: Party,
    /// «Дата оцінки», «Підстава», «Метод»: label and value.
    info: Vec<[String; 2]>,
    debts: Table,
    posted: bool,
    words: String,
    note: String,
    signatures: Vec<Value>,
}

/// Form data.
pub fn assessment_data(ctx: &PrintCtx<'_>, doc: &Document) -> Result<AssessmentData> {
    let org = ctx.organization(&doc.org, doc.date)?;
    let names = ctx.names();
    let h = AssessmentHeader::read_draft(&doc.header).strict()?;
    let mut t = Table::new(vec![
        Col::center("№"),
        Col::center("Рахунок"),
        Col::text("Дебітор", 3),
        Col::text("Договір", 2),
        Col::number("Заборгованість, грн"),
        Col::number("Сумнівна, грн"),
        Col::text("Ознаки сумнівності", 3),
    ])
    .size(80);
    let (mut balance, mut doubtful) = (Amount::ZERO, Amount::ZERO);
    for (i, row) in doc
        .table_draft(AssessmentTables::F.debts)
        .strict()?
        .into_iter()
        .enumerate()
    {
        // saturate: a row without its balance prints as 0
        let b = row.balance.unwrap_or(Amount::ZERO);
        // saturate: printing a row without its amount gives 0
        let a = row.amount.unwrap_or(Amount::ZERO);
        balance += b;
        doubtful += a;
        let name = |id: Option<Id>| names.opt(id.map(|i| i.to_string()).as_deref());
        t.row(vec![
            (i + 1).to_string(),
            row.account
                .map(|a| a.code().to_string())
                // saturate: a row without its account prints as an empty cell
                .unwrap_or_default(),
            name(row.counterparty.map(|c| c.id())),
            name(row.contract.map(|c| c.id())),
            format::amount(b),
            format::amount(a),
            // saturate: printing a row without its reason gives an empty cell
            row.reason.unwrap_or_default(),
        ]);
    }
    t.bold_row(vec![
        String::new(),
        String::new(),
        "Разом".to_string(),
        String::new(),
        format::amount(balance),
        format::amount(doubtful),
        String::new(),
    ]);
    t.fit_width(data::PORTRAIT_WIDTH_MM);
    // saturate: an act without its basis prints an empty line
    let basis = h.basis.unwrap_or_default();
    // saturate: the members of the commission come from the table of the act, and nothing is filled
    // in for them
    let commission = doc.table(AssessmentTables::F.commission)?;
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
    let mut info = vec![["Дата оцінки".to_string(), format::date(doc.date)]];
    if !basis.is_empty() {
        info.push(["Підстава".to_string(), basis]);
    }
    info.push([
        "Метод".to_string(),
        "абсолютна сума сумнівної заборгованості (НП(С)БО 10, п. 8)".to_string(),
    ]);
    Ok(AssessmentData {
        frame: Frame::document(ctx, doc, TITLE),
        title: TITLE,
        number: doc.number.clone(),
        date: format::date_long(doc.date),
        org,
        info,
        debts: t,
        posted: doc.status == DocStatus::Posted,
        words: words::words_uah(doubtful),
        // The reserve is charged by the closing of the period, not by this act: the act names no
        // entries it does not make.
        note: "Сума сумнівної заборгованості є підставою для нарахування резерву сумнівних боргів на дату балансу під час закриття періоду.".to_string(),
        signatures,
    })
}

impl PrintForm for DoubtfulAssessmentAct {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(ASSESSMENT_PRINT, TITLE)
            .document(DOUBTFUL_ASSESSMENT)
            .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let PrintInput::Document(doc) = input else {
            return Err(Error::internal(
                "акт оцінки друкується з документа «Оцінка сумнівної дебіторської заборгованості»",
            ));
        };
        data::source(
            TEMPLATE,
            &assessment_data(ctx, doc)?,
            data::document_file_name(TITLE, doc),
        )
    }
}
