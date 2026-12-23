//! «Накладна на внутрішнє переміщення», the default print form of «Переміщення товарів»
//! (`inventory.stock_transfer`).
//!
//! Mandatory details (Art. 9 of Law 996-XIV): the title, number and date, the organization, the
//! sending and receiving warehouses with their materially responsible persons, the goods with item
//! numbers, units, quantities, cost per unit and amounts, the total and the total in words, and the
//! positions and names of the persons who authorized, handed over and received the goods, with
//! places to sign. The columns follow the internal transfer waybill for materials (типова форма
//! № М-11, наказ Мінстату України від 21.06.1996 № 193): item number, unit, quantity, price and
//! amount. Goods move at cost, so the amounts carry no VAT.

use engine::prelude::*;
use engine::typed::{FieldSet, Kind};
use print::correspondence::Correspondence;
use print::data::{self, Col, Frame, Signature, Table};
use print::{format, words};
use serde::Serialize;

use crate::documents::stock_transfer::{StockTransfer, StockTransferHeader, StockTransferTables};
use crate::print::common::{
    document, item_text, qty_with_words, source, unit_price, warehouse_text,
};

/// Code of the form.
pub const TRANSFER_WAYBILL: &str = "inventory.transfer_waybill";

const TITLE: &str = "Накладна на внутрішнє переміщення";
const TEMPLATE: &str = include_str!("../../../../templates/transfer_waybill.typ");

/// «Накладна на внутрішнє переміщення».
pub struct TransferWaybill;

/// The data of the form (`templates/transfer_waybill.typ`).
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct TransferWaybillData<'a> {
    frame: Frame,
    title: &'static str,
    number: &'a str,
    date: String,
    org: &'a Party,
    from: String,
    to: String,
    accounts: Correspondence,
    lines: Table,
    count: usize,
    total_qty: String,
    totals: Vec<(&'static str, String)>,
    words: String,
    signatures: Vec<Signature>,
    comment: &'a str,
}

impl PrintForm for TransferWaybill {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(TRANSFER_WAYBILL, TITLE)
            .document(StockTransfer::CODE)
            .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let doc = document(input, TITLE)?;
        let org = ctx.organization(&doc.org, doc.date)?;
        let h = StockTransferHeader::read_draft(&doc.header).strict()?;
        let from = warehouse_text(ctx, h.warehouse_from, doc.date)?;
        let to = warehouse_text(ctx, h.warehouse_to, doc.date)?;
        let rows = doc.table_draft(StockTransferTables::F.goods).strict()?;
        let costs = rows
            .iter()
            // The cost column of the type: the rows of a posted document are read with the cost of
            // its entries, those of a draft with the estimate of its fill.
            // saturate: a blank estimate of a draft prints as zero, as the form shows it
            .map(|r| r.amount.unwrap_or_default())
            .collect::<Vec<Amount>>();

        let mut table = Table::new(vec![
            Col::center("№"),
            Col::text("Найменування", 1),
            Col::center("Номенкл. номер"),
            Col::center("Од. вим."),
            Col::number("Кількість"),
            Col::number("Ціна, грн"),
            Col::number("Сума, грн"),
        ]);
        let mut total = Amount::ZERO;
        let mut total_qty = Qty::ZERO;
        for (i, (row, cost)) in rows.iter().zip(costs).enumerate() {
            let item = item_text(ctx, row.item)?;
            // saturate: a blank quantity of a draft prints as zero, as the form shows it
            let qty = row.qty.unwrap_or_default();
            total += cost;
            total_qty += qty;
            table.row(vec![
                (i + 1).to_string(),
                item.name,
                item.code,
                item.unit,
                format::qty(qty),
                format::price(unit_price(cost, qty)),
                format::amount(cost),
            ]);
        }
        table.fit_width(data::PORTRAIT_WIDTH_MM);

        let data = TransferWaybillData {
            frame: Frame::document(ctx, doc, TITLE),
            title: TITLE,
            number: &doc.number,
            date: format::date_long(doc.date),
            org: &org,
            from: from.with_responsible(),
            to: to.with_responsible(),
            // Takes the accounts of the stock moved (201 for materials, 26 for products, 281 for
            // goods) from the entries (Закон № 996-XIV ст. 9 ч. 2).
            accounts: Correspondence::document(ctx, doc)?,
            lines: table,
            count: rows.len(),
            total_qty: qty_with_words(total_qty),
            totals: vec![("Усього", format::amount(total))],
            words: words::words_uah(total),
            signatures: vec![
                Signature::new("Відпуск дозволив", "Директор", &org.director_name),
                Signature::of("Відпустив (здав)", from.responsible.as_ref()),
                Signature::of("Отримав (прийняв)", to.responsible.as_ref()),
            ],
            comment: &doc.comment,
        };
        source(TEMPLATE, &data, data::document_file_name(TITLE, doc))
    }
}
