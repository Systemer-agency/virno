//! «Видатковий касовий ордер» (КО-2), the default form of `cash.expense`. The layout follows
//! standard form № КО-2, додаток 3 до Положення про ведення касових операцій у національній валюті
//! в Україні (постанова Правління НБУ від 29.12.2017 № 148; пункт 26 розділу III); the parts it
//! shares with КО-1 are in [`crate::print::cash_order`].

use ::print::{data, format};
use engine::kernel::{PrescribedBlank, SignatoryName};
use engine::prelude::*;
use engine::typed::TypedRow;
use serde::Serialize;

use crate::documents::cash_expense::model::CashExpenseRequisites;
use crate::print::cash_order::order;
use crate::print::common::{CASH_TYP, date_quoted, expect_document};

/// Code of «Видатковий касовий ордер».
pub const CASH_PAYMENT_ORDER: &str = "cash.payment_order";

const KO2_TEMPLATE: &str = include_str!("../../../../templates/cash_payment_order.typ");

/// «Видатковий касовий ордер» (КО-2).
pub struct CashPaymentOrder;

/// The data of the template `cash_payment_order.typ`.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Ko2Data<'a> {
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
    issued_to: &'a str,
    basis: &'a str,
    words: String,
    vat_words: String,
    attachment: &'a str,
    director: SignatoryName,
    accountant: SignatoryName,
    id_document: String,
    cashier: &'a SignatoryName,
    #[serde(skip_serializing_if = "Option::is_none")]
    fx_text: Option<String>,
}

impl PrintForm for CashPaymentOrder {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(CASH_PAYMENT_ORDER, "Видатковий касовий ордер (КО-2)")
            .document(crate::documents::CASH_EXPENSE.code)
            .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let title = "Видатковий касовий ордер";
        let doc = expect_document(input, title)?;
        let o = order(ctx, doc, crate::model::ops::Direction::Out)?;
        // № з/п | Номер документа | Дата складання | Кореспондуючий рахунок, субрахунок |
        // Код аналітичного рахунку | Сума | Код цільового призначення
        let lines: Vec<Value> = o
            .legs
            .iter()
            .enumerate()
            .map(|(i, l)| {
                json!([
                    (i + 1).to_string(),
                    doc.number,
                    format::date(doc.date),
                    l.account,
                    "",
                    format::amount(l.amount),
                    ""
                ])
            })
            .collect();
        let (form_ref, form_code) = o.form_ref(
            &[
                "Додаток 3",
                "до Положення про ведення касових операцій",
                "у національній валюті в Україні",
                "(пункт 26 розділу III)",
            ],
            "КО-2",
        );
        let fx = o.fx_text();
        let data = Ko2Data {
            frame: data::document_frame(ctx, doc, title),
            form_ref,
            form_code,
            org_name: &o.org.full_name,
            org_code: &o.org.code,
            title,
            number: &doc.number,
            date: date_quoted(doc.date),
            sum_title: format!("Сума{}", o.sum_title()),
            lines,
            issued_to: &o.person,
            basis: &o.basis,
            words: o.words(),
            vat_words: o.vat_words(),
            attachment: &o.attachment,
            // Formats the names for «(підпис, прізвище, ініціали)», as the official form КО-2
            // prescribes.
            director: SignatoryName::on_blank(&o.org.director, PrescribedBlank::NbuCash),
            accountant: SignatoryName::on_blank(&o.org.accountant, PrescribedBlank::NbuCash),
            id_document: doc
                .header
                .read(CashExpenseRequisites::F.id_document)?
                // saturate: an order without the identity document prints the line blank
                .unwrap_or_default(),
            cashier: &o.desk.cashier,
            // A currency cash desk prints the NBU rate and the hryvnia equivalent; the data of a
            // hryvnia order stays unchanged.
            fx_text: (!fx.is_empty()).then_some(fx),
        };
        let data = serde_json::to_value(&data)?;
        Ok(
            PrintSource::new(KO2_TEMPLATE, data, data::document_file_name(title, doc))
                .with_file("/cash.typ", CASH_TYP),
        )
    }
}
