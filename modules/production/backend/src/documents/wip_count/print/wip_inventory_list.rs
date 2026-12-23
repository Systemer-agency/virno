//! «Інвентаризаційний опис незавершеного виробництва» is the default form of `production.wip_count`
//! (Положення про інвентаризацію активів та зобов'язань, наказ Мінфіну від 02.09.2014 № 879,
//! розд. III п. 4.6: the name of the item (part, unit), the stage of processing, the degree of
//! completion, the quantity; the list ends with the number of its lines and the total in words;
//! signatures of the chair and the members of the commission and of the materially responsible
//! person).
//!
//! The form also carries the basis (the head's order that set up the commission, розд. II п. 1) and
//! the dates of the count. It has the two receipts of the materially responsible person: before the
//! count, that every document on the assets has been handed to the accounts department (розд. II
//! п. 6 абз. 2); after it, that the count was made in their presence and they have no claims to the
//! commission (п. 18). It also shows the quantity according to the records, the difference and the
//! results of the count: the shortage and the surplus at the planned cost.

use engine::prelude::*;
use print::data::{self, Col, Table};
use print::format;
use print::words::{self, Gender};

use engine::typed::FieldSet;
use print::data::Frame;
use serde::Serialize;

use crate::documents::WIP_COUNT;
use crate::documents::wip_count::{Completion, ITEMS, WipCountHeader, WipCountTables};
use crate::print::common::{cell, document, item_text, name};
use print::data::{PersonLine, Signature};

/// The data of the form (`templates/wip_list.typ`).
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct WipListData<'a> {
    frame: Frame,
    title: &'a str,
    number: &'a str,
    date: String,
    org: &'a Party,
    info: Vec<(&'a str, String)>,
    receipt_before: &'a str,
    receipt_after: String,
    responsible_signature: Vec<Value>,
    lines: Table,
    summary: String,
    results: String,
    note: &'a str,
    signatures: Vec<Value>,
}

pub const WIP_INVENTORY_LIST: &str = "production.wip_inventory_list";
const TITLE: &str = "Інвентаризаційний опис незавершеного виробництва";
const TEMPLATE: &str = include_str!("../../../../templates/wip_list.typ");

pub struct WipInventoryList;

