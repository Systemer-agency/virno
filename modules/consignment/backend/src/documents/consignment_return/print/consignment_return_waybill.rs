//! «Накладна на повернення товарів з комісії» (`consignment.return_waybill`), the print form of
//! «Повернення від комісіонера»: the committent and the agent, the contract, the warehouse, the
//! goods at the prices of the transfer with VAT, the total in words, «Повернув (комісіонер)» /
//! «Прийняв» (ст. 9 Закону № 996-XIV; МР № 2 п. 3.6).

use engine::prelude::*;
use engine::typed::{Kind, TypedRow};
use print::{format, words};

use crate::documents::codes::ConsignmentReturn;
use crate::documents::consignment_return::{
    ConsignmentReturnHeader, ConsignmentReturnTables, ReturnLine,
};
use crate::documents::lines::priced_table;
use crate::print::common::{
    Form, contract_text, counterparty, document, our_signature, their_signature, warehouse_text,
};

/// Code of the form.
pub const CONSIGNMENT_RETURN_WAYBILL: &str = "consignment.return_waybill";

const TITLE: &str = "Накладна на повернення товарів з комісії";
const TEMPLATE: &str = include_str!("../../../../templates/consignment_return_waybill.typ");

/// «Накладна на повернення товарів з комісії».
pub struct ConsignmentReturnWaybill;

impl PrintForm for ConsignmentReturnWaybill {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(CONSIGNMENT_RETURN_WAYBILL, TITLE)
            .document(ConsignmentReturn::CODE)
            .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let doc = document(input, TITLE)?;
        let org = ctx.organization(&doc.org, doc.date)?;
        let payer = ctx.is_vat_payer(&doc.org, doc.date)?;
        let f = ConsignmentReturnHeader::F;
        let (table, total, vat) = priced_table(
            ctx,
            doc,
            ConsignmentReturnTables::F.goods,
            ReturnLine::F.price,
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
                their_signature("Повернув (комісіонер)"),
                our_signature("Прийняв (комітент)", &org),
            ],
            ..Default::default()
        };
        form.source(ctx, doc, TEMPLATE)
    }
}
