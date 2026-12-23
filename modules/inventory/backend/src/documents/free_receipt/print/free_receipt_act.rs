//! «Акт приймання безоплатно отриманих запасів», the default print form of «Безоплатне отримання
//! запасів» (`inventory.free_receipt`).
//!
//! Mandatory details (ст. 9 Закону № 996-XIV; МР № 2 п. 3.5, the act of the receipt of stock): the
//! title, number and date; the organization with the «ЗАТВЕРДЖУЮ» of its director; the warehouse
//! and its materially responsible person; the donor and the supporting document; the goods with
//! item numbers, units, quantities, the fair value per unit and amounts; the total in figures and
//! words; the correspondence of the entries the document books (Дт 201 / 22 / 25 / 26 / 281 … Кт
//! 718); and the signatures «Передав» (the donor) and «Прийняв» (the responsible person).

use engine::prelude::*;
use engine::typed::{FieldSet, Kind};
use print::correspondence::Correspondence;
use print::data::{self, Col, Frame, PersonLine, Signature, Table};
use print::{format, words};
use serde::Serialize;

use crate::documents::free_receipt::{FreeReceipt, FreeReceiptHeader, FreeReceiptTables};
use crate::print::common::{Approval, approval, document, item_text, source, warehouse_text};

/// Code of the form.
pub const FREE_RECEIPT_ACT: &str = "inventory.free_receipt_act";

const TITLE: &str = "Акт приймання безоплатно отриманих запасів";
const TEMPLATE: &str = include_str!("../../../../templates/free_receipt_act.typ");

/// «Акт приймання безоплатно отриманих запасів».
pub struct FreeReceiptAct;

/// The data of the form (`templates/free_receipt_act.typ`).
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct FreeReceiptActData<'a> {
    frame: Frame,
    title: &'static str,
    number: &'a str,
    date: String,
    org: &'a Party,
    approval: Approval,
    warehouse: String,
    responsible: PersonLine,
    donor: String,
    basis: String,
    opening: String,
    lines: Table,
    count: usize,
    totals: Vec<(&'static str, String)>,
    words: String,
    accounts: Correspondence,
    comment: &'a str,
    signatures: Vec<Value>,
}

impl PrintForm for FreeReceiptAct {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(FREE_RECEIPT_ACT, TITLE)
            .document(FreeReceipt::CODE)
            .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let doc = document(input, TITLE)?;
        let org = ctx.organization(&doc.org, doc.date)?;
        let h = FreeReceiptHeader::read_draft(&doc.header).strict()?;
        let warehouse = warehouse_text(ctx, h.warehouse, doc.date)?;
        let donor = match h.donor {
            Some(r) => Some(ctx.party(&r.id(), doc.date)?),
            None => None,
        };
        let mut table = Table::new(vec![
            Col::center("№"),
            Col::text("Найменування", 2),
            Col::center("Номенкл. номер"),
            Col::center("Од. вим."),
            Col::number("Кількість"),
            Col::number("Справедлива вартість, грн"),
            Col::number("Сума, грн"),
        ]);
        let mut total = Amount::ZERO;
        let rows = doc.table_draft(FreeReceiptTables::F.goods).strict()?;
        for (i, row) in rows.iter().enumerate() {
            let item = item_text(ctx, row.item)?;
            // saturate: a blank quantity of a draft prints as zero
            let qty = row.qty.unwrap_or_default();
            // saturate: a blank price of a draft prints as zero
            let price = row.fair_value.unwrap_or_default();
            // Computes the same amount the posting books: price × qty rounded to kopecks.
            let amount = price * qty;
            total += amount;
            table.row(vec![
                (i + 1).to_string(),
                item.name,
                item.code,
                item.unit,
                format::qty(qty),
                format::price(price),
                format::amount(amount),
            ]);
        }
        table.fit_width(data::PORTRAIT_WIDTH_MM);

        let accounts = Correspondence::document(ctx, doc)?;
        let responsible = warehouse.responsible.clone();
        let signatures = vec![
            match &donor {
                Some(p) => Signature::head("Передав", p).to_json(),
                None => data::signature("Передав", "", &kernel::SignatoryName::BLANK),
            },
            data::signatory_signature("Прийняв", responsible.as_ref()),
        ];
        let data = FreeReceiptActData {
            frame: Frame::document(ctx, doc, TITLE),
            title: TITLE,
            number: &doc.number,
            date: format::date_long(doc.date),
            org: &org,
            approval: approval(&org),
            warehouse: warehouse.with_address(),
            responsible: PersonLine::of(responsible.as_ref()),
            donor: donor
                .as_ref()
                .map(|p| p.full_name.clone())
                // saturate: a draft without a donor prints a blank line to fill in by hand
                .unwrap_or_default(),
            // saturate: the supporting document is a header text field; if blank, it prints blank
            basis: h.supporting_document.unwrap_or_default(),
            opening: "Цим актом організація приймає безоплатно отримані від дарувальника запаси, наведені нижче, за справедливою вартістю на дату отримання (НП(С)БО 9 п. 12).".to_string(),
            lines: table,
            count: rows.len(),
            totals: vec![("Усього", format::amount(total))],
            words: words::words_uah(total),
            accounts,
            comment: &doc.comment,
            signatures,
        };
        source(TEMPLATE, &data, data::document_file_name(TITLE, doc))
    }
}
