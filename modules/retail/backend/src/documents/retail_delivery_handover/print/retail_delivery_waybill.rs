//! «Накладна на передачу службі доставки» (`retail.delivery_waybill`) of
//! `retail.delivery_handover`: an order's goods handed to the delivery service for the buyer, at
//! the order price (Закон № 996-XIV, ст. 9 — the mandatory details of a primary document).

use engine::prelude::*;
use print::data::{self, Col, Table};
use print::{format, words};

use crate::documents::codes::RETAIL_DELIVERY_HANDOVER;
use crate::documents::retail_delivery_handover::{HandoverHeader, goods_lines};
use crate::print::common::{DOC_TEMPLATE, Form, document, info, item_text, section, source};
use engine::typed::FieldSet;

/// Code of «Накладна на передачу службі доставки».
pub const DELIVERY_WAYBILL: &str = "retail.delivery_waybill";

/// «Накладна на передачу службі доставки» (`retail.delivery_handover`).
pub struct DeliveryWaybill;

impl PrintForm for DeliveryWaybill {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(DELIVERY_WAYBILL, "Накладна на передачу службі доставки")
            .document(RETAIL_DELIVERY_HANDOVER)
            .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let title = "Накладна на передачу службі доставки";
        let doc = document(input, title)?;
        let h = HandoverHeader::read_draft(&doc.header).strict()?;
        let repr = |id: Option<String>| -> Result<String> {
            Ok(match id {
                Some(id) => ctx.repr(&id)?,
                None => String::new(),
            })
        };
        let mut form = Form::document(ctx, doc, title)?;
        let mut t = Table::new(vec![
            Col::center("№"),
            Col::text("Товар", 2),
            Col::center("Од."),
            Col::number("Кількість"),
            Col::number("Ціна з ПДВ"),
            Col::number("Сума з ПДВ"),
            Col::number("ПДВ"),
        ]);
        t.numbers = true;
        let (mut total, mut vat) = (Amount::ZERO, Amount::ZERO);
        for (i, l) in goods_lines(ctx, doc)?.iter().enumerate() {
            let item = item_text(ctx, Some(l.item))?;
            total += l.gross;
            vat += l.vat;
            t.row(vec![
                (i + 1).to_string(),
                item.name,
                item.unit,
                format::qty_or_blank(l.qty),
                format::price(l.price),
                format::amount(l.gross),
                format::amount(l.vat),
            ]);
        }
        t.bold_row(vec![
            String::new(),
            "Разом".into(),
            String::new(),
            String::new(),
            String::new(),
            format::amount(total),
            format::amount(vat),
        ]);
        t.fit_width(data::PORTRAIT_WIDTH_MM);
        form.info = info(&[
            ("Покупець", repr(h.counterparty.map(|c| c.to_string()))?),
            ("Договір", repr(h.contract.map(|c| c.to_string()))?),
            (
                "Служба доставки",
                repr(h.delivery_service.map(|c| c.to_string()))?,
            ),
            (
                "Номер експрес-накладної",
                // saturate: a blank value reads as its default; the document invariants reject
                // fields that must not be blank
                h.tracking_number.clone().unwrap_or_default(),
            ),
            (
                "Склад відправлення",
                repr(h.warehouse.map(|c| c.to_string()))?,
            ),
        ]);
        form.statement = Some(
            "Товари передано службі доставки для вручення покупцеві з оплатою при отриманні (накладений платіж). Передача перевізникові — відвантаження: податкові зобов'язання з ПДВ виникають на дату передачі (п. 187.1 «б» ПКУ); дохід — після вручення покупцеві."
                .to_string(),
        );
        form.sections = vec![section(None, &t, vec![])];
        form.words = Some(words::words_uah(total));
        form.words_label = Some("Усього з ПДВ".into());
        let org = form.org.clone();
        let mut signatures = Vec::new();
        if let Some(s) = print::lang::accountant_signature(
            engine::PrintLanguage::Uk,
            "Відвантажив",
            "Shipped by",
            &org,
        ) {
            signatures.push(s);
        }
        signatures.push(print::lang::blank_signature(
            engine::PrintLanguage::Uk,
            "Прийняв (служба доставки)",
            "Received by (carrier)",
        ));
        form.signatures = signatures;
        source(DOC_TEMPLATE, &form, data::document_file_name(title, doc))
    }
}
