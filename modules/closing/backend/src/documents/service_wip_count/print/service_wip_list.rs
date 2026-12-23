//! «Інвентаризаційний опис незавершених послуг», the default print form of the document
//! `closing.service_wip_count`: lists the work in progress of the services not yet handed over,
//! object by object (Положення про інвентаризацію активів та зобов'язань, наказ Мінфіну від
//! 02.09.2014 № 879, розд. III п. 4.6: the unfinished work, its stage and degree of completion).
//!
//! Mandatory details of a primary document (ст. 9 Закону № 996-XIV): the title, number and date,
//! the organization, the basis (the order of the count), the content (every cost object with the
//! stage of the work, the costs on 23 and the work in progress, the write-off mark, the totals and
//! the work in progress in words), and the positions and names of the members of the commission and
//! of the persons who approved it.

use engine::prelude::*;
use engine::typed::FieldSet;
use print::data::{self, Col, Frame, Table};
use print::{format, words};
use serde::Serialize;

use crate::documents::service_wip_count::{
    SERVICE_WIP_COUNT, ServiceWipHeader, ServiceWipTables, ServiceWipWriteOff, entered,
};

/// Code of the form.
pub const SERVICE_WIP_PRINT: &str = "closing.service_wip_list";

const TEMPLATE: &str = include_str!("../../../../templates/service_wip_list.typ");

/// Title of the form.
const TITLE: &str = "Інвентаризаційний опис незавершених послуг";

pub struct ServiceWipList;

/// The data of the form (the keys of `service_wip_list.typ`).
#[derive(Serialize)]
pub struct ServiceWipData {
    frame: Frame,
    title: &'static str,
    number: String,
    date: String,
    org: Party,
    /// «Дата інвентаризації», «Підстава»: label and value.
    info: Vec<[String; 2]>,
    services: Table,
    posted: bool,
    words: String,
    note: String,
    signatures: Vec<Value>,
}

/// A text of the form: a blank field prints nothing.
fn text(t: Option<String>) -> String {
    // saturate: a blank field of the form prints as nothing
    t.unwrap_or_default()
}

/// The text of a row's write-off mark.
fn write_off_text(w: Option<ServiceWipWriteOff>) -> &'static str {
    match w {
        None => "",
        Some(ServiceWipWriteOff::Completed) => "договір завершено",
        Some(ServiceWipWriteOff::Unrecoverable) => "відшкодування не очікується",
    }
}

/// Form data.
pub fn service_wip_data(ctx: &PrintCtx<'_>, doc: &Document) -> Result<ServiceWipData> {
    let org = ctx.organization(&doc.org, doc.date)?;
    let names = ctx.names();
    let h = ServiceWipHeader::read_draft(&doc.header).strict()?;
    let mut t = Table::new(vec![
        Col::center("№"),
        Col::text("Послуга (об'єкт витрат)", 4),
        Col::text("Стан робіт", 3),
        Col::number("Витрати на рахунку 23, грн"),
        Col::number("Незавершене виробництво, грн"),
        Col::number("Списати на собівартість, грн"),
    ])
    .size(80);
    let (mut balance, mut wip, mut off) = (Amount::ZERO, Amount::ZERO, Amount::ZERO);
    for (i, row) in doc
        .table_draft(ServiceWipTables::F.wip_services)
        .strict()?
        .into_iter()
        .enumerate()
    {
        let b = entered(row.wip_costs);
        let a = entered(row.wip_amount);
        balance += b;
        wip += a;
        // A row that writes off: the object's costs on the date of the count go to 903.
        let written = match row.wip_write_off {
            Some(_) => b,
            None => Amount::ZERO,
        };
        off += written;
        let state = match (text(row.work_state), write_off_text(row.wip_write_off)) {
            (s, "") => s,
            (s, mark) if s.is_empty() => mark.to_string(),
            (s, mark) => format!("{s} ({mark})"),
        };
        // The cost object and the item of the row, as the key reads them.
        let object = match (row.cost_object, row.item) {
            (Some(o), Some(item)) => format!(
                "{} ({})",
                names.opt(Some(o.id().to_string().as_str())),
                names.opt(Some(item.id().to_string().as_str()))
            ),
            (Some(o), None) => names.opt(Some(o.id().to_string().as_str())),
            (None, Some(item)) => names.opt(Some(item.id().to_string().as_str())),
            (None, None) => "Без об'єкта витрат".to_string(),
        };
        t.row(vec![
            (i + 1).to_string(),
            object,
            state,
            format::amount(b),
            format::amount(a),
            format::amount(written),
        ]);
    }
    t.bold_row(vec![
        String::new(),
        "Разом".to_string(),
        String::new(),
        format::amount(balance),
        format::amount(wip),
        format::amount(off),
    ]);
    t.fit_width(data::PORTRAIT_WIDTH_MM);
    let commission = doc.table(ServiceWipTables::F.commission)?;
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
    let mut info = vec![["Дата інвентаризації".to_string(), format::date(doc.date)]];
    match (h.order_number, h.order_date) {
        (Some(n), Some(d)) => info.push([
            "Підстава".to_string(),
            format!("наказ № {n} від {}", format::date(d)),
        ]),
        (Some(n), None) => info.push(["Підстава".to_string(), format!("наказ № {n}")]),
        _ => {}
    }
    Ok(ServiceWipData {
        frame: Frame::document(ctx, doc, TITLE),
        title: TITLE,
        number: doc.number.clone(),
        date: format::date_long(doc.date),
        org,
        info,
        services: t,
        posted: doc.status == DocStatus::Posted,
        words: words::words_uah(wip),
        // The closing of the month writes the costs off, not this list: the note names no entries
        // the list does not make.
        note: format!(
            "Незавершене виробництво — витрати незакінчених послуг, щодо яких ще не визнано доходу (НП(С)БО 9 «Запаси», п. 6). Під час закриття місяця вказана сума лишається на рахунку {wip}, решта витрат об'єкта в місяці з доходом списується на собівартість реалізованих послуг; рядок з позначкою «списано на собівартість» списує увесь залишок об'єкта.",
            wip = engine::acc::PRODUCTION.code(),
        ),
        signatures,
    })
}

impl PrintForm for ServiceWipList {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(SERVICE_WIP_PRINT, TITLE)
            .document(SERVICE_WIP_COUNT)
            .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let PrintInput::Document(doc) = input else {
            return Err(Error::internal(
                "опис незавершених послуг друкується з документа «Інвентаризація незавершених послуг»",
            ));
        };
        data::source(
            TEMPLATE,
            &service_wip_data(ctx, doc)?,
            data::document_file_name(TITLE, doc),
        )
    }
}
