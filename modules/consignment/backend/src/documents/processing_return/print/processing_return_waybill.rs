//! «Накладна на повернення матеріалів з переробки» (`consignment.processing_return_waybill`), the
//! print form of «Повернення матеріалів з переробки»: the customer and the processor, the contract,
//! the warehouse, the materials at cost, «Повернув (переробник)» / «Прийняв» (ЦКУ ст. 840 ч. 1;
//! ст. 9 Закону № 996-XIV).

use engine::prelude::*;
use engine::typed::{Kind, TypedRow};
use print::{format, words};

use crate::documents::codes::ProcessingReturn;
use crate::documents::lines::cost_table;
use crate::documents::processing_return::{ProcessingReturnHeader, ProcessingReturnTables};
use crate::print::common::{
    Form, contract_text, counterparty, document, our_signature, their_signature, warehouse_text,
};

/// Code of the form.
pub const PROCESSING_RETURN_WAYBILL: &str = "consignment.processing_return_waybill";

const TITLE: &str = "Накладна на повернення матеріалів з переробки";
const TEMPLATE: &str = include_str!("../../../../templates/processing_return_waybill.typ");

/// «Накладна на повернення матеріалів з переробки».
pub struct ProcessingReturnWaybill;

impl PrintForm for ProcessingReturnWaybill {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(PROCESSING_RETURN_WAYBILL, TITLE)
            .document(ProcessingReturn::CODE)
            .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let doc = document(input, TITLE)?;
        let org = ctx.organization(&doc.org, doc.date)?;
        let f = ProcessingReturnHeader::F;
        let (table, total) = cost_table(ctx, doc, ProcessingReturnTables::F.goods)?;
        let form = Form {
            title: TITLE.into(),
            parties: vec![
                ("Замовник".into(), Some(org.clone())),
                (
                    "Переробник".into(),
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
            sections: vec![("Повернені матеріали".into(), table)],
            totals: vec![("Разом за обліковими цінами".into(), format::amount(total))],
            words: words::words_uah(total),
            words_label: "Разом повернено на суму".into(),
            signatures: vec![
                their_signature("Повернув (переробник)"),
                our_signature("Прийняв (замовник)", &org),
            ],
            ..Default::default()
        };
        form.source(ctx, doc, TEMPLATE)
    }
}
