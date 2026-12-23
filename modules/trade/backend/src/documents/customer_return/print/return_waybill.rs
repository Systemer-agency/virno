//! «Накладна на повернення», the default print form of «Повернення товарів від покупця»
//! (`trade.customer_return`) and «Повернення товарів постачальнику» (`trade.supplier_return`).
//!
//! Mandatory details (Art. 9 of Law 996-XIV): the title with the direction of the return, number
//! and date; the supplier and buyer of the original delivery with their codes, tax status,
//! addresses and bank accounts; the contract, the original waybill (the basis of the return) and
//! the reason; the warehouse; the returned goods with units, quantities, prices and amounts without
//! VAT, the VAT and the total; the total in words; the persons who handed over and received the
//! goods, with places to sign (the director responsible for the operation signs for the
//! organization, and the counterparty's side receives under a power of attorney).
//!
//! The parties keep their roles from the original delivery: in a return from a buyer, the buyer
//! hands the goods back to the organization (the supplier); in a return to a supplier, the
//! organization (the buyer) hands them back to the supplier.

use engine::prelude::*;
use print::data;
use print::{format, words};

use crate::documents::codes::{CUSTOMER_RETURN, SUPPLIER_RETURN};
use crate::documents::common::{GOODS, VatMode, doc_vat_mode};
use crate::print::common::{
    POWER_OF_ATTORNEY, RESPONSIBLE_NOTE, Sums, contract_currency, contract_text,
    director_signature, document_reference, lines_table, party_of, read_tables,
    storekeeper_signature, totals, vat_words, warehouse_of,
};

/// Code of the form.
pub const RETURN_WAYBILL: &str = "trade.return_waybill";

const TEMPLATE: &str = include_str!("../../../../templates/return_waybill.typ");

/// «Накладна на повернення».
pub struct ReturnWaybill;

impl PrintForm for ReturnWaybill {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(RETURN_WAYBILL, "Накладна на повернення")
            .document(CUSTOMER_RETURN)
            .document(SUPPLIER_RETURN)
            .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let PrintInput::Document(doc) = input else {
            return Err(Error::internal(
                "«Накладна на повернення» друкується з документа",
            ));
        };
        let from_customer = doc.doc_type == CUSTOMER_RETURN;
        let title = "Накладна на повернення";
        let currency = contract_currency(ctx, doc, "contract")?;
        let org = ctx.organization_in(&doc.org, doc.date, currency.as_str())?;
        let counterparty = party_of(ctx, doc, "counterparty")?;
        let mode = doc_vat_mode(ctx, doc)?;
        let with_vat = mode != VatMode::None;
        let no_vat = crate::print::common::no_vat_phrase(ctx, doc)?;
        let lines = read_tables(ctx, doc, &[GOODS], mode)?;
        let sums = Sums::of(&lines, currency);
        let table = lines_table(&lines, "Товар", with_vat, currency);
        let (warehouse, responsible) = warehouse_of(ctx, doc)?;
        let base_field = if from_customer { "sale" } else { "receipt" };
        let basis = match doc.header.get_id(base_field)?.or(doc.based_on) {
            Some(id) => document_reference(ctx, &id)?,
            None => String::new(),
        };
        let (subtitle, supplier, buyer, signatures) = if from_customer {
            (
                "(повернення товарів від покупця)",
                Some(org.clone()),
                counterparty,
                json!([
                    data::signature(
                        "Здав(ла) (від покупця)",
                        "",
                        &engine::kernel::SignatoryName::BLANK
                    ),
                    storekeeper_signature("Прийняв(ла)", responsible.as_ref()),
                    director_signature("Від постачальника*", &org),
                ]),
            )
        } else {
            (
                "(повернення товарів постачальнику)",
                counterparty,
                Some(org.clone()),
                json!([
                    storekeeper_signature("Здав(ла)", responsible.as_ref()),
                    data::signature_with_note(
                        "Прийняв(ла) (від постачальника)",
                        "",
                        &engine::kernel::SignatoryName::BLANK,
                        POWER_OF_ATTORNEY,
                    ),
                    director_signature("Від покупця*", &org),
                ]),
            )
        };

        let data = json!({
            "frame": data::document_frame(ctx, doc, title),
            "title": title,
            "subtitle": subtitle,
            "number": doc.number,
            "date": format::date_long(doc.date),
            "supplier": supplier,
            "buyer": buyer,
            "contract": contract_text(ctx, doc, "contract")?,
            "basis": basis,
            "reason": doc
                .header
                .text_of("reason", &ctx.app().doc_field_label(&doc.doc_type, None, "reason"))?,
            "warehouse": warehouse,
            "currency": currency,
            "lines": table.to_json(),
            "count": lines.len(),
            "totals": totals(&lines, sums, with_vat),
            "words": words::words(sums.total_cur()),
            "vatWords": vat_words(&lines, sums, with_vat, &no_vat),
            "signatures": signatures,
            "footnote": RESPONSIBLE_NOTE,
            "comment": doc.comment,
        });
        Ok(PrintSource::new(
            TEMPLATE,
            data,
            data::document_file_name(title, doc),
        ))
    }
}
