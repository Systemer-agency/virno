//! «Акт повернення товарів від служби доставки» `retail.delivery_return_act` of
//! `retail.delivery_return`: the goods of a parcel the buyer refused, back on the
//! warehouse (Закон № 996-XIV, ст. 9).

use engine::prelude::*;
use print::data::{self, Col, Table};
use print::{format, words};

use crate::documents::codes::RETAIL_DELIVERY_RETURN;
use crate::documents::retail_delivery_handover::{HandoverHeader, goods_lines};
use crate::documents::retail_delivery_return::DeliveryReturnHeader;
use crate::print::common::{DOC_TEMPLATE, Form, document, info, item_text, section, source};
use engine::typed::FieldSet;

/// Code of «Акт повернення товарів від служби доставки».
pub const DELIVERY_RETURN_ACT: &str = "retail.delivery_return_act";

/// «Акт повернення товарів від служби доставки» (`retail.delivery_return`).
pub struct DeliveryReturnAct;

impl PrintForm for DeliveryReturnAct {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(
            DELIVERY_RETURN_ACT,
            "Акт повернення товарів від служби доставки",
        )
        .document(RETAIL_DELIVERY_RETURN)
        .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let title = "Акт повернення товарів від служби доставки";
        let doc = document(input, title)?;
        let h = DeliveryReturnHeader::read_draft(&doc.header).strict()?;
        let repr = |id: Option<String>| -> Result<String> {
            Ok(match id {
                Some(id) => ctx.repr(&id)?,
                None => String::new(),
            })
        };
        let handover = match h.handover {
            Some(s) => ctx.document_opt(&s.id())?,
            None => None,
        };
        let mut form = Form::document(ctx, doc, title)?;
        let mut t = Table::new(vec![
            Col::center("№"),
            Col::text("Товар", 2),
            Col::center("Од."),
            Col::number("Кількість"),
            Col::number("Сума з ПДВ"),
            Col::number("ПДВ"),
        ]);
        t.numbers = true;
        let (mut total, mut vat) = (Amount::ZERO, Amount::ZERO);
        let mut tracking_number = String::new();
        let mut buyer = String::new();
        if let Some(hd) = &handover {
            let hh = HandoverHeader::read_draft(&hd.header).strict()?;
            // saturate: a blank value reads as its default; the document invariants reject fields
            // that must not be blank
            tracking_number = hh.tracking_number.clone().unwrap_or_default();
            buyer = repr(hh.counterparty.map(|c| c.to_string()))?;
            for (i, l) in goods_lines(ctx, hd)?.iter().enumerate() {
                let item = item_text(ctx, Some(l.item))?;
                total += l.gross;
                vat += l.vat;
                t.row(vec![
                    (i + 1).to_string(),
                    item.name,
                    item.unit,
                    format::qty_or_blank(l.qty),
                    format::amount(l.gross),
                    format::amount(l.vat),
                ]);
            }
        }
        t.bold_row(vec![
            String::new(),
            "Разом".into(),
            String::new(),
            String::new(),
            format::amount(total),
            format::amount(vat),
        ]);
        t.fit_width(data::PORTRAIT_WIDTH_MM);
        form.info = info(&[
            (
                "Служба доставки",
                repr(h.delivery_service.map(|c| c.to_string()))?,
            ),
            ("Покупець", buyer),
            ("Номер експрес-накладної", tracking_number),
            (
                "Склад повернення",
                repr(h.return_warehouse.map(|c| c.to_string()))?,
            ),
        ]);
        form.statement = Some(
            "Покупець відмовився від відправлення; служба доставки повернула товари. Доходу не визнано; на зменшення податкових зобов'язань складається розрахунок коригування до податкової накладної передачі (п. 192.1 ПКУ)."
                .to_string(),
        );
        form.sections = vec![section(None, &t, vec![])];
        form.words = Some(words::words_uah(total));
        form.words_label = Some("Усього з ПДВ".into());
        let org = form.org.clone();
        let mut signatures = vec![print::lang::blank_signature(
            engine::PrintLanguage::Uk,
            "Здав (служба доставки)",
            "Returned by (carrier)",
        )];
        if let Some(s) = print::lang::accountant_signature(
            engine::PrintLanguage::Uk,
            "Прийняв",
            "Received by",
            &org,
        ) {
            signatures.push(s);
        }
        form.signatures = signatures;
        source(DOC_TEMPLATE, &form, data::document_file_name(title, doc))
    }
}
