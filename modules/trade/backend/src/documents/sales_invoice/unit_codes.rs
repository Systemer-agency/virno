//! VIN codes and IMEI of the units sold, under пп. «е» п. 201.1 ПКУ as amended by Закон № 5064-IX
//! від 11.11.2026 (in force from 01.01.2027): «У податковій накладній, що складається за операціями
//! з постачання транспортних засобів, що класифікуються в товарних позиціях 8702–8705 згідно з УКТ
//! ЗЕД, зазначається ідентифікаційний номер транспортного засобу (VIN-код), а за операціями з
//! постачання смартфонів, що класифікуються за кодом 8517 13 00 00 згідно з УКТ ЗЕД, та інших
//! телефонів … за кодом 8517 14 00 00 … – міжнародний ідентифікатор мобільного обладнання (IMEI)
//! кожної одиниці таких товарів».
//!
//! The units are known at the sale: a goods row of a VAT payer whose item is in the core list
//! `vat_unit_code_goods` on the sale date (`engine::vat::unit_codes`) states the code of every
//! unit, and the sale's tax invoice takes the codes from it (`mod-vat` generator). A vehicle has one
//! VIN code, a phone one or several IMEI joined with «/»; how many of them are needed is a dated
//! norm, compared with «IMEI на одиницю» of the item card (`engine::vat::unit_codes`). A quantity
//! that is not whole has no units to name. Codes are required only when a
//! tax invoice is drawn up on the date of the sale: a sale covered in full by earlier advances is
//! no first event (п. 187.1 ПКУ). A code of neither format is accepted if the accountant confirms
//! it.

use engine::core_catalogs::ItemData;
use engine::notice::Notice;
use engine::prelude::*;
use engine::typed::{DocDraft, TypedRow};
use engine::vat::VatRate;
use engine::vat::unit_codes::{
    ImeiFinding, Requirement, count_error, each_unit, imei_findings, imei_rule, joined_vin,
    other_kind, repeated_imei, requirement_in,
};
use kernel::values::unit_codes::{UnitCodeKind, UnitCodes};

use super::model::{SalesInvoice, SalesInvoiceHeader, SalesInvoiceTables};
use crate::documents::common::{GOODS, item_card};
use crate::documents::model::{LineFields, SaleGoodsRow};
use crate::rules::TradeNotice;

/// The УКТ ЗЕД code on an item card (`""` if blank).
fn card_code(card: &CatalogItem) -> Result<String> {
    Ok(match card.data.read(ItemData::F.uktzed)? {
        Some(c) => c.trim().to_string(),
        None => String::new(),
    })
}

/// What the list `list` requires for the goods of card `item`, and the card's УКТ ЗЕД code.
fn requirement_of(
    list: &[engine::vat::unit_codes::UnitCodeGoodsRow],
    item: Option<&CatalogItem>,
) -> Result<(Requirement, String)> {
    let Some(card) = item else {
        return Ok((Requirement::None, String::new()));
    };
    let code = card_code(card)?;
    Ok((requirement_in(list, &code), code))
}

/// The goods list in force on the document date for its organization: empty for a non-payer of VAT
/// (no tax invoice) and before the first version.
fn list_for(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
) -> Result<Vec<engine::vat::unit_codes::UnitCodeGoodsRow>> {
    if !ctx.is_vat_payer(&doc.org, doc.date)? {
        return Ok(Vec::new());
    }
    // Reads the norm-list by its typed key (a bounded read; the core's `goods_on` reads the same).
    Ok(
        match engine::norms::keys::VAT_UNIT_CODE_GOODS.version(ctx, doc.date)? {
            Some((rows, _)) => rows,
            None => Vec::new(),
        },
    )
}

/// A row that never enters a tax invoice (ст. 196, п. 201.1 ПКУ).
fn not_object(row: &Row) -> Result<bool> {
    Ok(row.read(LineFields::F.vat_rate)? == Some(VatRate::NotObject))
}

