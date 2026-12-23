//! «Рахунок на оплату», the default print form of «Рахунок покупцю» (`trade.customer_invoice`),
//! also offered for «Реалізація товарів і послуг» (`trade.sales_invoice`, after the waybill) to
//! invoice a shipment.
//!
//! An invoice is not a primary document of an operation (it records none), but it carries the same
//! mandatory details so that the buyer can pay it and file it: the supplier with the bank account
//! of the document (the payment details in the contract's currency), the buyer, the contract, the
//! goods and services with units, quantities, prices and amounts without VAT, the VAT, the total
//! and the total in words, the payment term, the purpose of payment and the signatures of the
//! director and the chief accountant.
//!
//! It prints in Ukrainian, English or both (`language`; by default «Мова документів» of the
//! contract or the counterparty, bilingual for a nonresident). The English version uses the
//! parties' English details, the SWIFT and the intermediary bank of the account, and amounts in
//! words in English.

use engine::prelude::*;
use print::{format, lang};

use crate::documents::codes::{CUSTOMER_INVOICE, SALES_INVOICE};
use crate::documents::common::{GOODS, SERVICES, doc_vat_mode};
use crate::print::common::{
    Sums, contract_currency, contract_text_in, document_language, due_date, lines_table_in,
    party_of, prints_vat, read_tables, single_rate, totals_in, vat_words_in, warehouse_of,
};

/// Code of the form.
pub const INVOICE: &str = "trade.invoice";

const TEMPLATE: &str = include_str!("../../../../templates/invoice.typ");

/// «Рахунок на оплату».
pub struct Invoice;

/// The purpose of payment for the buyer's payment order: «Оплата за рахунком № РП-000001 від
/// 10.03.2026, у т. ч. ПДВ 20 % — 70,00 грн», with the core's single VAT clause
/// (`engine::vat::vat_clause`): «без ПДВ» for a seller who is not a VAT payer, «без ПДВ (звільнено
/// від оподаткування ПДВ, <basis>)» under a contract without VAT. `rate` is the rate of the lines
/// with VAT (`""` for several rates).
pub(crate) fn payment_purpose(
    doc: &Document,
    treatment: &engine::vat::Treatment,
    rate: &str,
    sums: Sums,
    with_vat: bool,
    currency: &str,
) -> String {
    let vat_part = if with_vat {
        engine::vat::vat_clause(&engine::vat::Treatment::rate(rate), sums.vat, currency)
    } else {
        engine::vat::no_vat_text(treatment).unwrap_or_else(|| "без ПДВ".into())
    };
    format!(
        "Оплата за рахунком № {} від {}, {vat_part}",
        doc.number,
        format::date(doc.date)
    )
}

/// [`payment_purpose`] in English: «Payment under invoice No. RP-000001 dated 10.03.2026,
/// including VAT 20 % — 70.00 UAH» / «…, without VAT (…)».
pub(crate) fn payment_purpose_en(
    doc: &Document,
    treatment: &engine::vat::Treatment,
    rate: &str,
    sums: Sums,
    with_vat: bool,
    currency: &str,
) -> String {
    let vat_part = if with_vat {
        engine::vat::vat_clause_en(&engine::vat::Treatment::rate(rate), sums.vat, currency)
    } else {
        engine::vat::no_vat_text_en(treatment).unwrap_or_else(|| "without VAT".into())
    };
    format!(
        "Payment under invoice No. {} dated {}, {vat_part}",
        lang::number_en(&doc.number),
        format::date(doc.date)
    )
}

