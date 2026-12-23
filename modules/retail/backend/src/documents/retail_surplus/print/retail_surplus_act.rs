//! «Акт оприбуткування лишків товарів» `retail.surplus_act` of `retail.surplus`.

use engine::prelude::*;
use print::correspondence::Correspondence;
use print::data::{self, Col, Table};
use print::{format, words};

use crate::documents::codes::RETAIL_SURPLUS;
use crate::documents::retail_inventory::count_commission;
use crate::documents::retail_surplus::SurplusHeader;
use crate::documents::retail_surplus::surplus_lines;
use crate::model::policy::RetailPolicy;
use crate::print::common::{
    DOC_TEMPLATE, Form, Summary, approval, document, entry_line, info, item_text, section, source,
    store_mvo, store_of, store_text,
};
use engine::typed::FieldSet;
use print::data::PersonLine;

/// Code of «Акт оприбуткування лишків товарів».
pub const SURPLUS_ACT: &str = "retail.surplus_act";

/// «Акт оприбуткування лишків товарів» (`retail.surplus`).
pub struct SurplusAct;

impl PrintForm for SurplusAct {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(SURPLUS_ACT, "Акт оприбуткування лишків товарів")
            .document(RETAIL_SURPLUS)
            .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let title = "Акт оприбуткування лишків товарів";
        let doc = document(input, title)?;
        let store = store_of(ctx, doc)?;
        let policy = RetailPolicy::for_org(ctx, &doc.org, doc.date)?;
        let mut form = Form::document(ctx, doc, title)?;
        let org = form.org.clone();
        let mut t = Table::new(vec![
            Col::center("№"),
            Col::text("Товар", 2),
            Col::center("Од."),
            Col::number("Кількість"),
            Col::number("Сума в цінах продажу"),
            Col::number("Справедлива вартість"),
            Col::number("Торгова націнка"),
        ]);
        t.numbers = true;
        let (mut s, mut f) = (Amount::ZERO, Amount::ZERO);
        for (i, l) in surplus_lines(ctx, doc, &store, &policy)?.iter().enumerate() {
            let item = item_text(ctx, l.item)?;
            s += l.sale;
            f += l.fair_value;
            t.row(vec![
                (i + 1).to_string(),
                item.name,
                item.unit,
                format::qty_or_blank(l.qty),
                format::amount(l.sale),
                format::amount(l.fair_value),
                format::amount(l.sale - l.fair_value),
            ]);
        }
        t.bold_row(vec![
            String::new(),
            "Разом".into(),
            String::new(),
            String::new(),
            format::amount(s),
            format::amount(f),
            format::amount(s - f),
        ]);
        t.fit_width(data::PORTRAIT_WIDTH_MM);
        let mvo = store_mvo(ctx, &store, doc.date)?;
        let inventory = SurplusHeader::read_draft(&doc.header).strict()?.inventory;
        let commission = count_commission(ctx, inventory.map(|l| l.id()))?;
        let members = print::commission::members_of(ctx, &commission, doc.date)?;
        let mut signatures = print::commission::signatures(&members);
        signatures.push(data::signatory_signature(
            "Матеріально відповідальна особа",
            mvo.as_ref(),
        ));
        form.approval = Some(approval(&org));
        form.info = info(&[
            ("Магазин", store_text(&store)),
            (
                "Матеріально відповідальна особа",
                PersonLine::of(mvo.as_ref()).to_string(),
            ),
        ]);
        form.statement = Some(format!(
            "{} склала цей акт про оприбуткування лишків товарів, виявлених під час інвентаризації.",
            print::commission::opening(&members, mvo.as_ref(), "")
        ));
        form.sections = vec![section(None, &t, vec![])];
        form.words = Some(words::words_uah(s));
        form.words_label = Some("Усього оприбутковано в цінах продажу".into());
        let entries = Correspondence::document(ctx, doc)?;
        let goods = engine::acc::GOODS_IN_RETAIL.code();
        form.summaries = Some(vec![Summary::new(
            "Відображення в обліку",
            vec![
                entry_line(
                    &entries,
                    "Інші доходи від операційної діяльності",
                    goods,
                    engine::acc::OTHER_OPERATING_INCOME_ITEMS.code(),
                ),
                entry_line(
                    &entries,
                    "Торгова націнка",
                    goods,
                    engine::acc::TRADE_MARKUP.code(),
                ),
            ],
        )]);
        form.signatures = signatures;
        source(DOC_TEMPLATE, &form, data::document_file_name(title, doc))
    }
}