/// Whether the «VIN / IMEI» column of the goods is shown (`unitCodesShown` in the header): yes if a
/// goods row is named by the list or its code does not tell, or a row already has codes.
pub(super) fn shown(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<bool> {
    let list = list_for(ctx, doc)?;
    let f = SaleGoodsRow::F;
    for row in doc.rows(GOODS) {
        if !row.blank_at(f.unit_codes) {
            return Ok(true);
        }
        if list.is_empty() || not_object(row)? {
            continue;
        }
        let card = match row.read(f.item)? {
            Some(item) => ctx.catalog_item_opt(&item.id())?,
            None => None,
        };
        if !matches!(requirement_of(&list, card.as_ref())?.0, Requirement::None) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Rewrites the codes of the goods rows in a single form (`fill`): a VIN in capital letters, an
/// IMEI without hyphens, «, » between the codes. A value that is not a list of codes stays as
/// typed; the error of [`check`] names it.
pub(super) fn normalize(doc: &mut Document) {
    let name = SaleGoodsRow::F.unit_codes.name();
    for row in doc.rows_mut(GOODS).iter_mut() {
        let Some(text) = row.get(name).and_then(|v| v.as_str()) else {
            continue;
        };
        if let Ok(codes) = UnitCodes::parse(text) {
            let v = if codes.is_empty() {
                serde_json::Value::Null
            } else {
                serde_json::Value::String(codes.to_string())
            };
            row.insert(name.to_string(), v);
        }
    }
}

/// Errors in the codes of the goods rows ([`super::invariants`]): a row the list names states the
/// codes of its kind for every unit; a row of other goods states none; one IMEI does not stand in
/// two rows.
pub(super) fn check(
    doc: &DocDraft<SalesInvoice>,
    ctx: &dyn engine::BoundedReads,
    errors: &mut Vec<FieldError>,
) -> Result<()> {
    let (t, f) = (SalesInvoiceTables::F.goods, SaleGoodsRow::F);
    // Marks a row whose text is not a list of VIN codes or IMEI (reading the draft leaves it
    // blank).
    let mut malformed = vec![false; doc.tables.goods.len()];
    for (i, row) in doc.doc.rows(GOODS).iter().enumerate() {
        if let Err(Error::Validation { messages }) = row.read(f.unit_codes) {
            for m in messages {
                errors.push(t.row_error(i, f.unit_codes, m.message));
            }
            if let Some(m) = malformed.get_mut(i) {
                *m = true;
            }
        }
    }
    let list = list_for(ctx, &doc.doc)?;
    if list.is_empty() {
        return Ok(());
    }
    // A sale covered in full by advances is no first event: no tax invoice is drawn up on its date,
    // so the law asks for no codes (an advance in 2026 and a shipment in 2027).
    let covered = covered_by_advance(ctx, doc)?;
    let imei = imei_rule(ctx, doc.doc.date)?;
    // The rows of phones with their IMEI.
    let mut phones: Vec<(usize, UnitCodes)> = Vec::new();
    for (i, row) in doc.tables.goods.iter().enumerate() {
        if row.line.vat_rate == Some(VatRate::NotObject) || malformed.get(i) == Some(&true) {
            continue;
        }
        let card = match row.item {
            Some(item) => item_card(ctx, item)?,
            None => None,
        };
        let name = match &card {
            Some(c) => c.name.clone(),
            None => String::new(),
        };
        let (req, code) = requirement_of(&list, card.as_ref())?;
        let codes = match &row.unit_codes {
            Some(c) => c.clone(),
            None => UnitCodes::EMPTY,
        };
        if let Requirement::None = req {
            if !codes.is_empty() {
                errors.push(t.row_error(
                    i,
                    f.unit_codes,
                    format!(
                        "VIN-код або IMEI зазначають лише для транспортних засобів і телефонів, для яких їх вимагає пп. «е» п. 201.1 ПКУ; код УКТ ЗЕД «{name}» — {}",
                        if code.is_empty() { "не заповнено" } else { code.as_str() }
                    ),
                ));
            }
            continue;
        }
        // The law names no format, so a code of neither format is accepted when the accountant
        // confirms it; otherwise an error says why.
        if row.unit_codes_confirmed != Some(true)
            && let Some(n) = codes.non_standard().next()
        {
            errors.push(
                Notice::on(
                    TradeNotice::UnitCodesNonStandard,
                    t.row_error(
                        i,
                        f.unit_codes,
                        format!(
                            "{}. Якщо код одиниці справді такий (старий чи саморобний транспортний засіб, телефон з нестандартним IMEI), позначте «Нестандартні коди підтверджено»",
                            n.problem()
                        ),
                    ),
                )
                .into(),
            );
            continue;
        }
        let Requirement::Required(kind) = req else {
            continue;
        };
        if let Some(wrong) = codes.not_of(kind).next() {
            errors.push(t.row_error(
                i,
                f.unit_codes,
                format!(
                    "«{name}» (код УКТ ЗЕД {code}) потребує {} (пп. «е» п. 201.1 ПКУ), а «{wrong}» — {}",
                    kind.label(),
                    other_kind(kind).label()
                ),
            ));
            continue;
        }
        if let Some(text) = joined_vin(kind, &codes) {
            errors.push(t.row_error(i, f.unit_codes, text));
            continue;
        }
        if kind == UnitCodeKind::Imei {
            phones.push((i, codes.clone()));
            if let Some(card) = &card {
                for finding in imei_findings(imei, card, &codes)? {
                    if let ImeiFinding::Error(text) = finding {
                        errors.push(t.row_error(i, f.unit_codes, text));
                    }
                }
            }
        }
        if covered {
            continue;
        }
        let Some(qty) = row.line.qty.filter(|q| q.is_positive()) else {
            continue;
        };
        if !qty.decimal().fract().is_zero() {
            errors.push(t.row_error(
                i,
                LineFields::F.qty,
                format!(
                    "«{name}»: у податковій накладній зазначається {} (пп. «е» п. 201.1 ПКУ) — кількість має бути цілим числом",
                    each_unit(kind)
                ),
            ));
            continue;
        }
        // The row names every unit: as many units with codes as the whole quantity.
        if codes.units() != qty {
            errors.push(t.row_error(
                i,
                f.unit_codes,
                count_error(
                    kind,
                    qty,
                    &codes,
                    &format!("«{name}»: у податковій накладній зазначається"),
                ),
            ));
        }
    }
    for (i, text) in repeated_imei(phones.iter().map(|(i, c)| (*i, c))) {
        errors.push(t.row_error(i, f.unit_codes, text));
    }
    Ok(())
}

/// Whether the buyer's earlier payments cover the whole total of the sale: the payment was then the
/// first event of all of it (п. 187.1 ПКУ), its tax invoices were drawn up on the payment dates and
/// none is drawn up on the date of the sale. This is the same part that the posting closes on 643
/// ([`crate::documents::common::first_event_cover`], with its limit by the VAT of the advance).
fn covered_by_advance(
    ctx: &dyn engine::BoundedReads,
    doc: &DocDraft<SalesInvoice>,
) -> Result<bool> {
    let (Some(counterparty), Some(contract), Some(total)) = (
        doc.header.counterparty,
        doc.header.contract,
        doc.totals.total,
    ) else {
        return Ok(false);
    };
    if !total.is_positive() {
        return Ok(false);
    }
    let (cover, _) = crate::documents::common::first_event_cover(
        ctx,
        (&doc.doc.org, &doc.doc.id),
        (
            &counterparty.id(),
            &contract.id(),
            engine::settlements::invoice_key(ctx, &doc.doc, counterparty)?,
        ),
        !total.currency().is_uah(),
        (doc.doc.moment(), doc.doc.date),
        total,
    )?;
    Ok(cover >= total.amount())
}

/// Warnings for the goods rows: a УКТ ЗЕД code that does not tell whether a tax invoice names their
/// units ([`Requirement::Ambiguous`]); phones with fewer or more IMEI than their card says; and
/// non-standard codes the accountant confirmed.
pub(super) fn warnings(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<Vec<Notice>> {
    let list = list_for(ctx, doc)?;
    let mut out = Vec::new();
    if list.is_empty() {
        return Ok(out);
    }
    let f = SaleGoodsRow::F;
    let imei = imei_rule(ctx, doc.date)?;
    for (i, row) in doc.rows(GOODS).iter().enumerate() {
        if not_object(row)? {
            continue;
        }
        let card = match row.read(f.item)? {
            Some(item) => ctx.catalog_item_opt(&item.id())?,
            None => None,
        };
        let (req, code) = requirement_of(&list, card.as_ref())?;
        let label = crate::documents::common::row_label("Товари", i);
        if let Some(n) = req.notice(&code, |w| {
            FieldError::new(
                format!("{GOODS}[{i}].{}", f.item.name()),
                format!("{label}: {w}"),
            )
        }) {
            out.push(n);
        }
        if req.required() == Some(UnitCodeKind::Imei)
            && let Some(card) = &card
            && let Some(codes) = row.read(f.unit_codes)?
        {
            for finding in imei_findings(imei, card, &codes)? {
                if let ImeiFinding::Warning(notice, text) = finding {
                    out.push(Notice::on(
                        notice,
                        FieldError::new(
                            format!("{GOODS}[{i}].{}", f.unit_codes.name()),
                            format!("{label}: {text}"),
                        ),
                    ));
                }
            }
        }
        if row.read(f.unit_codes_confirmed)? == Some(true)
            && let Some(codes) = row.read(f.unit_codes)?
        {
            let odd: Vec<&str> = codes.non_standard().map(|n| n.as_str()).collect();
            if !odd.is_empty() {
                out.push(Notice::on(
                    crate::rules::notices::TradeNotice::UnitCodesConfirmedNonStandard,
                    FieldError::new(
                        format!("{GOODS}[{i}].{}", f.unit_codes.name()),
                        format!(
                            "{label}: коди {} не мають формату VIN-коду (17 знаків) чи IMEI (15 цифр з контрольною цифрою) — підтверджено бухгалтером; у податковій накладній вони підуть як є",
                            odd.join(", ")
                        ),
                    ),
                ));
            }
        }
    }
    Ok(out)
}

/// The header field that shows the column «VIN / IMEI».
pub(super) const SHOWN: &str = SalesInvoiceHeader::F.unit_codes_shown.name();