impl PrintForm for WipInventoryList {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(WIP_INVENTORY_LIST, TITLE)
            .document(WIP_COUNT)
            .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let doc = document(input, TITLE)?;
        let org = ctx.organization(&doc.org, doc.date)?;
        let mut table = Table::new(vec![
            Col::center("№"),
            Col::text("Найменування виробу (деталі, вузла)", 2),
            Col::text("Стадія / операція", 1),
            Col::number("Ступінь готовності, %"),
            Col::center("Од. вим."),
            Col::number("За обліком"),
            Col::number("Фактично"),
            Col::number("Планова ціна"),
            Col::number("Сума, грн"),
            Col::number("Розбіжність (+ лишок, − нестача)"),
        ])
        .numbers();
        let h = WipCountHeader::read_draft(&doc.header).strict()?;
        let rows = doc.table_draft(ITEMS).strict()?;
        let mut total = Amount::ZERO;
        let mut qty_total = Qty::ZERO;
        // (quantity, amount) of the shortages and of the surpluses
        let (mut short, mut surplus) = ((Qty::ZERO, Amount::ZERO), (Qty::ZERO, Amount::ZERO));
        for (i, row) in rows.iter().enumerate() {
            let it = item_text(ctx, row.product)?;
            // saturate: a blank field of a draft prints as zero, as the form shows it
            let qty = row.qty.unwrap_or(Qty::ZERO);
            // saturate: a blank field of a draft prints as zero, as the form shows it
            let amount = row.amount.unwrap_or(Amount::ZERO);
            total += amount;
            qty_total += qty;
            let completion = Completion::of_row(row.completion).percent();
            // The difference of a counted row against the quantity according to the records.
            let difference = match (row.deviation, row.difference_amount) {
                (Some(d), Some(a)) if !d.is_zero() => Some((d, a)),
                (Some(_) | None, Some(_) | None) => None,
            };
            if let Some((d, a)) = difference {
                let sum = if d.is_negative() {
                    &mut short
                } else {
                    &mut surplus
                };
                sum.0 += d.abs();
                sum.1 += a.abs();
            }
            table.row(vec![
                (i + 1).to_string(),
                it.name,
                // saturate: a blank text field of a draft prints blank, to be filled in by hand
                row.stage.clone().unwrap_or_default(),
                format::decimal(completion.decimal(), 0, 2),
                it.unit,
                cell(row.book_qty, format::qty),
                format::qty(qty),
                // saturate: a blank field of a draft prints as zero, as the form shows it
                format::price(row.planned_price.unwrap_or(Price::ZERO)),
                format::amount(amount),
                cell(difference, |(d, a)| {
                    format!("{} / {}", format::qty(d), format::amount(a))
                }),
            ]);
        }
        table.fit_width(data::PORTRAIT_WIDTH_MM);
        let lines = kernel::count::len_u64(rows.len());
        // The materially responsible person signs separately, not as a commission member. The name
        // comes from the person card, and the position is the one on the date of the count.
        let responsible = engine::people::signatory_of(ctx, h.responsible, doc.date)?;
        let members = print::commission::members_of(
            ctx,
            &doc.table(WipCountTables::F.commission)?,
            doc.date,
        )?;
        let signatures = print::commission::signatures(&members);
        let mvo = Signature::of("Матеріально відповідальна особа", responsible.as_ref());
        let order = match (&h.order_number, h.order_date) {
            (Some(n), Some(d)) if !n.trim().is_empty() => {
                format!("наказ № {} від {}", n.trim(), format::date(d))
            }
            (Some(n), None) if !n.trim().is_empty() => format!("наказ № {}", n.trim()),
            (Some(_) | None, Some(_) | None) => {
                "наказ (розпорядження) № ______ від «____» ____________ 20____ р.".to_string()
            }
        };
        let range = if rows.is_empty() {
            "з № ____ до № ____".to_string()
        } else {
            format!("з № 1 до № {}", rows.len())
        };
        let mut results = Vec::new();
        if short.0.is_positive() {
            results.push(format!(
                "нестача {} од. на суму {} грн",
                format::qty(short.0),
                format::amount(short.1)
            ));
        }
        if surplus.0.is_positive() {
            results.push(format!(
                "лишок {} од. на суму {} грн",
                format::qty(surplus.0),
                format::amount(surplus.1)
            ));
        }
        let data = WipListData {
            frame: Frame::document(ctx, doc, TITLE),
            title: TITLE,
            number: &doc.number,
            date: format::date_long(doc.date),
            org: &org,
            info: vec![
                ("Підрозділ", name(ctx, h.division)?),
                (
                    "Матеріально відповідальна особа",
                    PersonLine::of(responsible.as_ref()).to_string(),
                ),
                ("Підстава", order),
                ("Дата інвентаризації", format::date(doc.date)),
                (
                    "Інвентаризацію розпочато / закінчено",
                    format!(
                        "{} / {}",
                        date_or_line(h.start_date),
                        date_or_line(h.end_date),
                    ),
                ),
            ],
            // Положення № 879, розд. II п. 6 абз. 2
            receipt_before: "До початку проведення інвентаризації всі видаткові та прибуткові \
                документи на незавершене виробництво здано в бухгалтерію, і всі цінності, що \
                надійшли під мою (нашу) відповідальність, оприбутковано, а ті, що вибули, — списано.",
            // Положення № 879, розд. II п. 18
            receipt_after: format!(
                "Усі цінності, пойменовані в цьому інвентаризаційному описі {range}, комісією \
                 перевірено в натурі в моїй (нашій) присутності та внесено в опис, у зв'язку з \
                 чим претензій до інвентаризаційної комісії не маю (не маємо). Цінності, \
                 перелічені в описі, перебувають на моєму (нашому) відповідальному зберіганні."
            ),
            responsible_signature: vec![mvo.to_json()],
            results: if results.is_empty() {
                String::new()
            } else {
                format!("Результати інвентаризації: {}.", results.join("; "))
            },
            lines: table,
            summary: format!(
                "Усього за описом: кількість порядкових номерів — {} ({}), загальна кількість одиниць фактично — {}, на суму за плановими цінами {} грн ({}).",
                lines,
                words::number_in_words(lines, Gender::Masculine),
                format::qty(qty_total),
                format::amount(total),
                words::words_uah(total),
            ),
            note: "Суму оцінено за плановою собівартістю: матеріальні статті — повністю, інші — за ступенем готовності. Остаточну оцінку НЗВ визначає закриття місяця за методом підрозділу.",
            signatures,
        };
        data::source(TEMPLATE, &data, data::document_file_name(TITLE, doc))
    }
}

/// A header date, or a line for writing it in by hand when it is blank.
fn date_or_line(date: Option<chrono::NaiveDate>) -> String {
    match date {
        Some(d) => format::date(d),
        None => "____________".to_string(),
    }
}
