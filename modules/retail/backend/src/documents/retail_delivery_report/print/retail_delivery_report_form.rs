//! «Звіт служби доставки» `retail.delivery_report_form` of `retail.delivery_report`:
//! the parcels handed to the buyers and the cash on delivery the service collected (Закон
//! № 996-XIV, ст. 9).

use engine::prelude::*;
use print::data::{self, Col, Table};
use print::{format, words};

use crate::documents::codes::RETAIL_DELIVERY_REPORT;
use crate::documents::retail_delivery_handover::{HandoverHeader, goods_lines};
use crate::documents::retail_delivery_report::{DeliveryReportHeader, DeliveryReportTables};
use crate::print::common::{DOC_TEMPLATE, Form, document, info, section, source};
use engine::typed::{FieldSet, TableSet};

/// Code of «Звіт служби доставки».
pub const DELIVERY_REPORT_FORM: &str = "retail.delivery_report_form";

/// «Звіт служби доставки» (`retail.delivery_report`).
pub struct DeliveryReportForm;

impl PrintForm for DeliveryReportForm {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(DELIVERY_REPORT_FORM, "Звіт служби доставки")
            .document(RETAIL_DELIVERY_REPORT)
            .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let title = "Звіт служби доставки";
        let doc = document(input, title)?;
        let h = DeliveryReportHeader::read_draft(&doc.header).strict()?;
        let parcels = DeliveryReportTables::read_draft(&doc.tables)
            .strict()?
            .parcels;
        let repr = |id: Option<String>| -> Result<String> {
            Ok(match id {
                Some(id) => ctx.repr(&id)?,
                None => String::new(),
            })
        };
        let mut form = Form::document(ctx, doc, title)?;
        let mut t = Table::new(vec![
            Col::center("№"),
            Col::center("Експрес-накладна"),
            Col::text("Покупець", 2),
            Col::center("Стан"),
            Col::number("Сума відправлення"),
            Col::number("Отримано"),
        ]);
        t.numbers = true;
        let (mut total, mut collected) = (Amount::ZERO, Amount::ZERO);
        for (i, p) in parcels.iter().enumerate() {
            let Some(hid) = p.handover else { continue };
            let Some(hd) = ctx.document_opt(&hid.id())? else {
                continue;
            };
            let hh = HandoverHeader::read_draft(&hd.header).strict()?;
            let sum: Amount = goods_lines(ctx, &hd)?.iter().map(|l| l.gross).sum();
            // saturate: a blank value reads as its default; the document invariants reject fields
            // that must not be blank
            let got = p.collected.unwrap_or(sum);
            total += sum;
            collected += got;
            t.row(vec![
                (i + 1).to_string(),
                // saturate: a blank value reads as its default; the document invariants reject fields
                // that must not be blank
                hh.tracking_number.clone().unwrap_or_default(),
                repr(hh.counterparty.map(|c| c.to_string()))?,
                "Вручено".into(),
                format::amount(sum),
                format::amount(got),
            ]);
        }
        t.bold_row(vec![
            String::new(),
            String::new(),
            "Разом".into(),
            String::new(),
            format::amount(total),
            format::amount(collected),
        ]);
        t.fit_width(data::PORTRAIT_WIDTH_MM);
        form.info = info(&[
            (
                "Служба доставки",
                repr(h.delivery_service.map(|c| c.to_string()))?,
            ),
            (
                "Договір",
                repr(h.delivery_service_contract.map(|c| c.to_string()))?,
            ),
        ]);
        form.statement = Some(
            "Служба доставки вручила покупцям відправлення, перелічені нижче, і прийняла накладені платежі. Дохід від реалізації — датою вручення (НП(С)БО 15 п. 8); прийняті кошти до переказу на рахунок організації — вимога до служби доставки."
                .to_string(),
        );
        form.sections = vec![section(None, &t, vec![])];
        form.words = Some(words::words_uah(collected));
        form.words_label = Some("Отримано накладеними платежами".into());
        let org = form.org.clone();
        if let Some(s) = print::lang::accountant_signature(
            engine::PrintLanguage::Uk,
            "Склав",
            "Prepared by",
            &org,
        ) {
            form.signatures = vec![s];
        }
        source(DOC_TEMPLATE, &form, data::document_file_name(title, doc))
    }
}
