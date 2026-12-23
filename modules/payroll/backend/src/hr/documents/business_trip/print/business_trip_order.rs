//! `hr.business_trip_order` — «Наказ про направлення у відрядження», document `hr.business_trip`.
//!
//! There is no standard form: it has the mandatory details of ст. 9 Закону № 996-XIV and ДСТУ
//! 4163:2020; the layout carries «(перевірити)» in its subtitle.

use crate::hr::print::common::data_value;
use engine::prelude::*;
use engine::typed::TypedRow;
use print::data::{self, Align, Col, Table};
use print::format;
use serde::Serialize;

use crate::hr::documents::business_trip::{
    BUSINESS_TRIP, BusinessTripHeader, T_TRAVELLERS, TravellerRow,
};
use crate::hr::model::catalogs::employee::Employee;
use crate::hr::print::common::{
    FREE_FORM, executor, hr_officer, item_name, position_on, unverified,
};
use crate::payroll::{AVG_BY_SALARY, traced};
use crate::print::common::{
    accountant_signatures, expect_document, head_signature, hryvnias, org_block, source,
};

/// A traveller's average earnings calculation in the data of the order.
#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
struct TravellerCalc {
    name: Value,
    months: Value,
    lines: Vec<Value>,
    note: String,
}

/// The calculation of the pay for the trip days of the traveller in row `i`, taken from the stored
/// explanation of the printed version (the average of 2 months and the pay based on it: ст. 121
/// КЗпП, Порядок № 100 п. 2, 8). `None` without the explanation, and the order then prints without
/// the calculation.
fn traveller_calc(
    ctx: &PrintCtx<'_>,
    doc: &Document,
    i: usize,
    name: &str,
) -> Result<Option<Value>> {
    let (Some(avg), Some(amount)) = (
        traced::cell(ctx, doc, T_TRAVELLERS, i, TravellerRow::F.avg_daily.name())?,
        traced::cell(ctx, doc, T_TRAVELLERS, i, TravellerRow::F.amount.name())?,
    ) else {
        return Ok(None);
    };
    let app = ctx.app();
    let mut lines = vec![json!(["Розрахунковий період", traced::base_period(&avg)])];
    if let Value::Array(l) = traced::average_lines(app, &avg) {
        lines.extend(l);
    }
    lines.push(json!([
        format!(
            "Оплата днів відрядження: {}",
            traced::formula_only(app, &amount)
        ),
        // saturate: print: a missing or unreadable value prints as a blank cell (the document was
        // checked when posted)
        hryvnias(Amount::new(amount.result().decimal().unwrap_or_default()))
    ]));
    let note = [
        traced::reasons_note(app, &avg),
        traced::reasons_note(app, &amount),
        traced::norms_text(app, &[&avg, &amount], doc.date),
    ]
    .into_iter()
    .filter(|s| !s.is_empty())
    .collect::<Vec<_>>()
    .join(" ");
    Ok(Some(data_value(&TravellerCalc {
        name: json!(name),
        months: if avg.reason(AVG_BY_SALARY).is_some() {
            Value::Null
        } else {
            // saturate: print: a missing or unreadable value prints as a blank cell (the document was
            // checked when posted)
            traced::months_table(app, &avg).unwrap_or(Value::Null)
        },
        lines,
        note,
    })))
}

pub const BUSINESS_TRIP_ORDER: &str = "hr.business_trip_order";

const BUSINESS_TRIP_TEMPLATE: &str =
    include_str!("../../../../../templates/business_trip_order.typ");

/// «Наказ про направлення у відрядження».
pub struct BusinessTripOrder;

/// The data for the business trip order template.
#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
struct BusinessTripOrderData {
    frame: Value,
    org: Value,
    number: String,
    date: String,
    subtitle: String,
    kind: String,
    rows: Value,
    destination: String,
    host: String,
    purpose: String,
    financing: String,
    pay: String,
    basis: String,
    head: Value,
    calc: Vec<Value>,
    calc_signatures: Value,
    signatures: [Value; 2],
}

