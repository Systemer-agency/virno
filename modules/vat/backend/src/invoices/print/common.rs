//! What the print forms of the tax invoice and of the adjustment calculation share beyond the
//! official form itself ([`super::blank`]): the reference lines printed below it. These are the
//! ЄРПН state, the person who drew up the document with their position, the contract, and the buyer
//! as kept in the books when the form shows a conditional buyer.

use engine::prelude::*;
use print::format;
use serde_json::Value;

use crate::invoices::registers::erpn::{self, ErpnStatus, Submitted};

/// Shared blocks of the VAT forms (`#import "/vat.typ": *`).
pub const VAT_TYP: &str = include_str!("../../../templates/vat.typ");

/// The buyer name on the form for supplies to a non-payer (п. 12 Порядку заповнення ПН).
pub const NON_PAYER: &str = "Неплатник";

/// The state of a document in ЄРПН as printed below the form. It has no dates relative to today, so
/// the form is the same whenever it is printed.
pub fn erpn_line(ctx: &PrintCtx<'_>, doc: &Document) -> Result<String> {
    let Some(rec) = erpn::submission(ctx, &doc.id)? else {
        return Ok(ErpnStatus::NotSubmitted.label().to_string() + " в ЄРПН");
    };
    let submitted = format::date(rec.submitted_at);
    Ok(match rec.status {
        Submitted::Registered => {
            let mut s = "Зареєстровано в ЄРПН".to_string();
            if let Some(on) = rec.registered_at {
                s.push_str(&format!(" {}", format::date(on)));
            }
            if let Some(n) = rec.reg_number.filter(|n| !n.is_empty()) {
                s.push_str(&format!(", реєстраційний номер {n}"));
            }
            s
        }
        Submitted::Suspended => format!("Реєстрацію в ЄРПН зупинено (подано {submitted})"),
        Submitted::Rejected => format!("Не прийнято до реєстрації в ЄРПН (подано {submitted})"),
        Submitted::AwaitingBuyer => {
            format!("Надіслано покупцю для реєстрації в ЄРПН {submitted}")
        }
    })
}

/// The person who drew up the document: position, «Власне ім'я ПРІЗВИЩЕ» and РНОКПП
/// ([`crate::invoices::queries::composer`]). The name and the РНОКПП on the form are `HBOS` /
/// `HKBOS` of the values; the position is not a detail of the form and goes to the reference lines.
pub fn composer(ctx: &PrintCtx<'_>, doc: &Document) -> Result<Value> {
    Ok(crate::invoices::queries::composer::resolve(ctx, &doc.org, doc.date)?.to_json())
}

/// The contract as printed: «Договір № … від …» by its number and date, the name of a contract
/// without a number.
pub fn contract_text(ctx: &PrintCtx<'_>, doc: &Document) -> Result<String> {
    // Reads the contract of a tax invoice or an adjustment (the field has the same name in both
    // headers).
    let Some(id) = engine::typed::TypedRow::read(
        &doc.header,
        crate::invoices::documents::tax_invoice::TaxInvoiceHeader::F.contract,
    )?
    else {
        return Ok(String::new());
    };
    let Some(item) = ctx.catalog_item_opt(&id.id())? else {
        return Ok(String::new());
    };
    // By its number and date (`engine::core_catalogs::contract_caption`).
    engine::core_catalogs::contract_caption_of(&item)
}

/// The counterparty as kept in the books («Товариство «Б», код за ЄДРПОУ 41111111»), printed
/// for reference when the blank names a conditional party (a non-payer, a nonresident) instead
/// of it: `blank_name` — the name on the blank, `blank_ipn` — the ІПН on the blank.
pub fn party_in_books(
    ctx: &PrintCtx<'_>,
    counterparty: Option<Id>,
    date: chrono::NaiveDate,
    blank_ipn: &str,
) -> Result<String> {
    let Some(id) = counterparty else {
        return Ok(String::new());
    };
    let p = ctx.party(&id, date)?;
    if !p.ipn.is_empty() && p.ipn == blank_ipn {
        return Ok(String::new());
    }
    let mut out = p.full_name.clone();
    if !p.code.is_empty() {
        out.push_str(&format!(", {} {}", p.code_caption(), p.code));
    }
    Ok(out)
}

/// The display text of a field enumeration value.
pub fn enum_label(options: &[(&str, &str)], code: &str) -> String {
    options
        .iter()
        .find(|(c, _)| *c == code)
        .map(|(_, l)| l.to_string())
        // saturate: a code that is not one of the options has no label
        .unwrap_or_default()
}
