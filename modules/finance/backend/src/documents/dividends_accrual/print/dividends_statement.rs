//! «Розрахунок нарахування дивідендів» (`finance.dividends_statement`) is the default print form of
//! «Нарахування дивідендів» (`finance.dividends_accrual`): the decision of the participants and the
//! statement by participant.
//!
//! Mandatory details of a primary document (ст. 9 Закону № 996-XIV): the title, number and date,
//! the organization, the content of the operation (the decision of the participants, the period of
//! the profit, the grounds of the rates), its measures (the dividends, the share, the ПДФО and the
//! military levy withheld at the accrual, the amount to pay, the total in words), the accounting
//! entries, and the positions and names of the persons responsible for the operation (the head and
//! the chief accountant).

use engine::core_catalogs::CounterpartyData;
use engine::prelude::*;
use engine::typed::FieldSet;
use print::correspondence::Correspondence;
use print::data::{self, Col, Table};
use print::{format, words};
use serde::Serialize;

use crate::documents::dividends_accrual::{
    DividendsAccrual, DividendsHeader, DividendsTables, DividendsTotals,
};

/// Code of the form.
pub const DIVIDENDS_PRINT: &str = "finance.dividends_statement";

const TEMPLATE: &str = include_str!("../../../../templates/dividends_accrual.typ");

/// Title of the form.
const TITLE: &str = "Розрахунок нарахування дивідендів";

pub struct DividendsStatement;

/// The data of the template `dividends_accrual.typ`.
#[derive(Serialize)]
struct StatementData<'a> {
    frame: Value,
    title: &'a str,
    number: &'a str,
    date: String,
    org: &'a Party,
    info: Vec<(&'a str, String)>,
    rows: Value,
    entries: Vec<String>,
    words: String,
    note: &'a str,
    signatures: [Value; 2],
}

/// Form data.
pub fn statement_data(ctx: &PrintCtx<'_>, doc: &Document) -> Result<Value> {
    let org = ctx.organization(&doc.org, doc.date)?;
    let names = ctx.names();
    let h = DividendsHeader::read_draft(&doc.header).strict()?;
    // saturate: a blank text field of a draft prints blank, to be filled in by hand
    let mut info = vec![("Рішення учасників", h.decision.unwrap_or_default())];
    if let Some(period) = h.profit_period {
        info.push(("Прибуток року", format!("{period} рік")));
    }
    if let Some(object) = h.profit_object {
        info.push((
            "Об'єкт оподаткування року прибутку (рядок 04 декларації)",
            format::amount(object),
        ));
    }
    if let Some(outside) = h.profit_paid_outside.filter(|a| a.is_positive()) {
        info.push((
            "Виплачено з прибутку року поза програмою",
            format::amount(outside),
        ));
    }
    if let Some(before) = h.profit_before_transition {
        info.push((
            "З них — з прибутку частини року на загальних умовах",
            format::amount(before),
        ));
    }
    if let Some(d) = h.distributed.filter(|a| a.is_positive()) {
        info.push(("Сума до розподілу", format::amount(d)));
    }
    info.push((
        "Податки учасників — фізичних осіб",
        format!(
            "утримуються під час нарахування (пп. 170.5.4 ПКУ); {}",
            // saturate: a blank text field of a draft prints blank, to be filled in by hand
            h.exemption_reason.unwrap_or_default()
        ),
    ));
    let mut t = Table::new(vec![
        Col::center("№"),
        Col::text("Учасник", 4),
        // form-text: the column holds a participant's code: the РНОКПП of a person or the ЄДРПОУ of
        // a company
        Col::text("РНОКПП / ЄДРПОУ", 2),
        Col::number("Частка, %"),
        Col::number("Дивіденди"),
        Col::number("ПДФО"),
        Col::number("Військовий збір"),
        Col::number("До виплати"),
    ]);
    let read = ctx.read();
    // saturate: a blank field of a draft prints as zero, as the form shows it
    let money = |a: Option<Amount>| format::amount(a.unwrap_or_default());
    let rows = doc.table_draft(DividendsTables::F.participants).strict()?;
    for (i, r) in rows.iter().enumerate() {
        let (cp, code) = match r.counterparty {
            Some(c) => (
                c.id().to_string(),
                match read.catalog_item_opt(&c.id())? {
                    Some(item) => item
                        .data_draft::<CounterpartyData>()
                        .strict()?
                        .edrpou
                        // saturate: a blank text field of a draft prints blank, to be filled in by hand
                        .unwrap_or_default(),
                    None => String::new(),
                },
            ),
            None => (String::new(), String::new()),
        };
        let share = r
            .share
            .map(|s| format::decimal(s.value(), 0, 4))
            // saturate: a blank field of a draft prints as zero, as the form shows it
            .unwrap_or_default();
        t.row(vec![
            (i + 1).to_string(),
            names.get(&cp),
            code,
            share,
            money(r.amount),
            money(r.pdfo),
            money(r.military_levy),
            money(r.net),
        ]);
    }
    let totals = DividendsTotals::read_draft(&doc.totals).strict()?;
    t.bold_row(vec![
        String::new(),
        "Разом".into(),
        String::new(),
        String::new(),
        money(totals.amount),
        money(totals.pdfo),
        money(totals.military_levy),
        money(totals.net),
    ]);
    t.fit_width(data::PORTRAIT_WIDTH_MM);
    let entries = Correspondence::document(ctx, doc)?.lines();
    let data = StatementData {
        frame: data::document_frame(ctx, doc, TITLE),
        title: TITLE,
        number: &doc.number,
        date: format::date_long(doc.date),
        org: &org,
        info,
        rows: t.to_json(),
        entries,
        // saturate: a blank field of a draft prints as zero, as the form shows it
        words: words::words_uah(totals.amount.unwrap_or_default()),
        note: "Дивіденди виплачуються за вирахуванням утриманих податків. Податок на виведений капітал резидента Дія Сіті на особливих умовах нараховується датою виплати дивідендів (пп. 135.2.1.1, 137.10.4.1 ПКУ).",
        signatures: [
            data::signature("Керівник", "Директор", &org.director_name),
            data::signature(
                "Головний бухгалтер",
                "Головний бухгалтер",
                &org.accountant_name,
            ),
        ],
    };
    Ok(serde_json::to_value(&data)?)
}

impl PrintForm for DividendsStatement {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(DIVIDENDS_PRINT, TITLE)
            .document(<DividendsAccrual as engine::typed::Kind>::CODE)
            .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let PrintInput::Document(doc) = input else {
            return Err(Error::internal(
                "розрахунок друкується з документа «Нарахування дивідендів»",
            ));
        };
        Ok(PrintSource::new(
            TEMPLATE,
            statement_data(ctx, doc)?,
            data::document_file_name(TITLE, doc),
        ))
    }
}
