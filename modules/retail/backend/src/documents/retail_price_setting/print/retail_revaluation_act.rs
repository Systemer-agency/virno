//! «Акт переоцінки товарів» `retail.revaluation_act` of `retail.price_setting`.

use engine::prelude::*;
use print::correspondence::Correspondence;
use print::data::{self, Col, Table};
use print::format;

use crate::documents::codes::RETAIL_PRICE_SETTING;
use crate::documents::retail_price_setting::PriceSettingTables;
use crate::documents::retail_price_setting::revaluations;
use crate::model::policy::RetailPolicy;
use crate::print::common::{
    DOC_TEMPLATE, Form, Summary, amount_cell, approval, document, entry_line, info, item_text,
    section, source, store_mvo, store_of, store_text,
};
use print::data::PersonLine;

/// Code of «Акт переоцінки товарів».
pub const REVALUATION_ACT: &str = "retail.revaluation_act";

/// «Акт переоцінки товарів» (`retail.price_setting`): the commission (three people) and the
/// materially responsible person sign it.
pub struct RevaluationAct;

impl PrintForm for RevaluationAct {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(REVALUATION_ACT, "Акт переоцінки товарів")
            .document(RETAIL_PRICE_SETTING)
            .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let title = "Акт переоцінки товарів";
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
            Col::number("Стара ціна"),
            Col::number("Нова ціна"),
            Col::number("Сума за старими цінами"),
            Col::number("Сума за новими цінами"),
            Col::number("Дооцінка"),
            Col::number("Уцінка"),
        ]);
        t.numbers = true;
        let (mut up, mut down, mut old, mut new, mut writedown) = (
            Amount::ZERO,
            Amount::ZERO,
            Amount::ZERO,
            Amount::ZERO,
            Amount::ZERO,
        );
        for (i, l) in revaluations(ctx, doc, &store, &policy)?.iter().enumerate() {
            let item = item_text(ctx, l.item)?;
            old += l.old_sale;
            new += l.new_sale;
            writedown += l.writedown;
            let (u, d) = if l.diff.is_positive() {
                (l.diff, Amount::ZERO)
            } else {
                (Amount::ZERO, -l.diff)
            };
            up += u;
            down += d;
            t.row(vec![
                (i + 1).to_string(),
                item.name,
                item.unit,
                format::qty_or_blank(l.qty),
                if store.item_accounting {
                    format::price(l.old_price)
                } else {
                    String::new()
                },
                if store.item_accounting {
                    format::price(l.new_price)
                } else {
                    String::new()
                },
                format::amount(l.old_sale),
                format::amount(l.new_sale),
                amount_cell(u),
                amount_cell(d),
            ]);
        }
        t.bold_row(vec![
            String::new(),
            "Разом".into(),
            String::new(),
            String::new(),
            String::new(),
            String::new(),
            format::amount(old),
            format::amount(new),
            amount_cell(up),
            amount_cell(down),
        ]);
        t.fit_width(data::LANDSCAPE_WIDTH_MM);
        let mvo = store_mvo(ctx, &store, doc.date)?;
        let commission = doc.table(PriceSettingTables::F.commission)?;
        let members = print::commission::members_of(ctx, &commission, doc.date)?;
        let mut signatures = print::commission::signatures(&members);
        signatures.push(data::signatory_signature(
            "Матеріально відповідальна особа",
            mvo.as_ref(),
        ));
        let entries = Correspondence::document(ctx, doc)?;
        let (goods, markup) = (
            engine::acc::GOODS_IN_RETAIL.code(),
            engine::acc::TRADE_MARKUP.code(),
        );
        let impairment = engine::acc::INVENTORY_IMPAIRMENT.code();
        let mut summary = vec![
            entry_line(&entries, "Дооцінка", goods, markup),
            entry_line(
                &entries,
                "Уцінка за рахунок торгової націнки",
                markup,
                goods,
            ),
        ];
        if entries.pairs().iter().any(|p| p.is(impairment, goods)) {
            summary.push(entry_line(
                &entries,
                "Уцінка нижче собівартості, НП(С)БО 9 п. 25",
                impairment,
                goods,
            ));
        }
        form.approval = Some(approval(&org));
        form.info = info(&[
            ("Магазин", store_text(&store)),
            (
                "Матеріально відповідальна особа",
                PersonLine::of(mvo.as_ref()).to_string(),
            ),
        ]);
        form.statement = Some(format!(
            "{} склала цей акт про переоцінку товарів з {}.",
            print::commission::opening(&members, mvo.as_ref(), ""),
            format::date(doc.date)
        ));
        form.sections = vec![section(None, &t, vec![])];
        form.summaries = Some(vec![Summary::new("Результат переоцінки", summary)]);
        form.signatures = signatures;
        source(
            DOC_TEMPLATE,
            &form.landscape(),
            data::document_file_name(title, doc),
        )
    }
}
