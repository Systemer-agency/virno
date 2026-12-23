//! «Порівняльна відомість результатів інвентаризації», the second print form of «Інвентаризація
//! товарів» (`inventory.count`), in landscape.
//!
//! The accounting department draws it up for the lines of an inventory list whose counted quantity
//! differs from the books («Положення про інвентаризацію активів та зобов'язань», наказ Мінфіну від
//! 02.09.2014 № 879; the columns follow типова форма № інв-19): the line number in the list, the
//! item with its number and unit, the price, the book and counted quantity and value, the surplus
//! and shortage in quantity and value; the total surpluses and shortages in figures and words; the
//! signatures of the accountant who drew it up, the chief accountant and the materially responsible
//! person.

use engine::prelude::*;
use engine::typed::{FieldSet, Kind};
use print::data::{self, Col, Frame, PersonLine, Signature, Table};
use print::{format, words};
use serde::Serialize;

use super::count_rows::{count_responsible, count_rows};
use crate::documents::inventory_count::{InventoryCount, InventoryCountHeader};
use crate::print::common::{document, source, warehouse_text};

/// Code of the form.
pub const COUNT_COMPARISON: &str = "inventory.count_comparison";

const TITLE: &str = "Звіряльна відомість результатів інвентаризації";
const TEMPLATE: &str = include_str!("../../../../templates/count_comparison.typ");

/// «Порівняльна відомість результатів інвентаризації».
pub struct CountComparison;

/// The data of the form (`templates/count_comparison.typ`).
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CountComparisonData<'a> {
    frame: Frame,
    title: &'static str,
    subtitle: &'static str,
    number: &'a str,
    date: String,
    org: &'a Party,
    warehouse: String,
    responsible: PersonLine,
    list: String,
    as_of: String,
    has_lines: bool,
    lines: Table,
    groups: [&'static str; 14],
    no_differences: &'static str,
    uncounted: String,
    summary: [(&'static str, String); 2],
    signatures: [Signature; 3],
}

impl PrintForm for CountComparison {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(COUNT_COMPARISON, TITLE)
            .document(InventoryCount::CODE)
            .landscape()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let doc = document(input, TITLE)?;
        let org = ctx.organization(&doc.org, doc.date)?;
        let h = InventoryCountHeader::read_draft(&doc.header).strict()?;
        let warehouse = warehouse_text(ctx, h.warehouse, doc.date)?;
        let responsible = count_responsible(ctx, doc)?;
        let rows = count_rows(ctx, doc)?;

        const BOOK: &str = "За даними бухгалтерського обліку";
        const FACT: &str = "Фактична наявність";
        const SURPLUS: &str = "Результати інвентаризації: лишок";
        const SHORTAGE: &str = "Результати інвентаризації: нестача";
        let mut table = Table::new(vec![
            Col::center("№ з/п"),
            Col::center("№ за описом"),
            Col::text("Найменування", 1),
            Col::center("Номенкл. номер"),
            Col::center("Од. вим."),
            Col::number("Ціна, грн"),
            Col::number("к-сть"),
            Col::number("сума, грн"),
            Col::number("к-сть"),
            Col::number("сума, грн"),
            Col::number("к-сть"),
            Col::number("сума, грн"),
            Col::number("к-сть"),
            Col::number("сума, грн"),
        ])
        .numbers();
        let groups = [
            "", "", "", "", "", "", BOOK, BOOK, FACT, FACT, SURPLUS, SURPLUS, SHORTAGE, SHORTAGE,
        ];

        let mut book = Amount::ZERO;
        let mut actual = Amount::ZERO;
        let mut surplus = Amount::ZERO;
        let mut shortage = Amount::ZERO;
        let mut lines = 0;
        let mut uncounted = Vec::new();
        for (i, r) in rows.iter().enumerate() {
            let (Some(actual_qty), Some(actual_amount)) = (r.actual_qty, r.actual_amount) else {
                uncounted.push((i + 1).to_string());
                continue;
            };
            if r.diff_qty.is_zero() && r.diff_amount.is_zero() {
                continue;
            }
            lines += 1;
            book += r.book_amount;
            actual += actual_amount;
            let (plus_qty, plus, minus_qty, minus) = if r.diff_qty.is_positive() {
                surplus += r.diff_amount;
                (
                    format::qty(r.diff_qty),
                    format::amount(r.diff_amount),
                    String::new(),
                    String::new(),
                )
            } else {
                shortage -= r.diff_amount;
                (
                    String::new(),
                    String::new(),
                    format::qty(-r.diff_qty),
                    format::amount(-r.diff_amount),
                )
            };
            table.row(vec![
                lines.to_string(),
                (i + 1).to_string(),
                r.item.name.clone(),
                r.item.code.clone(),
                r.item.unit.clone(),
                format::price(r.price),
                format::qty(r.book_qty),
                format::amount(r.book_amount),
                format::qty(actual_qty),
                format::amount(actual_amount),
                plus_qty,
                plus,
                minus_qty,
                minus,
            ]);
        }
        if lines > 0 {
            table.bold_row(vec![
                String::new(),
                String::new(),
                "Разом".to_string(),
                String::new(),
                String::new(),
                String::new(),
                String::new(),
                format::amount(book),
                String::new(),
                format::amount(actual),
                String::new(),
                format::amount(surplus),
                String::new(),
                format::amount(shortage),
            ]);
        }
        table.fit_width(data::LANDSCAPE_WIDTH_MM);

        let in_words = |a: Amount| format!("{} грн ({})", format::amount(a), words::words_uah(a));
        let mvo = Signature::of("Матеріально відповідальна особа", responsible.as_ref())
            .with_note("З результатами інвентаризації ознайомлений(а)");
        let data = CountComparisonData {
            frame: Frame::document(ctx, doc, TITLE).landscape(true),
            title: TITLE,
            subtitle: "товарно-матеріальних цінностей",
            number: &doc.number,
            date: format::date_long(doc.date),
            org: &org,
            warehouse: warehouse.with_address(),
            responsible: PersonLine::of(responsible.as_ref()),
            list: format!("№ {} від {}", doc.number, format::date(doc.date)),
            as_of: format::date(doc.date),
            has_lines: lines > 0,
            lines: table,
            groups,
            no_differences: "Розбіжностей між фактичною наявністю цінностей і даними \
                бухгалтерського обліку не виявлено.",
            uncounted: if uncounted.is_empty() {
                String::new()
            } else {
                format!(
                    "Не заповнено фактичну кількість у рядках опису № {}: їх до відомості не включено.",
                    uncounted.join(", ")
                )
            },
            summary: [
                ("Лишки на суму", in_words(surplus)),
                ("Нестачі на суму", in_words(shortage)),
            ],
            signatures: [
                Signature::new(
                    "Відомість склав",
                    "Бухгалтер",
                    &engine::kernel::SignatoryName::BLANK,
                ),
                Signature::new("Перевірив", "Головний бухгалтер", &org.accountant_name),
                mvo,
            ],
        };
        source(TEMPLATE, &data, data::document_file_name(TITLE, doc))
    }
}
