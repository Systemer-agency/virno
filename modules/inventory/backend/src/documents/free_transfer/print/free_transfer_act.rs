//! «Акт приймання-передачі запасів», the default print form of «Безоплатна передача запасів»
//! (`inventory.free_transfer`).
//!
//! Mandatory details (Art. 9 of Law 996-XIV): the title, number and date; the organization with the
//! «ЗАТВЕРДЖУЮ» of its director; the warehouse and its materially responsible person; the recipient
//! and its kind; the basis (a deed of gift, an act, the request of a military unit); the goods with
//! item numbers, units, quantities, cost per unit and amounts; the total in figures and words; the
//! correspondence of the entries the document books and its VAT (п. 188.1, 198.5 «б» ПКУ; п. 32-1
//! підрозд. 2 розд. XX ПКУ for the Defence Forces); and the signatures of the person who handed the
//! goods over and of the recipient. The amounts are the cost the costing calculator wrote for a
//! posted document; a draft shows an estimate and is printed with the «НЕ ПРОВЕДЕНО» watermark.

use engine::prelude::*;
use engine::typed::{FieldSet, Kind};
use print::correspondence::Correspondence;
use print::data::{self, Col, Frame, PersonLine, Signature, Table};
use print::{format, words};
use serde::Serialize;

use crate::documents::free_transfer::{
    FreeTransfer, FreeTransferHeader, FreeTransferTables, RecipientKind, TransferPurpose,
};
use crate::print::common::{
    Approval, approval, document, item_text, source, unit_price, warehouse_text,
};

/// Code of the form.
pub const FREE_TRANSFER_ACT: &str = "inventory.free_transfer_act";

const TITLE: &str = "Акт приймання-передачі запасів";
const TEMPLATE: &str = include_str!("../../../../templates/free_transfer_act.typ");

/// «Акт приймання-передачі запасів».
pub struct FreeTransferAct;

/// The data of the form (`templates/free_transfer_act.typ`).
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct FreeTransferActData<'a> {
    frame: Frame,
    title: &'static str,
    number: &'a str,
    date: String,
    org: &'a Party,
    approval: Approval,
    warehouse: String,
    responsible: PersonLine,
    /// The name of the recipient as printed (the reference is the header's `recipient`).
    #[serde(rename = "recipient")]
    recipient_name: String,
    kind: &'static str,
    purpose: &'static str,
    basis: String,
    opening: String,
    lines: Table,
    count: usize,
    totals: Vec<(&'static str, String)>,
    words: String,
    accounts: Correspondence,
    vat: String,
    comment: &'a str,
    signatures: Vec<Value>,
}

impl PrintForm for FreeTransferAct {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(FREE_TRANSFER_ACT, TITLE)
            .document(FreeTransfer::CODE)
            .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let doc = document(input, TITLE)?;
        let org = ctx.organization(&doc.org, doc.date)?;
        let h = FreeTransferHeader::read_draft(&doc.header).strict()?;
        let warehouse = warehouse_text(ctx, h.warehouse, doc.date)?;
        let recipient = match h.recipient {
            Some(r) => Some(ctx.party(&r.id(), doc.date)?),
            None => None,
        };
        let rows = doc.table_draft(FreeTransferTables::F.goods).strict()?;
        let costs = rows
            .iter()
            // The cost column of the type: the rows of a posted document are read with the cost of
            // its entries, those of a draft with the estimate of its fill.
            // saturate: a blank estimate of a draft prints as zero, as the form shows it
            .map(|r| r.amount.unwrap_or_default())
            .collect::<Vec<Amount>>();
        let mut table = Table::new(vec![
            Col::center("№"),
            Col::text("Найменування", 2),
            Col::center("Номенкл. номер"),
            Col::center("Од. вим."),
            Col::number("Кількість"),
            Col::number("Ціна, грн"),
            Col::number("Сума, грн"),
        ]);
        let mut total = Amount::ZERO;
        for (i, (row, cost)) in rows.iter().zip(costs).enumerate() {
            let item = item_text(ctx, row.item)?;
            // saturate: a blank quantity of a draft prints as zero
            let qty = row.qty.unwrap_or_default();
            total += cost;
            table.row(vec![
                (i + 1).to_string(),
                item.name,
                item.code,
                item.unit,
                format::qty(qty),
                format::price(unit_price(cost, qty)),
                format::amount(cost),
            ]);
        }
        table.fit_width(data::PORTRAIT_WIDTH_MM);

