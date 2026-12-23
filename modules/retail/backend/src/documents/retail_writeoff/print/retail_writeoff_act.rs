//! «Акт про списання товарів (нестача, природний убуток)» `retail.writeoff_act` of
//! `retail.writeoff` with the calculation of the natural loss by the norms.

use engine::prelude::*;
use print::correspondence::Correspondence;
use print::data::{self, Col, Table};
use print::{format, words};

use crate::documents::codes::RETAIL_WRITEOFF;
use crate::documents::retail_inventory::count_commission;
use crate::documents::retail_writeoff::{LossKind, WriteoffHeader, WriteoffTables, off_lines};
use crate::model::policy::RetailPolicy;
use crate::print::common::{
    DOC_TEMPLATE, Form, Line, Section, Summary, approval, document, entry_line, info, item_text,
    section, source, store_mvo, store_of, store_text,
};
use engine::typed::FieldSet;
use print::data::PersonLine;

/// Code of «Акт про списання товарів».
pub const WRITEOFF_ACT: &str = "retail.writeoff_act";

/// «Акт про списання товарів (нестача, природний убуток)» (`retail.writeoff`)
/// with the calculation of the natural loss by the norms.
pub struct WriteoffAct;

impl PrintForm for WriteoffAct {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(
            WRITEOFF_ACT,
            "Акт про списання товарів (нестача, природний убуток)",
        )
        .document(RETAIL_WRITEOFF)
        .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let title = "Акт про списання товарів";
        let doc = document(input, title)?;
        let store = store_of(ctx, doc)?;
        let policy = RetailPolicy::for_org(ctx, &doc.org, doc.date)?;
        let mut form = Form::document(ctx, doc, title)?;
        let org = form.org.clone();
        let lines = off_lines(ctx, doc, &store, &policy)?;
        let mut t = Table::new(vec![
            Col::center("№"),
            Col::text("Товар", 2),
            Col::center("Од."),
            Col::number("Кількість"),
            Col::number("Сума в цінах продажу"),
            Col::number("Торгова націнка"),
            Col::number("Собівартість"),
            Col::text("Вид списання", 1),
        ]);
        t.numbers = true;
        let (mut s, mut m, mut c) = (Amount::ZERO, Amount::ZERO, Amount::ZERO);
        let mut recovery: Vec<Line> = Vec::new();
        for (i, l) in lines.iter().enumerate() {
            let item = item_text(ctx, l.item)?;
            s += l.sale;
            m += l.markup;
            c += l.cost;
            let kind = l.kind.label();
            t.row(vec![
                (i + 1).to_string(),
                item.name,
                item.unit,
                format::qty_or_blank(l.qty),
                format::amount(l.sale),
                format::amount(l.markup),
                format::amount(l.cost),
                kind.to_string(),
            ]);
            if l.kind == LossKind::Culpable
                && let Some(p) = l.person
            {
                recovery.push((
                    ctx.repr(&p.to_string())?,
                    format!(
                        "{} грн ({})",
                        format::amount(l.recovery),
                        words::words_uah(l.recovery)
                    ),
                ));
            }
        }
        t.bold_row(vec![
            String::new(),
            "Разом".into(),
            String::new(),
            String::new(),
            format::amount(s),
            format::amount(m),
            format::amount(c),
            String::new(),
        ]);
        t.fit_width(data::LANDSCAPE_WIDTH_MM);
        let mut sections = vec![section(Some("Товари, що списуються"), &t, vec![])];
        let calc = doc.table_draft(WriteoffTables::F.natural_loss).strict()?;
        if !calc.is_empty() {
            let mut n = Table::new(vec![
                Col::text("Група товарів (норма)", 2),
                Col::number("Норма, %"),
                Col::number("Товарооборот"),
                Col::number("Природний убуток за нормою"),
                Col::number("Фактична нестача"),
                Col::number("Списано раніше за цією інвентаризацією"),
                Col::number("Списано в межах норми"),
                Col::number("Понад норму"),
            ]);
            for r in calc {
                // saturate: a group without a shortage prints zero
                let shortage = r.shortage_of_group.unwrap_or_default();
                // saturate: a group without the applied norm prints zero
                let applied = r.applied.unwrap_or_default();
                let norm = match r.norm {
                    Some(id) => ctx.repr(&id.to_string())?,
                    None => String::new(),
                };
                n.row(vec![
                    norm,
                    // saturate: a group without a percent prints zero
                    format::decimal(r.percent.unwrap_or_default().value(), 2, 4),
                    // saturate: a group without a turnover prints zero
                    format::amount(r.turnover.unwrap_or_default()),
                    // saturate: a group without the allowed loss prints zero
                    format::amount(r.allowed.unwrap_or_default()),
                    format::amount(shortage),
                    // saturate: a group used nowhere else prints blank
                    format::amount_or_blank(r.used_elsewhere.unwrap_or_default()),
                    format::amount(applied),
                    format::amount(shortage - applied),
                ]);
            }
            n.fit_width(data::LANDSCAPE_WIDTH_MM);
            // A section without the key of the totals.
            sections.push(Section {
                title: Some(Some(
                    "Розрахунок природного убутку (наказ Мінторгу СРСР від 02.04.1987 № 88)".into(),
                )),
                table: n.to_json(),
                totals: None,
                note: Some("Норму застосовано до товарообороту між двома інвентаризаціями; природний убуток списано за собівартістю, різницю з роздрібною ціною — за рахунок торгової націнки (п. 5, 6 Інструкції).".into()),
            });
        }
        let h = WriteoffHeader::read_draft(&doc.header).strict()?;
        let inventory = match h.inventory {
            // saturate: a count that has no title (deleted) prints blank
            Some(id) => ctx.document_title(&id.id())?.unwrap_or_default(),
            None => String::new(),
        };
        let mvo = store_mvo(ctx, &store, doc.date)?;
        let commission = count_commission(ctx, h.inventory.map(|l| l.id()))?;
        let members = print::commission::members_of(ctx, &commission, doc.date)?;
        let mut signatures = print::commission::signatures(&members);
        signatures.push(data::signatory_signature(
            "Матеріально відповідальна особа",
            mvo.as_ref(),
        ));
        // saturate: a draft without a reason prints blank
        let reason = h.reason.map_or("", |r| r.label());
        let entries = Correspondence::document(ctx, doc)?;
        let goods = engine::acc::GOODS_IN_RETAIL.code();
        let mut summaries = vec![Summary::new(
            "Відображення в обліку",
            vec![
                entry_line(
                    &entries,
                    "Собівартість",
                    engine::acc::SHORTAGES_AND_SPOILAGE.code(),
                    goods,
                ),
                entry_line(
                    &entries,
                    "Торгова націнка",
                    engine::acc::TRADE_MARKUP.code(),
                    goods,
                ),
            ],
        )];
        if !recovery.is_empty() {
            recovery.push(entry_line(
                &entries,
                "Відображення в обліку",
                engine::acc::DAMAGES_RECEIVABLE.code(),
                engine::acc::WRITTEN_OFF_ASSETS_RECOVERED.code(),
            ));
            summaries.push(Summary::new(
                "Відшкодування збитку винною особою (постанова КМУ від 22.01.1996 № 116)",
                recovery,
            ));
        }
        form.approval = Some(approval(&org));
        form.info = info(&[
            ("Магазин", store_text(&store)),
            (
                "Матеріально відповідальна особа",
                PersonLine::of(mvo.as_ref()).to_string(),
            ),
            ("Причина", reason.to_string()),
            ("Підстава", inventory),
        ]);
        form.statement = Some(format!(
            "{} склала цей акт про те, що наведені нижче товари підлягають списанню.",
            print::commission::opening(&members, mvo.as_ref(), "")
        ));
        form.sections = sections;
        form.words = Some(words::words_uah(s));
        form.words_label = Some("Усього списано в цінах продажу".into());
        form.summaries = Some(summaries);
        form.conclusion = Some(doc.comment.clone());
        form.signatures = signatures;
        source(
            DOC_TEMPLATE,
            &form.landscape(),
            data::document_file_name(title, doc),
        )
    }
}