/// The rows of the «Реквізити для оплати» block (label, value, bold): the beneficiary, its code,
/// the IBAN and the bank, plus the bank's SWIFT and the intermediary bank for a payment from abroad
/// when printing in English or when the account has them.
fn payment_rows(l: PrintLanguage, s: &Party, purpose: &str) -> Vec<Value> {
    let mut rows = Vec::new();
    let name = lang::lines(l, &s.full_name, &s.name_en);
    rows.push(json!([lang::t(l, "Отримувач", "Beneficiary"), name, true]));
    if l.has_en() && !s.address_en.is_empty() {
        rows.push(json!([
            lang::t(l, "Адреса отримувача", "Beneficiary's address"),
            lang::lines(l, &s.address, &s.address_en),
            false
        ]));
    }
    if !s.code.is_empty() {
        rows.push(json!([
            lang::t(l, &upper_first(s.code_caption()), s.code_caption_en()),
            s.code,
            false
        ]));
    }
    if !s.iban.is_empty() {
        rows.push(json!(["IBAN", s.iban, true]));
    }
    if !s.bank.is_empty() || !s.bank_en.is_empty() {
        let uk = if s.mfo.is_empty() {
            s.bank.clone()
        } else {
            format!("{}, МФО {}", s.bank, s.mfo)
        };
        rows.push(json!([
            lang::t(l, "Банк", "Beneficiary's bank"),
            lang::lines(l, &uk, &s.bank_en),
            false
        ]));
    }
    if !s.swift.is_empty() {
        rows.push(json!([
            lang::t(l, "SWIFT банку", "SWIFT (BIC)"),
            s.swift,
            false
        ]));
    }
    if !s.intermediary_bank.is_empty() {
        let mut mid = s.intermediary_bank.clone();
        if !s.intermediary_swift.is_empty() {
            mid.push_str(&format!(", SWIFT {}", s.intermediary_swift));
        }
        rows.push(json!([
            lang::t(l, "Банк-посередник", "Intermediary bank"),
            mid,
            false
        ]));
        if !s.intermediary_account.is_empty() {
            rows.push(json!([
                lang::t(
                    l,
                    "Рахунок банку отримувача в банку-посереднику",
                    "Account with the intermediary bank"
                ),
                s.intermediary_account,
                false
            ]));
        }
    }
    rows.push(json!([
        lang::t(l, "Призначення платежу", "Purpose of payment"),
        purpose,
        false
    ]));
    rows
}

impl PrintForm for Invoice {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(INVOICE, "Рахунок на оплату")
            .document(CUSTOMER_INVOICE)
            .document(SALES_INVOICE)
            .default_form()
            // An invoice to a nonresident in English or both languages; not a primary document (it
            // records no operation), so the English copy is not an additional one.
            .multilingual()
    }

    fn default_language(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintLanguage> {
        match input {
            PrintInput::Document(doc) => document_language(ctx, doc, "contract"),
            // The form prints from a document only (`build` refuses the rest).
            PrintInput::Report { .. } | PrintInput::CatalogItem(_) => Ok(PrintLanguage::Uk),
        }
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let PrintInput::Document(doc) = input else {
            return Err(Error::internal(
                "«Рахунок на оплату» друкується з документа",
            ));
        };
        let l = ctx.language();
        let (title, title_en) = ("Рахунок на оплату", "Invoice");
        let currency = contract_currency(ctx, doc, "contract")?;
        let supplier = ctx.payee(doc, "contract", currency.as_str())?;
        let buyer = party_of(ctx, doc, "counterparty")?;
        let mode = doc_vat_mode(ctx, doc)?;
        let lines = read_tables(ctx, doc, &[GOODS, SERVICES], mode)?;
        let with_vat = prints_vat(mode, &lines);
        let no_vat = crate::print::common::no_vat_phrase(ctx, doc)?;
        let no_vat_en = crate::print::common::no_vat_phrase_en(ctx, doc)?;
        let sums = Sums::of(&lines, currency);
        let table = lines_table_in(
            l,
            &lines,
            ("Товар (робота, послуга)", "Goods (works, services)"),
            with_vat,
            currency,
        );
        let warehouse = if doc.rows(GOODS).is_empty() {
            String::new()
        } else {
            warehouse_of(ctx, doc)?.0
        };
        let due = due_date(ctx, doc)?;
        let terms_uk = if due.is_empty() {
            "Оплата цього рахунку означає згоду з умовами поставки товарів (надання послуг)."
                .to_string()
        } else {
            format!(
                "Рахунок підлягає оплаті до {due}. Оплата цього рахунку означає згоду з умовами \
                 поставки товарів (надання послуг)."
            )
        };
        let terms_en = if due.is_empty() {
            "Payment of this invoice means acceptance of the terms of supply of the goods (services)."
                .to_string()
        } else {
            format!(
                "This invoice is payable by {due}. Payment of this invoice means acceptance of the \
                 terms of supply of the goods (services)."
            )
        };
        let treatment = crate::print::common::vat_treatment_of(ctx, doc)?;
        let rate = single_rate(&lines);
        let purpose = lang::lines(
            l,
            &payment_purpose(doc, &treatment, &rate, sums, with_vat, currency.as_str()),
            &payment_purpose_en(doc, &treatment, &rate, sums, with_vat, currency.as_str()),
        );
        let contract = contract_text_in(l, ctx, doc, "contract")?;

        // A ФОП without an accountant signs alone (no «Головний бухгалтер» line).
        let signatures: Vec<Value> = [
            Some(lang::head_signature(l, "Керівник", "Director", &supplier)),
            lang::accountant_signature(l, "Головний бухгалтер", "Chief Accountant", &supplier),
        ]
        .into_iter()
        .flatten()
        .collect();
        let data = json!({
            "frame": lang::document_frame(ctx, doc, title, title_en, false),
            "title": title,
            "titles": lang::title_lines(l, title, title_en, &doc.number, doc.date),
            "number": doc.number,
            "date": format::date_long(doc.date),
            "supplier": supplier,
            "buyer": buyer,
            "parties": [
                [lang::t(l, "Постачальник", "Supplier"), &supplier],
                [lang::t(l, "Покупець", "Buyer"), &buyer],
            ],
            "payment": {
                "title": lang::t(l, "Реквізити для оплати", "Payment details"),
                "rows": payment_rows(l, &supplier, &purpose),
                // The bilingual labels need a wider column.
                "labelWidth": if l == PrintLanguage::UkEn { "52mm" } else { "38mm" },
            },
            "contract": contract,
            "warehouse": warehouse,
            "dueDate": due,
            "info": [
                [lang::t(l, "Договір", "Contract"), &contract],
                [lang::t(l, "Склад", "Warehouse"), &warehouse],
                [lang::t(l, "Оплатити до", "Due date"), &due],
            ],
            "currency": currency,
            "purpose": purpose,
            "lines": table.to_json(),
            "count": lines.len(),
            "countLabel": lang::t(l, "Усього найменувань", "Total items"),
            "totals": totals_in(l, &lines, sums, with_vat),
            "words": lang::text_value(lang::words(l, sums.total_cur())),
            "wordsLabel": lang::t(l, "Усього до сплати", "Total due"),
            "vatWords": lang::text_value(vat_words_in(l, &lines, sums, with_vat, (&no_vat, &no_vat_en))),
            "terms": lang::text_value(lang::paragraphs(l, terms_uk, terms_en)),
            "signatures": signatures,
            "comment": doc.comment,
            "commentLabel": lang::t(l, "Коментар", "Comment"),
        });
        Ok(PrintSource::new(
            TEMPLATE,
            data,
            lang::document_file_name(l, title, title_en, doc),
        ))
    }
}

