//! «Акт заліку пересортиці», the default print form of «Залік пересортиці»
//! (`inventory.regrading_offset`).
//!
//! Mandatory details (Art. 9 of Law 996-XIV; Положення № 879, розд. IV п. 5): the title, number and
//! date; the organization with the «ЗАТВЕРДЖУЮ» of its director; the warehouse and its materially
//! responsible person; the basis (the inventory list of the count); the commission; the pairs (the
//! short item and the surplus item, the quantity offset, the cost of the shortage, the value of the
//! surplus at the accounting price and the difference); the correspondence of the entries the
//! document books; and the signatures of the commission and of the responsible person.

use engine::prelude::*;
use engine::typed::{FieldSet, Kind};
use print::correspondence::Correspondence;
use print::data::{self, Col, Frame, PersonLine, Table};
use print::format;
use serde::Serialize;

use crate::documents::regrading_offset::{
    RegradingOffset, RegradingOffsetHeader, RegradingOffsetTables, base_count, count_figures,
};
use crate::print::common::{
    Approval, act_responsible, approval, count_basis, document, item_text, source, warehouse_text,
};

/// Code of the form.
pub const REGRADING_ACT: &str = "inventory.regrading_act";

const TITLE: &str = "Акт заліку пересортиці";
const TEMPLATE: &str = include_str!("../../../../templates/regrading_act.typ");

/// «Акт заліку пересортиці».
pub struct RegradingAct;

/// The data of the form (`templates/regrading_act.typ`).
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RegradingActData<'a> {
    frame: Frame,
    title: &'static str,
    number: &'a str,
    date: String,
    org: &'a Party,
    approval: Approval,
    warehouse: String,
    responsible: PersonLine,
    basis: String,
    opening: String,
    lines: Table,
    accounts: Correspondence,
    comment: &'a str,
    signatures: Vec<Value>,
}

impl PrintForm for RegradingAct {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(REGRADING_ACT, TITLE)
            .document(RegradingOffset::CODE)
            .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let doc = document(input, TITLE)?;
        let org = ctx.organization(&doc.org, doc.date)?;
        let h = RegradingOffsetHeader::read_draft(&doc.header).strict()?;
        let warehouse = warehouse_text(ctx, h.warehouse, doc.date)?;
        let basis = count_basis(ctx, doc)?;
        let responsible = act_responsible(ctx, &basis, &warehouse, doc.date)?;
        let members = print::commission::members_of(ctx, &basis.commission, doc.date)?;
        let figures = match base_count(ctx, doc)? {
            Some(count) => count_figures(ctx, &count)?,
            None => Default::default(),
        };
        let mut table = Table::new(vec![
            Col::center("№"),
            Col::text("Нестача: найменування", 2),
            Col::text("Надлишок: найменування", 2),
            Col::number("Кількість заліку"),
            Col::number("Ціна нестачі, грн"),
            Col::number("Ціна надлишку, грн"),
        ]);
        let rows = doc.table_draft(RegradingOffsetTables::F.pairs).strict()?;
        for (i, p) in rows.iter().enumerate() {
            let short = item_text(ctx, p.shortage_item)?;
            let over = item_text(ctx, p.surplus_item)?;
            let price = |item: Option<engine::typed::Ref<engine::kinds::Item>>| {
                item.and_then(|it| figures.get(&it))
                    // saturate: an item missing from the count prints no price
                    .map_or(String::new(), |f| format::price(f.price))
            };
            table.row(vec![
                (i + 1).to_string(),
                short.name,
                over.name,
                // saturate: a blank quantity of a draft prints as zero
                format::qty(p.qty.unwrap_or_default()),
                price(p.shortage_item),
                price(p.surplus_item),
            ]);
        }
        table.fit_width(data::PORTRAIT_WIDTH_MM);
        let accounts = Correspondence::document(ctx, doc)?;
        let mut signatures = print::commission::signatures(&members);
        signatures.push(data::signatory_signature(
            "Матеріально відповідальна особа",
            responsible.as_ref(),
        ));
        let data = RegradingActData {
            frame: Frame::document(ctx, doc, TITLE),
            title: TITLE,
            number: &doc.number,
            date: format::date_long(doc.date),
            org: &org,
            approval: approval(&org),
            warehouse: warehouse.with_address(),
            opening: format!(
                "{} склала цей акт про те, що лишки й нестачі наведених нижче запасів однакового найменування, які виникли внаслідок пересортиці в однієї матеріально відповідальної особи за один період, зараховано в тотожній кількості (Положення № 879, розд. IV п. 5).",
                print::commission::opening(&members, responsible.as_ref(), "")
            ),
            responsible: PersonLine::of(responsible.as_ref()),
            basis: basis.text,
            lines: table,
            accounts,
            comment: &doc.comment,
            signatures,
        };
        source(TEMPLATE, &data, data::document_file_name(TITLE, doc))
    }
}
