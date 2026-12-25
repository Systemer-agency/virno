//! «Довідка до митної декларації», the default print form of «Митна декларація (імпорт)»
//! (`trade.customs_declaration`): an accounting certificate of the customs payments of an import
//! declaration. The customs declaration itself is issued by the customs authority in the form
//! approved by the Cabinet of Ministers resolution № 450 of 21.05.2012; this certificate records it
//! in the books.
//!
//! Content: the organization, the number and date, the customs declaration number, the customs, the
//! supplier and contract of the import receipt, the contract currency and the NBU rate on the date
//! of the declaration; for every item the invoice value, the costs included in the customs value,
//! the customs value, the duty rate and duty, the excise, the VAT base (ПКУ п. 190.1) and the VAT;
//! the totals of customs payments in words; the postings; and the signatures of the director and
//! the chief accountant (Art. 9 of Law 996-XIV). Landscape A4.

use engine::core_catalogs::VAT_RATES;
use engine::prelude::*;
use kernel::{Currency, FxRate};
use print::data::{self, Col, Table};
use print::generic::{entries_table, responsible_signatures};
use print::{format, words};

use engine::typed::{Currencies, FieldSet, TypedRow};

use super::super::model::{CustomsDeclarationHeader, CustomsDeclarationTables};
use crate::documents::codes::CUSTOMS_DECLARATION;
use crate::documents::common::UAH;
use crate::documents::purchase_receipt::PurchaseReceiptHeader;
use crate::print::common::{currency_short, document_reference, item_name_unit, warehouse_of};

/// Code of the form.
pub const CUSTOMS_SUMMARY: &str = "trade.customs_summary";

const TEMPLATE: &str = include_str!("../../../../templates/customs_summary.typ");

/// «Довідка до митної декларації».
pub struct CustomsSummary;

/// Printed VAT rate: `20%`, `Звільнено від ПДВ (ст. 197, підрозд. 2 розд. XX ПКУ)`.
fn vat_rate_text(code: &str) -> String {
    VAT_RATES
        .iter()
        .find(|(c, _)| *c == code)
        .map(|(_, label)| label.to_string())
        .unwrap_or_else(|| code.to_string())
}

/// Sums of the declaration rows.
#[derive(Default)]
struct CustomsSums {
    invoice: Amount,
    additions: Amount,
    customs_value: Amount,
    duty: Amount,
    excise: Amount,
    base: Amount,
    vat: Amount,
}

impl PrintForm for CustomsSummary {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(CUSTOMS_SUMMARY, "Довідка до митної декларації")
            .document(CUSTOMS_DECLARATION)
            .default_form()
            .landscape()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let PrintInput::Document(doc) = input else {
            return Err(Error::internal(
                "«Довідка до митної декларації» друкується з документа",
            ));
        };
        let title = "Довідка до митної декларації";
        let org = ctx.organization(&doc.org, doc.date)?;
        let h = CustomsDeclarationHeader::read_draft(&doc.header).strict()?;
        // The receipts of the rows are of one contract: the supplier and the contract — of the
        // first.
        let receipt = match super::super::receipt_id(doc)? {
            Some(id) => ctx.document_opt(&id)?,
            None => None,
        };
        let currency = match h.currency {
            Some(c) => ctx.catalog_item(&c.id())?.code,
            None => UAH.to_string(),
        };
        let foreign = currency != UAH;
        // The rate of the contract currency, a positive one: the declaration shows it only for a
        // foreign currency.
        let rate = match h.rate {
            Some(r) if foreign => Some(
                FxRate::parse(
                    Currency::parse(&currency).map_err(|e| Error::validation(e.to_string()))?,
                    &r.to_string(),
                    None,
                )
                .map_err(|e| Error::validation(e.to_string()))?,
            ),
            _ => None,
        };
        let (supplier, import_contract) = match &receipt {
            Some(r) => (
                match r.header.read(PurchaseReceiptHeader::F.counterparty)? {
                    Some(cp) => ctx.catalog_item(&cp.id())?.name,
                    None => String::new(),
                },
                crate::print::common::contract_text(
                    ctx,
                    r,
                    PurchaseReceiptHeader::F.contract.name(),
                )?,
            ),
            None => (String::new(), String::new()),
        };
        let customs = match h.counterparty {
            Some(cp) => ctx.catalog_item(&cp.id())?.name,
            None => String::new(),
        };

