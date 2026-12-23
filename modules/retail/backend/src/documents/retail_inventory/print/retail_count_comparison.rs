//! «Звіряльна відомість результатів інвентаризації» `retail.count_comparison` of
//! `retail.inventory` (Положення № 879): the rows of the count with a difference at sale prices.

use engine::prelude::*;
use print::data::{self, Col, Table};
use print::format;

use crate::documents::codes::RETAIL_INVENTORY;
use crate::documents::retail_inventory::count_rows;
use crate::print::common::{
    DOC_TEMPLATE, Form, amount_cell, document, info, item_text, line, section, source, store_mvo,
    store_text,
};
use print::data::PersonLine;

/// Code of «Звіряльна відомість результатів інвентаризації».
pub const COUNT_COMPARISON: &str = "retail.count_comparison";

/// «Звіряльна відомість результатів інвентаризації» (`retail.inventory`): only the rows with a
/// difference.
pub struct CountComparison;

impl PrintForm for CountComparison {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(
            COUNT_COMPARISON,
            "Звіряльна відомість результатів інвентаризації",
        )
        .document(RETAIL_INVENTORY)
        .landscape()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let title = "Звіряльна відомість результатів інвентаризації";
        let doc = document(input, title)?;
        let store = crate::print::common::store_of(ctx, doc)?;
        let org = ctx.organization(&doc.org, doc.date)?;
        let mut t = Table::new(vec![
            Col::center("№"),
            Col::text("Товар", 2),
            Col::number("Ціна"),
            Col::number("За обліком: к-сть"),
            Col::number("За обліком: сума"),
            Col::number("Фактично: к-сть"),
            Col::number("Фактично: сума"),
            Col::number("Нестача: к-сть"),
            Col::number("Нестача: сума"),
            Col::number("Лишок: к-сть"),
            Col::number("Лишок: сума"),
        ]);
        t.numbers = true;
        let (mut short, mut surplus) = (Amount::ZERO, Amount::ZERO);
        let mut n = 0;
        for r in count_rows(ctx, doc, &store)? {
            if r.diff_sale.is_zero() && r.diff_qty.is_zero() {
                continue;
            }
            n += 1;
            let item = item_text(ctx, r.item)?;
            let (sq, ss, pq, ps) = if r.diff_sale.is_negative() || r.diff_qty.is_negative() {
                short -= r.diff_sale;
                (-r.diff_qty, -r.diff_sale, Qty::ZERO, Amount::ZERO)
            } else {
                surplus += r.diff_sale;
                (Qty::ZERO, Amount::ZERO, r.diff_qty, r.diff_sale)
            };
            let q = |x: Qty| {
                if store.item_accounting {
                    format::qty_or_blank(x)
                } else {
                    String::new()
                }
            };
            t.row(vec![
                n.to_string(),
                item.name,
                if store.item_accounting {
                    format::price(r.price)
                } else {
                    String::new()
                },
                q(r.qty_book),
                format::amount(r.sale_book),
                // saturate: a row not counted yet prints zero actual quantity
                q(r.qty_actual.unwrap_or_default()),
                // saturate: a row not counted yet prints its book value (no difference)
                format::amount(r.sale_actual.unwrap_or(r.sale_book)),
                q(sq),
                amount_cell(ss),
                q(pq),
                amount_cell(ps),
            ]);
        }
        t.bold_row(vec![
            String::new(),
            "Разом".into(),
            String::new(),
            String::new(),
            String::new(),
            String::new(),
            String::new(),
            String::new(),
            amount_cell(short),
            String::new(),
            amount_cell(surplus),
        ]);
        t.fit_width(data::LANDSCAPE_WIDTH_MM);
        let mvo = store_mvo(ctx, &store, doc.date)?;
        let mut form = Form::new(data::document_frame(ctx, doc, title), org.clone(), title);
        form.subtitle = Some("товари в магазині (у цінах продажу)".into());
        form.number = Some(doc.number.clone());
        form.date = Some(format::date_long(doc.date));
        form.info = info(&[
            ("Магазин", store_text(&store)),
            (
                "Матеріально відповідальна особа",
                PersonLine::of(mvo.as_ref()).to_string(),
            ),
        ]);
        form.sections = vec![section(
            None,
            &t,
            vec![
                line("Нестача в цінах продажу", format::amount(short)),
                line("Лишок у цінах продажу", format::amount(surplus)),
            ],
        )];
        form.signatures = vec![
            data::signature(
                "Бухгалтер",
                "Бухгалтер",
                &engine::kernel::SignatoryName::BLANK,
            ),
            data::signatory_signature("Матеріально відповідальна особа", mvo.as_ref()),
        ];
        source(
            DOC_TEMPLATE,
            &form.landscape(),
            data::document_file_name("Звіряльна відомість", doc),
        )
    }
}
