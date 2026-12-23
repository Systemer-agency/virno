//! «Товарно-транспортна накладна (форма № 1-ТН)»: the print form of «Товарно-транспортна накладна»
//! (`trade.transport_note`), додаток 7 до Правил перевезень вантажів автомобільним транспортом
//! (наказ Мінтрансу № 363), три примірники (п. 11.3).
//!
//! Mandatory details (Закон № 2344-III ст. 48 ч. 3; Art. 9 of Law 996-XIV): the title, the number,
//! the date and the place of drawing up; the shipper (the organization), the carrier, the consignee
//! and the customer of the carriage with codes; the driver and the number of his licence; the
//! vehicle and the trailer (make, model, type, registration number) with the length, width, height
//! and total weight with the cargo; the points of loading and unloading; the goods (графи 1–10:
//! name, unit, quantity, price and amount with VAT, packaging, places, gross weight) with the gross
//! weight in tonnes, the amount with VAT and the VAT, in words; the signatures.
//!
//! **One redaction of the official form**, the one in force (наказ Мінрозвитку № 1727, from
//! 26.07.2026): the columns of the official form are published as a file, and this form follows the
//! details required by the law and the column order of п. 11.6 (unverified: check the layout
//! against the file).

use engine::prelude::*;
use engine::typed::FieldSet;
use print::data::{self, Col, Frame, Table};
use print::{format, words};
use serde::Serialize;

use crate::documents::codes::TRANSPORT_NOTE;
use crate::documents::transport_note::{
    TransportNoteHeader, TransportNoteTables, TransportNoteTotals,
};

/// Code of the form.
pub const TRANSPORT_NOTE_1TN: &str = "trade.transport_note_1tn";

const TEMPLATE: &str = include_str!("../../../../templates/transport_note_1tn.typ");

/// Kilograms in a tonne (the unit of the gross weight of the form).
const KG_PER_TONNE: i64 = 1000;

/// «Товарно-транспортна накладна (форма № 1-ТН)».
pub struct TransportNote1Tn;

/// The data of the form (`templates/transport_note_1tn.typ`).
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct NoteData<'a> {
    frame: Frame,
    title: &'static str,
    subtitle: &'static str,
    number: &'a str,
    date: String,
    copies: [&'static str; 3],
    place: Vec<[String; 2]>,
    parties: Vec<(String, Party)>,
    transport: Vec<[String; 2]>,
    lines: Table,
    totals: Vec<[String; 2]>,
    words: String,
    vat_words: String,
    cargo: Vec<[String; 2]>,
    signatures: Vec<Value>,
    comment: &'a str,
}

/// A header text, or «—» if blank.
fn text_or_dash(v: Option<String>) -> String {
    match v {
        Some(s) if !s.trim().is_empty() => s.trim().to_string(),
        Some(_) | None => "—".to_string(),
    }
}

/// A quantity without trailing zeros, or «—» if blank.
fn qty_or_dash(v: Option<Qty>) -> String {
    match v {
        Some(q) => format::qty(q),
        None => "—".to_string(),
    }
}

/// An amount, or «0,00» if blank.
fn amount_text(v: Option<Amount>) -> String {
    match v {
        Some(a) => format::amount(a),
        None => format::amount(Amount::ZERO),
    }
}

/// Kilograms as tonnes with three decimals: `20 000` → `20,000` (rounded to the kilogram).
fn tonnes(kg: Qty) -> String {
    let t = Qty::from_scaled((kg.to_scaled() + KG_PER_TONNE / 2) / KG_PER_TONNE);
    format::decimal(t.decimal(), 3, 3)
}

/// The vehicle or the trailer: «MAN TGS 26.400 Сідловий тягач, реєстраційний номер …».
fn vehicle(
    make: Option<String>,
    model: Option<String>,
    kind: Option<String>,
    reg: Option<String>,
) -> String {
    let parts: Vec<String> = [make, model, kind]
        .into_iter()
        .flatten()
        .filter(|s| !s.trim().is_empty())
        .collect();
    let reg = text_or_dash(reg);
    if parts.is_empty() {
        reg
    } else {
        format!("{}, реєстраційний номер {reg}", parts.join(" "))
    }
}

