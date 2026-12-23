//! «Акт уцінки запасів», the default print form of «Уцінка запасів до чистої вартості реалізації»
//! (`inventory.writedown`).
//!
//! There is no approved standard form, so the act carries the mandatory details of a primary
//! document (ст. 9 Закону № 996-XIV, п. 2.3 Положення про документальне забезпечення записів у
//! бухгалтерському обліку, наказ Мінфіну від 24.05.1995 № 88): the title, number and date; the
//! organization with the «ЗАТВЕРДЖУЮ» of its director; the warehouse and its materially responsible
//! person; the basis (the order and the sources of prices); the content of the operation, which is
//! inventories brought to the lower of cost and net realisable value on the balance sheet date
//! (П(С)БО 9 «Запаси», п. 24–28); the goods with item numbers, units, quantities, the carrying
//! amount, the NRV, the write-down and the restoration; the totals in figures and words; the
//! accounting entries (Dt 946 Ct the stock account; Dt the stock account Ct 71x); and the
//! signatures of the commission and of the responsible person. The amounts are those of the
//! `inventory.costing` calculator (for a draft, an estimate printed with the «НЕ ПРОВЕДЕНО»
//! watermark).

use engine::prelude::*;
use engine::typed::{FieldSet, Kind};
use print::correspondence::Correspondence;
use print::data::{self, Col, Frame, PersonLine, Table};
use print::{format, words};
use serde::Serialize;

use crate::documents::inventory_writedown::{
    InventoryWritedown, WritedownHeader, WritedownTables, row_effects,
};
use crate::print::common::{
    Approval, approval, document, item_text, source, unit_price, warehouse_text,
};

/// Code of the form.
pub const WRITEDOWN_ACT: &str = "inventory.writedown_act";

const TITLE: &str = "Акт уцінки запасів до чистої вартості реалізації";
const TEMPLATE: &str = include_str!("../../../../templates/writedown_act.typ");

/// «Акт уцінки запасів до чистої вартості реалізації».
pub struct WritedownAct;

/// The data of the form (`templates/writedown_act.typ`).
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct WritedownActData<'a> {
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
    count: usize,
    totals: [(&'static str, String); 4],
    words: String,
    restoration_words: Option<String>,
    entries: Vec<(String, String)>,
    conclusion: &'a str,
    signatures: Vec<Value>,
}

impl PrintForm for WritedownAct {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(WRITEDOWN_ACT, TITLE)
            .document(InventoryWritedown::CODE)
            .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let doc = document(input, TITLE)?;
        let org = ctx.organization(&doc.org, doc.date)?;
        let h = WritedownHeader::read_draft(&doc.header).strict()?;
        let warehouse = warehouse_text(ctx, h.warehouse, doc.date)?;
        let responsible = warehouse.responsible.clone();
        let commission = doc.table(WritedownTables::F.commission)?;
        let members = print::commission::members_of(ctx, &commission, doc.date)?;
        let effects = row_effects(ctx, doc)?;

        let mut table = Table::new(vec![
            Col::center("№"),
            Col::text("Найменування", 2),
            Col::center("Номенкл. номер"),
            Col::center("Од. вим."),
            Col::number("Кількість"),
            Col::number("Балансова вартість од., грн"),
            Col::number("Балансова вартість, грн"),
            Col::number("ЧВР од., грн"),
            Col::number("ЧВР, грн"),
            Col::number("Уцінка, грн"),
            Col::number("Відновлення, грн"),
        ]);
        let (mut carrying, mut nrv_total, mut down, mut up) =
            (Amount::ZERO, Amount::ZERO, Amount::ZERO, Amount::ZERO);
        let rows = doc.table_draft(WritedownTables::F.goods).strict()?;
        for (i, (row, effect)) in rows.iter().zip(effects).enumerate() {
            let item = item_text(ctx, row.item)?;
            // saturate: a blank field of a draft prints as zero, as the form shows it
            let qty = row.qty.unwrap_or_default();
            // saturate: a blank net realisable value of a draft prints as zero, as the form shows it
            let nrv = row.nrv_price.unwrap_or_default();
            // saturate: a row of a draft without its estimate (no item yet) prints zero effect
            let e = effect.unwrap_or_default();
            let nrv_amount = nrv * qty;
            carrying += e.carrying;
            nrv_total += nrv_amount;
            down += e.writedown;
            up += e.restoration;
            table.row(vec![
                (i + 1).to_string(),
                item.name,
                item.code,
                item.unit,
                format::qty(qty),
                format::price(unit_price(e.carrying, qty)),
                format::amount(e.carrying),
                format::price(nrv),
                format::amount(nrv_amount),
                format::amount(e.writedown),
                format::amount(e.restoration),
            ]);
        }
        table.fit_width(data::LANDSCAPE_WIDTH_MM);

        // Takes the write-down (Дт 946 Кт the stock account) and the restoration within the earlier
        // write-down (Дт the stock account Кт 71x) from the entries of the document.
        let entries = Correspondence::document(ctx, doc)?.rows();
        let mut signatures = print::commission::signatures(&members);
        if responsible.is_some() {
            signatures.push(data::signatory_signature(
                "Матеріально відповідальна особа",
                responsible.as_ref(),
            ));
        }
        // Eleven columns: a landscape page.
        let data = WritedownActData {
            frame: Frame::document(ctx, doc, TITLE).landscape(true),
            title: TITLE,
            number: &doc.number,
            date: format::date_long(doc.date),
            org: &org,
            approval: approval(&org),
            warehouse: warehouse.with_address(),
            // saturate: with no basis entered, the act prints a blank basis
            basis: h.basis.unwrap_or_default(),
            opening: format!(
                "{} провела оцінку запасів за чистою вартістю реалізації станом на {} і встановила, що наведені нижче запаси відображаються в балансі за меншою з двох оцінок — первісною вартістю або чистою вартістю реалізації (НП(С)БО 9 «Запаси», п. 24–28).",
                print::commission::opening(&members, responsible.as_ref(), ""),
                format::date_long(doc.date)
            ),
            responsible: PersonLine::of(responsible.as_ref()),
            lines: table,
            count: rows.len(),
            totals: [
                ("Балансова вартість", format::amount(carrying)),
                ("Чиста вартість реалізації", format::amount(nrv_total)),
                ("Уцінка", format::amount(down)),
                ("Відновлення", format::amount(up)),
            ],
            words: words::words_uah(down),
            restoration_words: up.is_positive().then(|| words::words_uah(up)),
            entries,
            conclusion: &doc.comment,
            signatures,
        };
        source(TEMPLATE, &data, data::document_file_name(TITLE, doc))
    }
}
