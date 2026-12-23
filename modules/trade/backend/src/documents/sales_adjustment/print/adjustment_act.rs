//! «Акт коригування вартості поставки»: the default print form of «Коригування реалізації»
//! (`trade.sales_adjustment`).
//!
//! This primary document has no official form; the parties draw it up with the mandatory details of
//! Art. 9 of Law 996-XIV and п. 2.3 of Положення № 88: the title, number and date; the supplier
//! (the organization) and the buyer with codes, tax status, addresses and bank accounts; the
//! contract; the original waybill and the agreement the change rests on; the content and volume of
//! the operation (every row with the quantity and price before and after the change, prices without
//! VAT for documents with VAT, and the decrease); the decrease without VAT, its VAT and the total;
//! the total in words; and the representatives of both parties with places to sign. The act is the
//! basis of the entries Dt 704 Ct 361 and Dt 643 Ct 704 and of the «Розрахунок коригування» to the
//! tax invoice of the sale (п. 192.1 ПКУ).

use engine::prelude::*;
use engine::typed::TypedRow;

use super::super::model::{AdjustmentGoodsRow, SalesAdjustmentHeader};
use print::data::{self, Col, Table};
use print::{format, words};

use crate::documents::codes::SALES_ADJUSTMENT;
use crate::documents::common::{VatMode, doc_vat_mode};
use crate::documents::sales_adjustment::TABLES as ADJUSTMENT_TABLES;
use crate::documents::sales_adjustment::lines::doc_changes;
use crate::print::common::{
    PrintLine, RESPONSIBLE_NOTE, Sums, contract_currency, contract_text, currency_suffix,
    director_signature, document_reference, item_name_unit, party_of, totals, vat_words,
};

/// Code of the form.
pub const ADJUSTMENT_ACT: &str = "trade.adjustment_act";

const TEMPLATE: &str = include_str!("../../../../templates/adjustment_act.typ");

/// «Акт коригування вартості поставки».
pub struct AdjustmentAct;

/// Price per unit without VAT of an amount (the price itself when there is no VAT in it).
fn net_price(price: Price, qty: Qty, net: Amount, vat: Amount, mode: VatMode) -> Price {
    if mode == VatMode::Included && !vat.is_zero() {
        // saturate: a line of zero quantity prints its price as entered
        net.unit_price(qty).unwrap_or(price)
    } else {
        price
    }
}