impl PrintForm for TransportNote1Tn {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(
            TRANSPORT_NOTE_1TN,
            "Товарно-транспортна накладна (форма № 1-ТН)",
        )
        .document(TRANSPORT_NOTE)
        .default_form()
        .primary_document()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let PrintInput::Document(doc) = input else {
            return Err(Error::internal(
                "«Товарно-транспортна накладна» друкується з документа",
            ));
        };
        let h = TransportNoteHeader::read_draft(&doc.header).strict()?;
        let title = "Товарно-транспортна накладна";
        let org = ctx.organization(&doc.org, doc.date)?;
        let mut parties = vec![("Замовник (вантажовідправник)".to_string(), org.clone())];
        match h.carrier.filter(|_| h.own_transport != Some(true)) {
            Some(c) => parties.push((
                "Автомобільний перевізник".to_string(),
                ctx.party(&c.id(), doc.date)?,
            )),
            None => parties.push((
                "Автомобільний перевізник (власний транспорт)".to_string(),
                org.clone(),
            )),
        }
        if let Some(c) = h.counterparty {
            parties.push((
                "Вантажоодержувач".to_string(),
                ctx.party(&c.id(), doc.date)?,
            ));
        }
        let dims = format!(
            "довжина {} м, ширина {} м, висота {} м; загальна вага з вантажем {} кг",
            qty_or_dash(h.length),
            qty_or_dash(h.width),
            qty_or_dash(h.height),
            qty_or_dash(h.gross_weight_with_cargo),
        );
        // Uses the full name from the person card, as the 1-ТН form asks (ст. 48 ч. 3 Закону
        // № 2344-III: прізвище, ім'я, по батькові водія).
        let driver_name = match h.driver {
            Some(p) => engine::people::person_name(ctx, p)?.map(|n| n.full()),
            None => None,
        };
        let driver = format!(
            "{}, посвідчення водія {}",
            text_or_dash(driver_name),
            text_or_dash(h.driver_license.clone())
        );
        let mut table = Table::new(vec![
            Col::center("№"),
            Col::text("Найменування вантажу", 3),
            Col::center("Од. вим."),
            Col::number("Кількість"),
            Col::number("Ціна з ПДВ"),
            Col::number("Сума з ПДВ"),
            Col::text("Вид пакування", 1),
            Col::number("Кількість місць"),
            Col::number("Маса брутто, кг"),
        ]);
        let rows = doc.table_draft(TransportNoteTables::F.goods).strict()?;
        for (i, r) in rows.iter().enumerate() {
            let (name, unit) = crate::print::common::item_name_unit(ctx, r.item.map(|it| it.id()))?;
            table.row(vec![
                (i + 1).to_string(),
                name,
                unit,
                qty_or_dash(r.qty),
                match r.price {
                    Some(p) => format::price(p),
                    None => String::new(),
                },
                amount_text(r.amount),
                text_or_dash(r.packaging.clone()),
                qty_or_dash(r.places),
                qty_or_dash(r.gross_weight_kg),
            ]);
        }
        table.fit_width(data::PORTRAIT_WIDTH_MM);
        let t = TransportNoteTotals::read_draft(&doc.totals).strict()?;
        let total = match t.total {
            Some(a) => a,
            None => Amount::ZERO,
        };
        let weight = match t.gross_weight_kg {
            Some(w) => w,
            None => Qty::ZERO,
        };
        let data = NoteData {
            frame: Frame::document(ctx, doc, title),
            title,
            subtitle: "(форма № 1-ТН)",
            number: &doc.number,
            date: format::date_long(doc.date),
            copies: [
                "Примірник 1 — вантажовідправнику",
                "Примірник 2 — вантажоодержувачу",
                "Примірник 3 — перевізнику",
            ],
            place: vec![[
                "Місце складання".to_string(),
                text_or_dash(h.place_of_issue),
            ]],
            parties,
            transport: vec![
                ["Водій".to_string(), driver],
                [
                    "Автомобіль".to_string(),
                    vehicle(
                        h.vehicle_make,
                        h.vehicle_model,
                        h.vehicle_type,
                        h.vehicle_reg_number,
                    ),
                ],
                [
                    "Причіп / напівпричіп".to_string(),
                    vehicle(
                        h.trailer_make,
                        h.trailer_model,
                        h.trailer_type,
                        h.trailer_reg_number,
                    ),
                ],
                ["Параметри транспортного засобу".to_string(), dims],
                [
                    "Пункт завантаження".to_string(),
                    text_or_dash(h.loading_point),
                ],
                [
                    "Пункт розвантаження".to_string(),
                    text_or_dash(h.unloading_point),
                ],
            ],
            lines: table,
            totals: vec![
                ["Усього з ПДВ".to_string(), format::amount(total)],
                ["У тому числі ПДВ".to_string(), amount_text(t.vat)],
            ],
            words: words::words_uah(total),
            vat_words: format!("у т. ч. ПДВ {} грн", amount_text(t.vat)),
            cargo: vec![
                ["Кількість місць".to_string(), qty_or_dash(t.places)],
                ["Маса брутто, т".to_string(), tonnes(weight)],
                [
                    "Супровідні документи на вантаж".to_string(),
                    text_or_dash(h.accompanying_documents),
                ],
            ],
            signatures: vec![
                data::signature(
                    "Здав (відповідальна особа вантажовідправника)",
                    "",
                    &engine::kernel::SignatoryName::BLANK,
                ),
                data::signature(
                    "Прийняв водій (експедитор)",
                    "",
                    &engine::kernel::SignatoryName::BLANK,
                ),
                data::signature(
                    "Здав водій (експедитор)",
                    "",
                    &engine::kernel::SignatoryName::BLANK,
                ),
                data::signature(
                    "Прийняв (відповідальна особа вантажоодержувача)",
                    "",
                    &engine::kernel::SignatoryName::BLANK,
                ),
            ],
            comment: &doc.comment,
        };
        data::source(TEMPLATE, &data, data::document_file_name(title, doc))
    }
}
