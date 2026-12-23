//! «Прибутковий касовий ордер» (КО-1, with the tear-off receipt), the default form of
//! `cash.receipt`. The layout follows standard form № КО-1, додаток 2 до Положення про ведення
//! касових операцій у національній валюті в Україні (постанова Правління НБУ від 29.12.2017 № 148;
//! пункт 25 розділу III); the parts it shares with КО-2 are in [`crate::print::cash_order`].

use ::print::{data, format};
use engine::kernel::{PrescribedBlank, SignatoryName};
use engine::prelude::*;
use serde::Serialize;

use crate::print::cash_order::order;
use crate::print::common::{CASH_TYP, date_quoted, expect_document};

/// Code of «Прибутковий касовий ордер».
pub const CASH_RECEIPT_ORDER: &str = "cash.receipt_order";

const KO1_TEMPLATE: &str = include_str!("../../../../templates/cash_receipt_order.typ");

/// «Прибутковий касовий ордер» (КО-1) with the receipt.
pub struct CashReceiptOrder;

/// The data of the template `cash_receipt_order.typ`.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Ko1Data<'a> {
    frame: Value,
    form_ref: Vec<String>,
    form_code: String,
    org_name: &'a str,
    org_code: &'a str,
    title: &'a str,
    number: &'a str,
    date: String,
    sum_title: String,
    lines: Vec<Value>,
    received_from: &'a str,
    basis: &'a str,
    words: String,
    vat_words: String,
    figures: String,
    attachment: &'a str,
    accountant: SignatoryName,
    cashier: &'a SignatoryName,
    #[serde(skip_serializing_if = "Option::is_none")]
    fx_text: Option<String>,
}

impl PrintForm for CashReceiptOrder {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(CASH_RECEIPT_ORDER, "Прибутковий касовий ордер (КО-1)")
            .document(crate::documents::CASH_RECEIPT.code)
            .default_form()
            .landscape()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let title = "Прибутковий касовий ордер";
        let doc = expect_document(input, title)?;
        let o = order(ctx, doc, crate::model::ops::Direction::In)?;
        // № з/п | Кореспондуючий рахунок, субрахунок | Код аналітичного рахунку | Сума цифрами |
        // Код цільового призначення | Примітки
        let lines: Vec<Value> = o
            .legs
            .iter()
            .enumerate()
            .map(|(i, l)| {
                json!([
                    (i + 1).to_string(),
                    l.account,
                    "",
                    format::amount(l.amount),
                    "",
                    ""
                ])
            })
            .collect();
        let mut frame = data::document_frame(ctx, doc, title);
        frame["landscape"] = json!(true);
        let (form_ref, form_code) = o.form_ref(
            &[
                "Додаток 2",
                "до Положення про ведення касових операцій",
                "у національній валюті в Україні",
                "(пункт 25 розділу III)",
            ],
            "КО-1",
        );
        let fx = o.fx_text();
        let data = Ko1Data {
            frame,
            form_ref,
            form_code,
            org_name: &o.org.full_name,
            org_code: &o.org.code,
            title,
            number: &doc.number,
            date: date_quoted(doc.date),
            sum_title: format!("Сума цифрами{}", o.sum_title()),
            lines,
            received_from: &o.person,
            basis: &o.basis,
            words: o.words(),
            vat_words: o.vat_words(),
            figures: o.figures(),
            attachment: &o.attachment,
            // Formats the name for «(підпис, прізвище, ініціали)», as the official form КО-1
            // prescribes.
            accountant: SignatoryName::on_blank(&o.org.accountant, PrescribedBlank::NbuCash),
            cashier: &o.desk.cashier,
            // A currency cash desk prints the NBU rate and the hryvnia equivalent; the data of a
            // hryvnia order stays unchanged.
            fx_text: (!fx.is_empty()).then_some(fx),
        };
        let data = serde_json::to_value(&data)?;
        Ok(
            PrintSource::new(KO1_TEMPLATE, data, data::document_file_name(title, doc))
                .with_file("/cash.typ", CASH_TYP),
        )
    }
}