impl PrintForm for BusinessTripOrder {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(BUSINESS_TRIP_ORDER, "Наказ про направлення у відрядження")
            .document(BUSINESS_TRIP)
            .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let title = "Наказ про направлення у відрядження";
        let doc = expect_document(input, title)?;
        let org = ctx.organization(&doc.org, doc.date)?;
        let mut t = Table::new(vec![
            Col::fixed("№ з/п", 8, Align::Center),
            Col::text("Прізвище, ім'я, по батькові", 3),
            Col::fixed("Табель\u{ad}ний номер", 13, Align::Center),
            Col::text("Посада (професія)", 2),
            Col::fixed("З", 17, Align::Center),
            Col::fixed("По", 17, Align::Center),
            Col::fixed("Кален\u{ad}дарних днів", 13, Align::Right),
            Col::fixed("Аванс, грн", 20, Align::Right),
            Col::fixed("Ознайомлений (підпис)", 22, Align::Center),
        ])
        .size(80)
        .numbers();
        // A draft prints too: the fields are read one by one.
        let (f, h) = (TravellerRow::F, BusinessTripHeader::F);
        let mut n = 0;
        let mut calc = Vec::new();
        // ч. 3 ст. 121 КЗпП: the points of departure and of return of the remote workers
        let mut points = Vec::new();
        for (i, r) in doc.rows(T_TRAVELLERS).iter().enumerate() {
            let Some(id) = r.read(f.employee)? else {
                continue;
            };
            // saturate: print: a missing or unreadable value prints as a blank cell (the document was
            // checked when posted)
            let from = r.read(f.from)?.unwrap_or(doc.date);
            n += 1;
            let emp = Employee::load(ctx, &id.id())?;
            if r.read(f.remote)? == Some(true) {
                let point = |v: Option<String>| match v {
                    Some(t) => t,
                    // A draft prints too: a blank point is shown as an empty slot of the line.
                    None => "—".to_string(),
                };
                points.push(format!(
                    "{}. Пункт відправлення / повернення: {} / {} (ч. 3 ст. 121 КЗпП).",
                    emp.name,
                    point(r.read(f.departure_point)?),
                    point(r.read(f.return_point)?)
                ));
            }
            if let Some(block) = traveller_calc(ctx, doc, i, &emp.name)? {
                calc.push(block);
            }
            t.row(vec![
                n.to_string(),
                emp.name.clone(),
                emp.code.clone(),
                position_on(ctx, &doc.org, &emp, from)?,
                format::date(from),
                // saturate: print: a missing or unreadable value prints as a blank cell (the document was
                // checked when posted)
                r.read(f.to)?.map(format::date).unwrap_or_default(),
                r.read(f.days)?
                    .map(|d| d.get().to_string())
                    // saturate: print: a missing or unreadable value prints as a blank cell (the document was
                    // checked when posted)
                    .unwrap_or_default(),
                r.read(f.advance)?
                    .filter(|a| a.is_positive())
                    .map(format::amount)
                    // saturate: print: a missing or unreadable value prints as a blank cell (the document was
                    // checked when posted)
                    .unwrap_or_default(),
                String::new(),
            ]);
        }
        t.fit_width(data::PORTRAIT_WIDTH_MM);
        let host = item_name(ctx, doc.header.read(h.host)?.map(|r| r.id()))?;
        // saturate: print: a missing or unreadable value prints as a blank cell (the document was
        // checked when posted)
        let text = |v: Option<String>| v.unwrap_or_default();
        let data = data_value(&BusinessTripOrderData {
            frame: data::document_frame(ctx, doc, title),
            org: org_block(&org),
            number: doc.number.clone(),
            date: format::date(doc.date),
            subtitle: unverified(FREE_FORM),
            kind: format::in_sentence(
                doc.header
                    .read(h.trip_kind)?
                    .map(|k| k.label())
                    // saturate: print: a blank kind prints as a blank cell of the form
                    .unwrap_or_default()
            ),
            rows: t.to_json(),
            destination: text(doc.header.read(h.destination)?),
            host,
            purpose: text(doc.header.read(h.purpose)?),
            financing: text(doc.header.read(h.financing)?),
            pay: points
                .iter()
                .map(String::as_str)
                .chain(["За працівниками на час відрядження зберігається місце роботи (посада); оплата праці — не нижче середнього заробітку (ст. 121 КЗпП). Добові, проїзд і проживання відшкодовуються за авансовим звітом."])
                .collect::<Vec<_>>()
                .join(" "),
            basis: (doc.comment.trim()).to_string(),
            head: head_signature(&org),
            calc_signatures: if calc.is_empty() {
                Value::Null
            } else {
                accountant_signatures(&org)
            },
            calc,
            signatures: [
                executor(ctx, "Виконавець"),
                hr_officer(ctx, &doc.org, doc.date, "Працівник кадрової служби")?,
            ],
        });
        Ok(source(
            BUSINESS_TRIP_TEMPLATE,
            data,
            data::document_file_name(title, doc),
        ))
    }
}
