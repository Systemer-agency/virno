//! «Графік платежів за договором» (`finance.schedule_print`) is the default print form of the
//! document «Графік платежів» (`finance.schedule`), with the mandatory details of ст. 9 Закону
//! № 996-XIV: the title, number and date, the organization, the contract with its rate and term,
//! the payments (principal, interest, total, the principal left), the totals and the principal in
//! words, the accountants who drew up and checked it, and their signatures.

use engine::prelude::*;
use engine::typed::{Currencies, FieldSet};
use kernel::{CurAmount, Currency};
use print::data::{self, Col, Table};
use print::{format, words};
use serde::Serialize;

use crate::documents::finance_schedule::{SCHEDULE_DOC, ScheduleHeader, ScheduleTables};
use crate::model::contract;
use crate::print::common::{contract_info, num, signatures};

/// Code of the form.
pub const SCHEDULE_PRINT: &str = "finance.schedule_print";

const SCHEDULE_TEMPLATE: &str = include_str!("../../../../templates/finance_schedule.typ");

/// The data of the template `finance_schedule.typ`.
#[derive(Serialize)]
struct ScheduleData<'a> {
    frame: Value,
    title: &'a str,
    number: &'a str,
    date: String,
    org: &'a Party,
    info: Vec<(String, String)>,
    rows: Value,
    totals: [[String; 2]; 3],
    words: String,
    note: &'a str,
    signatures: Value,
}

pub struct SchedulePrint;

impl PrintForm for SchedulePrint {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(SCHEDULE_PRINT, "Графік платежів за договором")
            .document(SCHEDULE_DOC)
            .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let PrintInput::Document(doc) = input else {
            return Err(Error::internal(
                "графік друкується з документа «Графік платежів»",
            ));
        };
        let title = "Графік платежів за договором";
        let org = ctx.organization(&doc.org, doc.date)?;
        let read = ctx.read();
        let currencies = Currencies::of(&read);
        let h = ScheduleHeader::read_draft_in(&doc.header, &currencies).strict()?;
        let c = match h.contract {
            Some(r) => contract::load(&read, &r.id())?,
            None => None,
        };
        // saturate: a draft without a contract prints in hryvnias
        let currency = c.as_ref().map_or(Currency::UAH, |c| c.currency());
        let mut t = Table::new(vec![
            Col::center("№"),
            Col::center("Дата платежу"),
            Col::center("Днів"),
            num("Основна сума"),
            num("Відсотки"),
            num("Разом"),
            num("Залишок основної суми"),
        ]);
        let (mut p, mut i) = (Amount::ZERO, Amount::ZERO);
        let rows = doc
            .table_draft_in(ScheduleTables::F.rows, &currencies)
            .strict()?;
        let number = |v: Option<CurAmount>| v.map(CurAmount::amount);
        for (n, r) in rows.iter().enumerate() {
            // saturate: a blank field of a draft prints as zero, as the form shows it
            let principal = number(r.principal).unwrap_or_default();
            // saturate: a blank field of a draft prints as zero, as the form shows it
            let interest = number(r.interest).unwrap_or_default();
            p += principal;
            i += interest;
            t.row(vec![
                (n + 1).to_string(),
                // saturate: a blank date in a draft prints blank
                r.date.map(format::date).unwrap_or_default(),
                // saturate: a blank text field of a draft prints blank, to be filled in by hand
                r.days.map(|d| d.0.to_string()).unwrap_or_default(),
                format::amount(principal),
                format::amount(interest),
                // saturate: a row without its total prints the sum of its parts
                format::amount(number(r.total).unwrap_or(principal + interest)),
                // saturate: a blank field of a draft prints as zero, as the form shows it
                format::amount(number(r.balance).unwrap_or_default()),
            ]);
        }
        t.bold_row(vec![
            String::new(),
            "Разом".into(),
            String::new(),
            format::amount(p),
            format::amount(i),
            format::amount(p + i),
            String::new(),
        ]);
        t.fit_width(data::PORTRAIT_WIDTH_MM);
        let info: Vec<(String, String)> = match &c {
            Some(c) => contract_info(ctx, c),
            None => Vec::new(),
        };
        let data = ScheduleData {
            frame: data::document_frame(ctx, doc, title),
            title,
            number: &doc.number,
            date: format::date_long(doc.date),
            org: &org,
            info,
            rows: t.to_json(),
            totals: [
                ["Тіло".into(), format::amount(p)],
                ["Відсотки".into(), format::amount(i)],
                ["Разом платежів".into(), format::amount(p + i)],
            ],
            words: words::words(CurAmount::new(p, currency)),
            note: "Графік діє з дати документа. Відсотки за кожен процентний період розраховано за фактичними днями користування (день видачі враховується, день погашення — ні) з округленням до копійки один раз за період; фактичні відсотки визначаються залишком тіла на кожен день.",
            signatures: signatures(&org),
        };
        Ok(PrintSource::new(
            SCHEDULE_TEMPLATE,
            serde_json::to_value(&data)?,
            data::document_file_name(title, doc),
        ))
    }
}
