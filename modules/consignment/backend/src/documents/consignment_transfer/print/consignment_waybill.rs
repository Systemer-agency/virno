//! «Накладна на передачу товарів на комісію» (`consignment.waybill`), the print form of «Передача
//! на комісію»: the committent and the commission agent, the contract of commission, the warehouse,
//! the goods at the prices of the contract (ЦКУ ст. 1012 ч. 3) with VAT, the total in words,
//! «Відпустив» / «Отримав» (ст. 9 Закону № 996-XIV; МР № 2 п. 3.14: an issue of stock for sale is
//! drawn up by a waybill). The cost is an internal valuation and is not printed.

use engine::prelude::*;
use engine::typed::{Kind, TypedRow};
use print::{format, words};

use crate::documents::codes::ConsignmentTransfer;
use crate::documents::consignment_transfer::{
    ConsignmentTransferHeader, ConsignmentTransferTables, TransferLine,
};
use crate::documents::lines::priced_table;
use crate::print::common::{
    Form, contract_text, counterparty, document, our_signature, their_signature, warehouse_text,
};

/// Code of the form.
pub const CONSIGNMENT_WAYBILL: &str = "consignment.waybill";

const TITLE: &str = "Накладна на передачу товарів на комісію";
const TEMPLATE: &str = include_str!("../../../../templates/consignment_waybill.typ");

/// «Накладна на передачу товарів на комісію».
pub struct ConsignmentWaybill;

impl PrintForm for ConsignmentWaybill {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(CONSIGNMENT_WAYBILL, TITLE)
            .document(ConsignmentTransfer::CODE)
            .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let doc = document(input, TITLE)?;
        let org = ctx.organization(&doc.org, doc.date)?;
        let payer = ctx.is_vat_payer(&doc.org, doc.date)?;
        let f = ConsignmentTransferHeader::F;
        let (table, total, vat) = priced_table(
            ctx,
            doc,
            ConsignmentTransferTables::F.goods,
            TransferLine::F.price,
            f.contract,
            payer,
        )?;
        let mut totals = vec![("Разом".to_string(), format::amount(total))];
        if payer {
            totals.push(("у т. ч. ПДВ".to_string(), format::amount(vat)));
        }
        let form = Form {
            title: TITLE.into(),
            parties: vec![
                ("Комітент".into(), Some(org.clone())),
                (
                    "Комісіонер".into(),
                    counterparty(ctx, doc, doc.header.read(f.counterparty)?)?,
                ),
            ],
            info: vec![
                (
                    "Договір комісії".into(),
                    contract_text(ctx, doc.header.read(f.contract)?)?,
                ),
                (
                    "Склад".into(),
                    warehouse_text(ctx, doc.header.read(f.warehouse)?)?,
                ),
            ],
            sections: vec![(String::new(), table)],
            totals,
            words: words::words_uah(total),
            vat_words: if payer {
                words::vat_words_uah(vat)
            } else {
                String::new()
            },
            signatures: vec![
                our_signature("Відпустив (комітент)", &org),
                their_signature("Отримав (комісіонер)"),
            ],
            ..Default::default()
        };
        form.source(ctx, doc, TEMPLATE)
    }
}