        let cur = currency_short(&currency);
        let mut table = Table::new(vec![
            Col::center("№"),
            Col::text("Товар", 1),
            Col::center("Од. вим."),
            Col::number("Кількість"),
            Col::number(&format!("Фактурна вартість, {cur}")),
            Col::number("Витрати до митної вартості, грн"),
            Col::number("Митна вартість, грн"),
            Col::number("Ставка мита, %"),
            Col::number("Ввізне мито, грн"),
            Col::number("Акцизний податок, грн"),
            Col::number("База оподаткування ПДВ, грн"),
            Col::center("Ставка ПДВ"),
            Col::number("ПДВ, грн"),
        ])
        .size(75)
        .numbers();
        let mut s = CustomsSums::default();
        let rows = doc
            .table_draft_in(CustomsDeclarationTables::F.goods, &Currencies::of(ctx))
            .strict()?;
        // saturate: a blank amount of a row prints zero, as the form shows it
        let z = |a: Option<Amount>| a.unwrap_or(Amount::ZERO);
        for (i, row) in rows.iter().enumerate() {
            let (name, unit) = item_name_unit(ctx, row.item.map(|r| r.id()))?;
            let invoice = z(row.invoice_value.map(|a| a.amount()));
            let additions = z(row.additions);
            let customs_value = z(row.customs_value);
            let duty = z(row.duty);
            let excise = z(row.excise);
            let base = z(row.vat_base);
            let vat = z(row.vat);
            s.invoice += invoice;
            s.additions += additions;
            s.customs_value += customs_value;
            s.duty += duty;
            s.excise += excise;
            s.base += base;
            s.vat += vat;
            table.row(vec![
                (i + 1).to_string(),
                name,
                unit,
                // saturate: a row without a quantity prints zero
                format::qty(row.qty.unwrap_or(Qty::ZERO)),
                format::amount(invoice),
                format::amount_or_blank(additions),
                format::amount(customs_value),
                row.duty_rate
                    .map(|r| format::decimal(r.value(), 0, 2))
                    // saturate: a row without a duty rate prints blank
                    .unwrap_or_default(),
                format::amount_or_blank(duty),
                format::amount_or_blank(excise),
                format::amount(base),
                // saturate: a row without a rate prints none
                vat_rate_text(row.vat_rate.map_or("", |r| r.code())),
                format::amount_or_blank(vat),
            ]);
        }
        table.bold_row(vec![
            String::new(),
            "Разом".into(),
            String::new(),
            String::new(),
            format::amount(s.invoice),
            format::amount_or_blank(s.additions),
            format::amount(s.customs_value),
            String::new(),
            format::amount_or_blank(s.duty),
            format::amount_or_blank(s.excise),
            format::amount(s.base),
            String::new(),
            format::amount_or_blank(s.vat),
        ]);
        table.fit_width(data::LANDSCAPE_WIDTH_MM);

        let payments = s.duty + s.excise + s.vat;
        let entries = ctx.document_entries(doc)?;
        let (entries_json, _) = entries_table(&entries);
        let mut frame = data::document_frame(ctx, doc, title);
        frame["landscape"] = json!(true);
        let data = json!({
            "frame": frame,
            "title": title,
            "number": doc.number,
            "date": format::date_long(doc.date),
            "org": org,
            // saturate: a draft without the number of the declaration prints none
            "declaration": h.declaration_number.unwrap_or_default(),
            "declarationDate": format::date(doc.date),
            "customs": customs,
            "supplier": supplier,
            "importContract": import_contract,
            "receipt": super::super::receipt_ids(doc)?
                .iter()
                .map(|id| document_reference(ctx, id))
                .collect::<Result<Vec<_>>>()?
                .join("; "),
            "warehouse": warehouse_of(ctx, doc)?.0,
            "currency": if foreign { currency.clone() } else { String::new() },
            "rate": match rate {
                Some(r) => format::rate(r.rate()),
                None => String::new(),
            },
            // saturate: a draft without the account of the payments prints none
            "account": h.customs_account.map(|a| a.code().to_string()).unwrap_or_default(),
            "lines": table.to_json(),
            "totals": [
                ["Митна вартість", format::amount(s.customs_value)],
                ["Ввізне мито", format::amount(s.duty)],
                ["Акцизний податок", format::amount_or_blank(s.excise)],
                ["ПДВ", format::amount(s.vat)],
                ["Усього митних платежів", format::amount(payments)],
            ],
            "words": words::words_uah(payments),
            "vatWords": words::vat_words_uah(s.vat),
            "entries": if entries.is_empty() { Value::Null } else { entries_json },
            "signatures": responsible_signatures(&org),
            "comment": doc.comment,
        });
        Ok(PrintSource::new(
            TEMPLATE,
            data,
            data::document_file_name(title, doc),
        ))
    }
}
