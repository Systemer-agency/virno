//! «Видаткова накладна»: the default print form of «Реалізація товарів і послуг»
//! (`trade.sales_invoice`). It is the reference print form.
//!
//! Mandatory details of a primary document (Art. 9 of Law 996-XIV «Про бухгалтерський облік та
//! фінансову звітність в Україні»): the title, number and date; the supplier (the organization) and
//! the buyer with codes, tax status, addresses and bank accounts; the contract; the goods and
//! services with units, quantities, prices and amounts without VAT, VAT and the total; the total in
//! words; positions and names of the responsible persons with places to sign. An export sale also
//! shows its customs declaration (the zero rate, пп. 195.1.1 ПКУ).
//!
//! Prints in Ukrainian, English (Delivery Note, an additional copy, Положення № 88 п. 1.4) or both;
//! by default in the «Мова документів» of the contract or the counterparty.

use engine::prelude::*;
use engine::typed::TypedRow;
use print::{data, format, lang};

use crate::documents::common::{GOODS, SERVICES, doc_vat_mode};
use crate::print::common::{
    POWER_OF_ATTORNEY, POWER_OF_ATTORNEY_EN, RESPONSIBLE_NOTE, RESPONSIBLE_NOTE_EN, Sums,
    contract_currency, contract_text_in, document_language, document_reference, due_date,
    lines_table_in, party_of, prints_vat, read_tables, totals_in, vat_words_in, warehouse_of,
};

/// Code of the form.
pub const SALES_WAYBILL: &str = "trade.sales_waybill";

const TEMPLATE: &str = include_str!("../../../../templates/sales_waybill.typ");

/// «№ 26UA100026000123A1 від 20.01.2027» of the customs declaration of an export sale
/// (empty without a number).
fn customs_declaration_text(doc: &Document) -> Result<String> {
    let h = crate::documents::sales_invoice::model::SalesInvoiceHeader::F;
    let number = doc
        .header
        .read(h.customs_declaration_number)?
        // saturate: a sale without the number of a customs declaration prints none
        .unwrap_or_default();
    let number = number.trim();
    if number.is_empty() {
        return Ok(String::new());
    }
    Ok(match doc.header.read(h.customs_declaration_date)? {
        Some(d) => format!("№ {number} від {}", format::date(d)),
        None => format!("№ {number}"),
    })
}

/// «Видаткова накладна».
pub struct SalesWaybill;

impl PrintForm for SalesWaybill {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(SALES_WAYBILL, "Видаткова накладна")
            .document(crate::documents::codes::SALES_INVOICE)
            .default_form()
            // Delivery Note for a nonresident; a primary document
            .multilingual()
            .primary_document()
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
                "«Видаткова накладна» друкується з документа",
            ));
        };
        let l = ctx.language();
        let (title, title_en) = ("Видаткова накладна", "Delivery Note");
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
        // export: the customs declaration that confirms the zero rate (пп. 195.1.1 ПКУ)
        let customs = customs_declaration_text(doc)?;
        let based_on = match doc.based_on {
            Some(b) => document_reference(ctx, &b)?,
            None => String::new(),
        };
        let contract = contract_text_in(l, ctx, doc, "contract")?;
        let due = due_date(ctx, doc)?;

        let data = json!({
            "frame": lang::document_frame(ctx, doc, title, title_en, true),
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
            "contract": contract,
            "warehouse": warehouse,
            "basedOn": based_on,
            "dueDate": due,
            "customs": customs,
            "info": [
                [lang::t(l, "Договір", "Contract"), &contract],
                [lang::t(l, "Підстава", "Basis"), &based_on],
                [lang::t(l, "Склад", "Warehouse"), &warehouse],
                [lang::t(l, "Оплатити до", "Due date"), &due],
                [lang::t(l, "Митна декларація", "Customs declaration"), &customs],
            ],
            "currency": currency,
            "lines": table.to_json(),
            "count": lines.len(),
            "countLabel": lang::t(l, "Усього найменувань", "Total items"),
            "totals": totals_in(l, &lines, sums, with_vat),
            "words": lang::text_value(lang::words(l, sums.total_cur())),
            "wordsLabel": lang::t(l, "Усього на суму", "Total amount"),
            "vatWords": lang::text_value(vat_words_in(l, &lines, sums, with_vat, (&no_vat, &no_vat_en))),
            "signatures": [
                lang::head_signature(l, "Від постачальника*", "For the Supplier*", &supplier),
                data::signature_with_note(
                    &lang::t(l, "Отримав(ла)", "Received by"),
                    "",
                    &engine::kernel::SignatoryName::BLANK,
                    &lang::t(l, POWER_OF_ATTORNEY, POWER_OF_ATTORNEY_EN),
                ),
            ],
            "footnote": lang::t(l, RESPONSIBLE_NOTE, RESPONSIBLE_NOTE_EN),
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