impl PrintForm for AdjustmentAct {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(ADJUSTMENT_ACT, "Акт коригування вартості поставки")
            .document(SALES_ADJUSTMENT)
            .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let PrintInput::Document(doc) = input else {
            return Err(Error::internal(
                "«Акт коригування вартості поставки» друкується з документа",
            ));
        };
        let title = "Акт коригування вартості поставки";
        let currency = contract_currency(ctx, doc, "contract")?;
        let org = ctx.payee(doc, "contract", currency.as_str())?;
        let buyer = party_of(ctx, doc, "counterparty")?;
        let mode = doc_vat_mode(ctx, doc)?;
        let rates = engine::vat::VatRates::on(ctx, doc.date)?;
        let with_vat = mode != VatMode::None;
        let no_vat = crate::print::common::no_vat_phrase(ctx, doc)?;
        let cur = currency_suffix(currency);
        let price_kind = if with_vat { " без ПДВ" } else { "" };
        let mut table = Table::new(vec![
            Col::center("№"),
            Col::text("Товар (робота, послуга)", 1),
            Col::center("Од. вим."),
            Col::number("Кількість до"),
            Col::number(&format!("Ціна до{price_kind}{cur}")),
            Col::number("Кількість після"),
            Col::number(&format!("Ціна після{price_kind}{cur}")),
            Col::number(&format!("Зменшення{price_kind}{cur}")),
        ]);
        let mut lines: Vec<PrintLine> = Vec::new();
        let changes = doc_changes(&rates, doc, mode)?;
        for t in ADJUSTMENT_TABLES {
            for (i, row) in doc.rows(t).iter().enumerate() {
                let (before, after, decrease) = changes
                    .get(&(t, i))
                    .copied()
                    .ok_or_else(|| Error::internal("a row of the adjustment without its change"))?;
                // The goods and the services rows share the keys of the fields.
                let g = AdjustmentGoodsRow::F;
                let (name, unit) = item_name_unit(ctx, row.read(g.item)?.map(|r| r.id()))?;
                let (qb, q) = (
                    // saturate: a blank quantity in a row prints as zero, as the form shows it
                    row.read(g.qty_before)?.unwrap_or_default(),
                    // saturate: a blank quantity in a row prints as zero, as the form shows it
                    row.read(g.qty)?.unwrap_or_default(),
                );
                let (price_before, price) = (
                    // saturate: a blank price in a row prints as zero, as the form shows it
                    row.read(g.price_before)?.unwrap_or_default(),
                    // saturate: a blank price in a row prints as zero, as the form shows it
                    row.read(g.price)?.unwrap_or_default(),
                );
                let pb = net_price(price_before, qb, before.net(), before.vat, mode);
                let pa = net_price(price, q, after.net(), after.vat, mode);
                table.row(vec![
                    (lines.len() + 1).to_string(),
                    name.clone(),
                    unit.clone(),
                    format::qty(qb),
                    format::price(pb),
                    format::qty(q),
                    format::price(pa),
                    format::amount(decrease.net()),
                ]);
                lines.push(PrintLine {
                    name,
                    unit,
                    qty: q,
                    price: pa,
                    net: decrease.net(),
                    vat: decrease.vat,
                    total: decrease.total,
                    rate: row
                        .read(g.change.vat_rate)?
                        // saturate: a row without a rate prints none
                        .map_or_else(String::new, |r| r.code().to_string()),
                    name_en: String::new(),
                    unit_en: String::new(),
                });
            }
        }
        table.fit_width(data::PORTRAIT_WIDTH_MM);
        let sums = Sums::of(&lines, currency);
        let mut totals = totals(&lines, sums, with_vat);
        // The totals are the decrease: «Зменшення без ПДВ», «ПДВ», «Усього зменшення з ПДВ».
        if let Some(rows) = totals.as_array_mut() {
            for r in rows.iter_mut() {
                if let Some(label) = r.get(0).and_then(Value::as_str) {
                    let renamed = match label {
                        "Разом без ПДВ" => Some("Зменшення без ПДВ".to_string()),
                        "Усього з ПДВ" => Some("Усього зменшення з ПДВ".to_string()),
                        "Усього" => Some("Усього зменшення".to_string()),
                        _ => None,
                    };
                    if let Some(l) = renamed {
                        r[0] = json!(l);
                    }
                }
            }
        }
        let sale = match doc
            .header
            .read(super::super::model::SalesAdjustmentHeader::F.sale)?
            .map(|r| r.id())
            .or(doc.based_on)
        {
            Some(id) => document_reference(ctx, &id)?,
            None => String::new(),
        };
        // saturate: a buyer that is not found prints blank
        let buyer_name = buyer.as_ref().map(|b| b.name.clone()).unwrap_or_default();
        let statement = format!(
            "Постачальник {} і Покупець {} погодили зменшення вартості поставки{}. Вартість поставки зменшено на {}{}. На суму зменшення зменшується заборгованість Покупця (або збільшується його переплата).",
            org.name,
            buyer_name,
            if sale.is_empty() {
                String::new()
            } else {
                format!(" за документом {sale}")
            },
            words::words_lower(sums.total_cur()),
            if with_vat {
                format!(", {}", words::vat_words(sums.vat_cur()))
            } else {
                format!(", {no_vat}")
            },
        );
        let data = json!({
            "frame": data::document_frame(ctx, doc, title),
            "title": title,
            "subtitle": "(зміна ціни після постачання)",
            "number": doc.number,
            "date": format::date_long(doc.date),
            "supplier": org,
            "buyer": buyer,
            "contract": contract_text(ctx, doc, "contract")?,
            "sale": sale,
            "basis": doc.header.text_at(SalesAdjustmentHeader::F.basis)?,
            "currency": currency,
            "lines": table.to_json(),
            "count": lines.len(),
            "totals": totals,
            "words": words::words(sums.total_cur()),
            "vatWords": vat_words(&lines, sums, with_vat, &no_vat),
            "statement": statement,
            "signatures": [
                director_signature("Від Постачальника*", &org),
                data::signature("Від Покупця", "", &engine::kernel::SignatoryName::BLANK),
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