/// The text with its first letter capitalized (a row caption in the payment details).
fn upper_first(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(c) => c.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The payee in the «Реквізити для оплати» block, with the code of `label`.
    fn payee(label: engine::print::PartyCode, code: &str) -> Party {
        Party {
            full_name: "Отримувач".into(),
            code: code.into(),
            code_label: label,
            ..Party::default()
        }
    }

    /// The caption of the payee's code row.
    fn code_row(l: PrintLanguage, p: &Party) -> String {
        let rows = payment_rows(l, p, "");
        rows.iter()
            .find(|r| r[1] == p.code.as_str())
            .and_then(|r| r[0].as_str())
            .expect("the row of the code")
            .to_string()
    }

    /// A ФОП has no ЄДРПОУ code; its code is the РНОКПП (ПКУ ст. 70; ЄДРПОУ — юридичні особи та
    /// відокремлені підрозділи, постанова КМУ № 118 (unverified)). So the payee row of a ФОП names
    /// the РНОКПП, while a legal entity keeps «Код за ЄДРПОУ».
    #[test]
    fn the_code_of_the_payee_is_captioned_by_its_register() {
        let fop = payee(engine::print::PartyCode::Rnokpp, "1234567890");
        assert_eq!(code_row(PrintLanguage::Uk, &fop), "РНОКПП");
        assert_eq!(code_row(PrintLanguage::En, &fop), "taxpayer ID (RNOKPP)");
        assert_eq!(
            code_row(PrintLanguage::UkEn, &fop),
            "РНОКПП / taxpayer ID (RNOKPP)"
        );
        let legal = payee(engine::print::PartyCode::Edrpou, "12345678");
        assert_eq!(code_row(PrintLanguage::Uk, &legal), "Код за ЄДРПОУ");
        assert_eq!(code_row(PrintLanguage::En, &legal), "EDRPOU code");
        assert_eq!(
            code_row(PrintLanguage::UkEn, &legal),
            "Код за ЄДРПОУ / EDRPOU code"
        );
    }
}
