//! «Акт приймання-передачі давальницької сировини» (`consignment.processing_transfer_act`), the
//! print form of «Передача в переробку»: the customer (замовник) and the processor (виконавець),
//! the contract, the warehouse, the materials with units, quantities, unit cost and amount,
//! «Передав (замовник)» / «Прийняв (переробник)» (ЦКУ ст. 840; ст. 9 Закону № 996-XIV).

use engine::prelude::*;
use engine::typed::{Kind, TypedRow};
use print::{format, words};

use crate::documents::codes::ProcessingTransfer;
use crate::documents::lines::cost_table;
use crate::documents::processing_transfer::{ProcessingTransferHeader, ProcessingTransferTables};
use crate::print::common::{
    Form, contract_text, counterparty, document, our_signature, their_signature, warehouse_text,
};

/// Code of the form.
pub const PROCESSING_TRANSFER_ACT: &str = "consignment.processing_transfer_act";

const TITLE: &str = "Акт приймання-передачі давальницької сировини";
const TEMPLATE: &str = include_str!("../../../../templates/processing_transfer_act.typ");

/// «Акт приймання-передачі давальницької сировини».
pub struct ProcessingTransferAct;

impl PrintForm for ProcessingTransferAct {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(PROCESSING_TRANSFER_ACT, TITLE)
            .document(ProcessingTransfer::CODE)
            .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let doc = document(input, TITLE)?;
        let org = ctx.organization(&doc.org, doc.date)?;
        let f = ProcessingTransferHeader::F;
        let (table, total) = cost_table(ctx, doc, ProcessingTransferTables::F.goods)?;
        let form = Form {
            title: TITLE.into(),
            parties: vec![
                ("Замовник".into(), Some(org.clone())),
                (
                    "Переробник (виконавець)".into(),
                    counterparty(ctx, doc, doc.header.read(f.counterparty)?)?,
                ),
            ],
            info: vec![
                (
                    "Договір переробки".into(),
                    contract_text(ctx, doc.header.read(f.contract)?)?,
                ),
                (
                    "Склад".into(),
                    warehouse_text(ctx, doc.header.read(f.warehouse)?)?,
                ),
            ],
            sections: vec![("Передана сировина".into(), table)],
            totals: vec![("Разом за обліковими цінами".into(), format::amount(total))],
            words: words::words_uah(total),
            words_label: "Разом передано на суму".into(),
            signatures: vec![
                our_signature("Передав (замовник)", &org),
                their_signature("Прийняв (переробник)"),
            ],
            note: "Сировина лишається власністю замовника (пп. 14.1.41 ПКУ); облікова вартість — без ПДВ".into(),
            ..Default::default()
        };
        form.source(ctx, doc, TEMPLATE)
    }
}
