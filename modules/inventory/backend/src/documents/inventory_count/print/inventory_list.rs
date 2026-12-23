//! «Інвентаризаційний опис» товарно-матеріальних цінностей, the default print form of
//! «Інвентаризація товарів» (`inventory.count`).
//!
//! The content follows «Положення про інвентаризацію активів та зобов'язань» (наказ Мінфіну від
//! 02.09.2014 № 879) and the columns of the inventory list of goods and materials (типова форма
//! № інв-3): the organization, the warehouse and its materially responsible person, the date of the
//! count; the responsible person's receipt before the count; the goods with item numbers, units,
//! prices, the counted quantity and value, the book quantity and value; «Разом за описом» with the
//! number of lines, the total counted quantity in natural units and the counted value, each in
//! figures and in words; the signatures of the commission; the responsible person's receipt after
//! the count; the accountant's check.
//!
//! A count without counted quantities prints as a blank list for the commission: the counted
//! columns and totals stay empty, to be filled in by hand.

use engine::prelude::*;
use engine::typed::{FieldSet, Kind};
use print::data::{self, Col, Frame, PersonLine, Signature, Table};
use print::{format, words};
use serde::Serialize;

use super::count_rows::{count_commission, count_responsible, count_rows};
use crate::documents::inventory_count::{InventoryCount, InventoryCountHeader};
use crate::print::common::{document, qty_with_words, source, warehouse_text};

/// Code of the form.
pub const INVENTORY_LIST: &str = "inventory.list";

pub(crate) const TITLE: &str = "Інвентаризаційний опис";
const TEMPLATE: &str = include_str!("../../../../templates/inventory_list.typ");

/// A line to fill in by hand.
const BLANK: &str = "________________________________________";

/// «Інвентаризаційний опис».
pub struct InventoryList;

