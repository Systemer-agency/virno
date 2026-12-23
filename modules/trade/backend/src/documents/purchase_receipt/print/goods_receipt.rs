//! «Прибуткова накладна»: the default print form of «Надходження товарів і послуг»
//! (`trade.purchase_receipt`), the buyer's internal document for receiving a supplier's goods (and
//! services).
//!
//! Mandatory details (Art. 9 of Law 996-XIV): the title, number and date; the receiving
//! organization and the supplier with codes, tax status, addresses and bank accounts; the contract;
//! the supplier's own document (number and date); the receiving warehouse; the goods and services
//! with units, quantities, prices and amounts without VAT, VAT and the total; the total in words;
//! the persons who delivered and received the goods (the materially responsible person of the
//! warehouse) and the director responsible for the operation, with places to sign.

use engine::prelude::*;
use print::data;
use print::{format, words};

use crate::documents::codes::PURCHASE_RECEIPT;
use crate::documents::common::{GOODS, SERVICES, VatMode, doc_vat_mode};
use crate::print::common::{
    RESPONSIBLE_NOTE, Sums, contract_currency, contract_text, director_signature, due_date,
    incoming_document, lines_table, party_of, read_tables, storekeeper_signature, totals,
    vat_words, warehouse_of,
};

/// Code of the form.
pub const GOODS_RECEIPT: &str = "trade.goods_receipt";

const TEMPLATE: &str = include_str!("../../../../templates/goods_receipt.typ");

/// «Прибуткова накладна».
pub struct GoodsReceipt;

impl PrintForm for GoodsReceipt {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(GOODS_RECEIPT, "Прибуткова накладна")
            .document(PURCHASE_RECEIPT)
            .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let PrintInput::Document(doc) = input else {
            return Err(Error::internal(
                "«Прибуткова накладна» друкується з документа",
            ));
        };
        let title = "Прибуткова накладна";
        let currency = contract_currency(ctx, doc, "contract")?;
        let receiver = ctx.organization_in(&doc.org, doc.date, currency.as_str())?;
        let supplier = party_of(ctx, doc, "counterparty")?;
        let mode = doc_vat_mode(ctx, doc)?;
        let with_vat = mode != VatMode::None;
        let no_vat = crate::print::common::no_vat_phrase(ctx, doc)?;
        let lines = read_tables(ctx, doc, &[GOODS, SERVICES], mode)?;
        let sums = Sums::of(&lines, currency);
        let table = lines_table(&lines, "Товар (робота, послуга)", with_vat, currency);
        let (warehouse, responsible) = if doc.rows(GOODS).is_empty() {
            (String::new(), None)
        } else {
            warehouse_of(ctx, doc)?
        };

        let data = json!({
            "frame": data::document_frame(ctx, doc, title),
            "title": title,
            "number": doc.number,
            "date": format::date_long(doc.date),
            "supplier": supplier,
            "receiver": receiver,
            "contract": contract_text(ctx, doc, "contract")?,
            "incoming": incoming_document(doc)?,
            "warehouse": warehouse,
            "dueDate": due_date(ctx, doc)?,
            "currency": currency,
            "lines": table.to_json(),
            "count": lines.len(),
            "totals": totals(&lines, sums, with_vat),
            "words": words::words(sums.total_cur()),
            "vatWords": vat_words(&lines, sums, with_vat, &no_vat),
            "signatures": [
                data::signature("Здав(ла) (від постачальника)", "", &engine::kernel::SignatoryName::BLANK),
                storekeeper_signature("Прийняв(ла)", responsible.as_ref()),
                director_signature("Відповідальний за господарську операцію*", &receiver),
            ],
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