        let accounts = Correspondence::document(ctx, doc)?;
        let vat_amount: Amount = accounts
            .pairs()
            .iter()
            .filter(|p| p.cr().code() == engine::acc::TAX_LIABILITIES.code())
            .map(|p| p.amount())
            .sum();
        let vat = vat_text(h.recipient_kind, vat_amount);
        let responsible = warehouse.responsible.clone();
        let mut signatures = vec![data::signatory_signature("Передав", responsible.as_ref())];
        signatures.push(match &recipient {
            Some(p) => Signature::head("Прийняв", p).to_json(),
            None => data::signature("Прийняв", "", &engine::kernel::SignatoryName::BLANK),
        });
        let data = FreeTransferActData {
            frame: Frame::document(ctx, doc, TITLE),
            title: TITLE,
            number: &doc.number,
            date: format::date_long(doc.date),
            org: &org,
            approval: approval(&org),
            warehouse: warehouse.with_address(),
            responsible: PersonLine::of(responsible.as_ref()),
            recipient_name: recipient
                .as_ref()
                .map(|p| p.full_name.clone())
                // saturate: a draft without a recipient prints a blank line to fill in by hand
                .unwrap_or_default(),
            // saturate: a blank kind of a draft prints blank
            kind: h.recipient_kind.map_or("", RecipientKind::label),
            // saturate: a blank purpose of a draft prints blank
            purpose: h.purpose.map_or("", TransferPurpose::label),
            // saturate: the supporting document is a header text field; if blank, it prints blank
            basis: h.supporting_document.unwrap_or_default(),
            opening: "Цим актом організація безоплатно передає, а отримувач приймає наведені нижче запаси.".to_string(),
            lines: table,
            count: rows.len(),
            totals: vec![("Усього", format::amount(total))],
            words: words::words_uah(total),
            accounts,
            vat,
            comment: &doc.comment,
            signatures,
        };
        source(TEMPLATE, &data, data::document_file_name(TITLE, doc))
    }
}

/// The VAT of the transfer as the act states it.
fn vat_text(kind: Option<RecipientKind>, vat: Amount) -> String {
    let amount = || format!("{} грн ({})", format::amount(vat), words::words_uah(vat));
    match kind {
        Some(RecipientKind::Defense) => {
            "не є постачанням, податкова накладна не складається (п. 32-1 підрозд. 2 розд. XX ПКУ, абз. 4)".to_string()
        }
        Some(RecipientKind::Charity) if !vat.is_zero() => format!(
            "постачання звільнене (пп. 197.1.15 ПКУ); податкові зобов'язання за пп. «б» п. 198.5 ПКУ — {}",
            amount()
        ),
        Some(RecipientKind::Ordinary | RecipientKind::StateCommunity) if !vat.is_zero() => format!(
            "постачання (пп. 14.1.191 ПКУ); база — не нижча за ціну придбання (п. 188.1 ПКУ); податкові зобов'язання — {}",
            amount()
        ),
        Some(
            RecipientKind::Charity | RecipientKind::Ordinary | RecipientKind::StateCommunity,
        )
        | None => "податкових зобов'язань немає".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_vat_of_a_transfer_to_the_defence_forces_is_none() {
        assert!(vat_text(Some(RecipientKind::Defense), Amount::ZERO).contains("п. 32-1"));
        assert!(vat_text(Some(RecipientKind::Charity), Amount::from_int(2000)).contains("198.5"));
        assert!(vat_text(None, Amount::ZERO).contains("немає"));
    }
}