/// The data of the form (`templates/inventory_list.typ`).
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct InventoryListData<'a> {
    frame: Frame,
    title: &'static str,
    subtitle: &'static str,
    number: &'a str,
    date: String,
    org: &'a Party,
    warehouse: String,
    responsible: PersonLine,
    as_of: String,
    order: &'static str,
    receipt_before: &'static str,
    receipt_after: String,
    responsible_signature: Vec<Signature>,
    lines: Table,
    groups: [&'static str; 9],
    summary: Vec<(&'static str, String)>,
    commission: Vec<Value>,
    checked_text: &'static str,
    checked: Vec<Signature>,
    comment: &'a str,
}

impl PrintForm for InventoryList {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(INVENTORY_LIST, TITLE)
            .document(InventoryCount::CODE)
            .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let doc = document(input, TITLE)?;
        let org = ctx.organization(&doc.org, doc.date)?;
        let h = InventoryCountHeader::read_draft(&doc.header).strict()?;
        let warehouse = warehouse_text(ctx, h.warehouse, doc.date)?;
        let responsible = count_responsible(ctx, doc)?;
        let members = print::commission::members_of(ctx, &count_commission(doc)?, doc.date)?;
        let rows = count_rows(ctx, doc)?;

        const FACT: &str = "Фактична наявність";
        const BOOK: &str = "За даними бухгалтерського обліку";
        let mut table = Table::new(vec![
            Col::center("№ з/п"),
            Col::text("Найменування", 1),
            Col::center("Номенкл. номер"),
            Col::center("Од. вим."),
            Col::number("Ціна, грн"),
            Col::number("кількість"),
            Col::number("сума, грн"),
            Col::number("кількість"),
            Col::number("сума, грн"),
        ])
        .size(75)
        .numbers();
        let groups = ["", "", "", "", "", FACT, FACT, BOOK, BOOK];

        let mut book_qty = Qty::ZERO;
        let mut book_amount = Amount::ZERO;
        let mut actual_qty = Qty::ZERO;
        let mut actual_amount = Amount::ZERO;
        for (i, r) in rows.iter().enumerate() {
            book_qty += r.book_qty;
            book_amount += r.book_amount;
            // saturate: a row not counted yet adds nothing to the actual totals
            actual_qty += r.actual_qty.unwrap_or_default();
            // saturate: a row not counted yet adds no actual amount
            actual_amount += r.actual_amount.unwrap_or_default();
            table.row(vec![
                (i + 1).to_string(),
                r.item.name.clone(),
                r.item.code.clone(),
                r.item.unit.clone(),
                format::price(r.price),
                // saturate: a row not counted yet prints blank actual figures
                r.actual_qty.map(format::qty).unwrap_or_default(),
                // saturate: a row not counted yet prints a blank actual amount
                r.actual_amount.map(format::amount).unwrap_or_default(),
                format::qty(r.book_qty),
                format::amount(r.book_amount),
            ]);
        }
        // Prints the counted totals only when every line is counted; otherwise they are filled in
        // by hand.
        let counted = !rows.is_empty() && rows.iter().all(|r| r.actual_qty.is_some());
        let fact = |s: String| if counted { s } else { String::new() };
        table.bold_row(vec![
            String::new(),
            "Разом".to_string(),
            String::new(),
            String::new(),
            String::new(),
            fact(format::qty(actual_qty)),
            fact(format::amount(actual_amount)),
            format::qty(book_qty),
            format::amount(book_amount),
        ]);
        table.fit_width(data::PORTRAIT_WIDTH_MM);

        let n = rows.len();
        let summary = vec![
            ("а) кількість порядкових номерів", count_with_words(n)),
            (
                "б) загальна кількість одиниць, фактично",
                if counted {
                    qty_with_words(actual_qty)
                } else {
                    BLANK.to_string()
                },
            ),
            (
                "в) на суму, фактично",
                if counted {
                    format!(
                        "{} грн ({})",
                        format::amount(actual_amount),
                        words::words_uah(actual_amount)
                    )
                } else {
                    BLANK.to_string()
                },
            ),
        ];
        let range = if n == 0 {
            "з № ____ до № ____".to_string()
        } else {
            format!("з № 1 до № {n}")
        };
        let data = InventoryListData {
            frame: Frame::document(ctx, doc, TITLE),
            title: TITLE,
            subtitle: "товарно-матеріальних цінностей",
            number: &doc.number,
            date: format::date_long(doc.date),
            org: &org,
            warehouse: warehouse.with_address(),
            responsible: PersonLine::of(responsible.as_ref()),
            as_of: format::date(doc.date),
            order: "наказ (розпорядження) № ______ від «____» ____________ 20____ р.",
            receipt_before: "До початку проведення інвентаризації всі видаткові та прибуткові \
                документи на цінності здано в бухгалтерію, і всі цінності, що надійшли під мою \
                (нашу) відповідальність, оприбутковано, а ті, що вибули, — списано у витрати.",
            receipt_after: format!(
                "Усі цінності, пойменовані в цьому інвентаризаційному описі {range}, комісією \
                 перевірено в натурі в моїй (нашій) присутності та внесено в опис, у зв'язку з \
                 чим претензій до інвентаризаційної комісії не маю (не маємо). Цінності, \
                 перелічені в описі, перебувають на моєму (нашому) відповідальному зберіганні."
            ),
            responsible_signature: vec![Signature::of(
                "Матеріально відповідальна особа",
                responsible.as_ref(),
            )],
            lines: table,
            groups,
            summary,
            commission: print::commission::signatures(&members),
            checked_text: "Зазначені в цьому описі дані та підрахунки перевірив:",
            checked: vec![Signature::new(
                "",
                "Головний бухгалтер",
                &org.accountant_name,
            )],
            comment: &doc.comment,
        };
        source(TEMPLATE, &data, data::document_file_name(TITLE, doc))
    }
}

/// `3 (три)`: the number of lines in figures and words (masculine, to agree with «порядкових
/// номерів»).
fn count_with_words(n: usize) -> String {
    // saturate: a count of rows fits u64 and i64
    let n = u64::try_from(n).unwrap_or(u64::MAX);
    format!(
        "{} ({})",
        // saturate: a count of rows fits i64
        format::int(i64::try_from(n).unwrap_or(i64::MAX)),
        words::number_in_words(n, words::Gender::Masculine)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_are_counted_in_figures_and_words() {
        assert_eq!(count_with_words(3), "3 (три)");
        assert_eq!(count_with_words(21), "21 (двадцять один)");
        assert_eq!(count_with_words(62), "62 (шістдесят два)");
    }
}
