//! «Акт заліку пересортиці товарів» `retail.regrading_act` of `retail.regrading_offset`
//! (Положення № 879, розд. IV п. 5: the offset is formalized by the commission of the count).

use engine::prelude::*;
use print::correspondence::Correspondence;
use print::data::{self, Col, Table};
use print::{format, words};

use crate::documents::codes::RETAIL_REGRADING_OFFSET;
use crate::documents::retail_inventory::InventoryTables;
use crate::documents::retail_regrading_offset::{OffsetHeader, offset_lines};
use crate::model::policy::RetailPolicy;
use crate::print::common::{
    DOC_TEMPLATE, Form, Summary, approval, document, entry_line, info, item_text, section, source,
    store_mvo, store_of, store_text,
};
use engine::typed::FieldSet;
use print::data::PersonLine;

/// Code of «Акт заліку пересортиці товарів».
pub const REGRADING_ACT: &str = "retail.regrading_act";

/// «Акт заліку пересортиці товарів» (`retail.regrading_offset`).
pub struct RegradingAct;

impl PrintForm for RegradingAct {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(REGRADING_ACT, "Акт заліку пересортиці товарів")
            .document(RETAIL_REGRADING_OFFSET)
            .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let title = "Акт заліку пересортиці товарів";
        let doc = document(input, title)?;
        let store = store_of(ctx, doc)?;
        let policy = RetailPolicy::for_org(ctx, &doc.org, doc.date)?;
        let mut form = Form::document(ctx, doc, title)?;
        let org = form.org.clone();
        let mut t = Table::new(vec![
            Col::center("№"),
            Col::text("Нестача: товар", 2),
            Col::text("Надлишок: товар", 2),
            Col::center("Од."),
            Col::number("Кількість"),
            Col::number("Нестача в цінах продажу"),
            Col::number("Надлишок у цінах продажу"),
            Col::number("Зараховано"),
            Col::number("Різниця"),
        ]);
        t.numbers = true;
        let (mut offset, mut short_cost, mut short_markup, mut over_fair, mut over_markup) = (
            Amount::ZERO,
            Amount::ZERO,
            Amount::ZERO,
            Amount::ZERO,
            Amount::ZERO,
        );
        for (i, l) in offset_lines(ctx, doc, &store, &policy)?.iter().enumerate() {
            let a = item_text(ctx, Some(l.shortage_item))?;
            let b = item_text(ctx, Some(l.surplus_item))?;
            offset += l.offset;
            if l.difference().is_negative() {
                short_cost += l.rest();
                short_markup += l.markup;
            } else if l.difference().is_positive() {
                over_fair += l.rest();
                over_markup += l.markup;
            }
            t.row(vec![
                (i + 1).to_string(),
                a.name,
                b.name,
                a.unit,
                format::qty_or_blank(l.qty),
                format::amount(l.shortage_sale),
                format::amount(l.surplus_sale),
                format::amount(l.offset),
                format::amount(l.difference()),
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
            format::amount(offset),
            String::new(),
        ]);
        t.fit_width(data::PORTRAIT_WIDTH_MM);
        let mvo = store_mvo(ctx, &store, doc.date)?;
        let count = match OffsetHeader::read_draft(&doc.header).strict()?.inventory {
            Some(id) => ctx.document_opt(&id.id())?,
            None => None,
        };
        let commission = match &count {
            Some(c) => c.table(InventoryTables::F.commission)?,
            None => Vec::new(),
        };
        let members = print::commission::members_of(ctx, &commission, doc.date)?;
        let mut signatures = print::commission::signatures(&members);
        signatures.push(data::signatory_signature(
            "Матеріально відповідальна особа",
            mvo.as_ref(),
        ));
        form.approval = Some(approval(&org));
        let mut rows = vec![
            ("Магазин", store_text(&store)),
            (
                "Матеріально відповідальна особа",
                PersonLine::of(mvo.as_ref()).to_string(),
            ),
        ];
        if let Some(c) = &count {
            rows.push((
                "Інвентаризація",
                format!("№ {} від {}", c.number, kernel::format_date_ua(c.date)),
            ));
        }
        form.info = info(&rows);
        form.statement = Some(format!(
            "{} склала цей акт про взаємний залік лишків і нестач товарів однакового найменування внаслідок пересортиці, виявлених під час інвентаризації, у тотожній кількості (Положення про інвентаризацію активів та зобов'язань, розд. IV п. 5). Норми природного убутку застосовуються лише до нестачі, що лишилась після заліку.",
            print::commission::opening(&members, mvo.as_ref(), "")
        ));
        form.sections = vec![section(None, &t, vec![])];
        form.words = Some(words::words_uah(offset));
        form.words_label = Some("Усього зараховано в цінах продажу".into());
        let entries = Correspondence::document(ctx, doc)?;
        let goods = engine::acc::GOODS_IN_RETAIL.code();
        let markup = engine::acc::TRADE_MARKUP.code();
        form.summaries = Some(vec![Summary::new(
            "Відображення в обліку",
            vec![
                entry_line(&entries, "Залік пересортиці", goods, goods),
                entry_line(
                    &entries,
                    "Нестача понад вартість лишку без винних, собівартість",
                    engine::acc::SHORTAGES_AND_SPOILAGE.code(),
                    goods,
                ),
                entry_line(&entries, "Торгова націнка на нестачу", markup, goods),
                entry_line(
                    &entries,
                    "Лишок понад вартість нестачі",
                    goods,
                    engine::acc::OTHER_OPERATING_INCOME_ITEMS.code(),
                ),
                entry_line(&entries, "Торгова націнка на лишок", goods, markup),
            ],
        )]);
        form.signatures = signatures;
        source(DOC_TEMPLATE, &form, data::document_file_name(title, doc))
    }
}
