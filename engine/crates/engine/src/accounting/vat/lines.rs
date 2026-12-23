//! The VAT rate of the lines of a document is one derived field (VAT-G9). The rate of a line is
//! derived from its item, the status of the seller on the date of the document and the contract
//! **until the accountant changes it by hand** (`engine::meta::derived`, the mark `manualFields` of
//! the row). The rule [`derive_line_rate`] (`item.lineVatRate`) is the only place with this logic.
//! Every document with lines that declare `vatRate` as `derived(LINE_RATE_RULE, …)` shares it: the
//! trade documents, consignment and processing, the Z-report and the delivery of retail. The
//! platform derives the field on `doc.new`, `doc.recalculate`, `doc.save` (posting included) and
//! `doc.copy`, and a change of the item, the counterparty or the contract derives it again. No
//! module writes the rate itself.
//!
//! The rule, in order:
//!
//! 1. **the seller is not a VAT payer** on the date (axis (а) of [`super::line_vat_treatment`]: the
//!    organization on the customer side, the counterparty on the supplier side, except a
//!    nonresident): [`VAT_NON_PAYER`] «Без ПДВ — продавець не є платником ПДВ», with no VAT, no tax
//!    invoice and no tax credit (ст. 180, п. 198.6, 201.1 ПКУ), so the column «Ставка ПДВ» never
//!    shows «20 %» next to a VAT of 0,00;
//! 2. **services supplied outside Ukraine** under a contract «місце постачання за межами України»
//!    with a nonresident ([`super::services_supplied_abroad`]): `NOT_OBJECT`, not an object of VAT
//!    (пп. «б» п. 185.1, п. 186.3 ПКУ);
//! 3. **«Без ПДВ» of the prices** of a document with the header field `vatMode` (trade): the
//!    organization is not a VAT payer (ст. 180 ПКУ), or the accountant chose «Без ПДВ» while the
//!    seller is a payer: `EXEMPT` (ст. 196, 197 ПКУ);
//! 4. **an export of goods**, a sale under a contract «Експорт»: `0_export` (пп. 195.1.1 ПКУ); a
//!    service to a nonresident is not an export of goods and keeps the rate of its item;
//! 5. otherwise **the rate of the item** (`item.vatRate`), or else the basic rate on the date of
//!    the document (`VatRates::standard`; пп. «а» п. 193.1 ПКУ).
//!
//! Rules 1 and 4 are forced ([`force_line_rate`], `AppBuilder::derive_force`): they override a rate
//! typed by hand, and give way to the rule once their reason is gone.
//!
//! A type whose line rate is not derived yet (another layer) keeps the recalculation rule
//! [`apply_line_rates`] around its recalculation ([`crate::document::RecalcRules`]). That rule
//! never touches a derived rate.

use serde_json::Value;

use crate::accounting::caps::Cap;
use crate::accounting::catalogs::ItemKind;
use crate::accounting::chart::acc::Item;
use crate::accounting::settlements::Side;
use crate::accounting::tax_profile::TaxProfileReadExt;
use crate::ctx::ReadCtx;
use crate::document::{Document, RecalcPhase};
use crate::error::Result;
use crate::fields::{Fields, Row};
use crate::platform::catalog::CatalogItem;
use crate::platform::meta::derived::DeriveScope;
use crate::typed::Kind;

use super::rates::{VAT_NOT_OBJECT, VAT_ZERO_EXPORT, services_supplied_abroad};
use super::treatment::{VAT_EXEMPT, VAT_NON_PAYER, counterparty_vat_payer, line_vat_treatment};

/// The line rate field.
pub const LINE_RATE: &str = "vatRate";

/// The code of the rule that derives the rate of a line ([`derive_line_rate`],
/// `FieldMeta::derived`).
pub const LINE_RATE_RULE: &str = "item.lineVatRate";

/// The contract field (`contract`) of a document, which the rule reads.
const CONTRACT: &str = "contract";

/// The header field «Ціни» of a trade document (`vatMode`): «Без ПДВ» makes the lines exempt.
const VAT_MODE: &str = "vatMode";

/// The code of «Без ПДВ» in the header field `vatMode`.
const VAT_MODE_NONE: &str = "NONE";

/// Returns the seller side of a document type: `Cap::VatSide`.
fn seller_side_of(app: &crate::platform::app::App, doc_type: &str) -> Option<Side> {
    [Side::Customer, Side::Supplier]
        .into_iter()
        .find(|s| app.document_has(doc_type, Cap::VatSide(crate::accounting::caps::VatSide(*s))))
}

/// Returns the tables of a document type whose lines have a [`LINE_RATE`].
pub fn rated_tables(ctx: &dyn engine::posting::BoundedReads, doc_type: &str) -> Vec<String> {
    rated_tables_of(ctx.app(), doc_type)
}

/// [`rated_tables`] of the application.
pub fn rated_tables_of(app: &crate::platform::app::App, doc_type: &str) -> Vec<String> {
    app.document_meta(doc_type)
        .map(|m| {
            m.tables
                .iter()
                .filter(|t| t.fields.iter().any(|f| f.name == LINE_RATE))
                .map(|t| t.name.clone())
                .collect()
        })
        // saturate: a type without document metadata has no tables
        .unwrap_or_default()
}

/// Returns the card of the item of a line («Номенклатура»; `None` for another catalog or no item).
fn item_card(ctx: &dyn engine::posting::BoundedReads, row: &Row) -> Result<Option<CatalogItem>> {
    Ok(match row.get_id("item")? {
        Some(id) => ctx
            .catalog_item_opt(&id)?
            .filter(|i| i.catalog_type == Item::CODE),
        None => None,
    })
}

/// Returns the rate of the item of a line by the single rule for the item rate
/// ([`super::item_rate`]: the rate of the card, or else the basic rate on the date of `rates`,
/// пп. «а» п. 193.1 ПКУ). A line without an item gets the basic rate.
fn item_rate(rates: &super::VatRates, item: Option<&CatalogItem>) -> Result<String> {
    let rate = match item {
        Some(item) => super::item_rate(item, rates)?,
        None => rates.standard()?,
    };
    Ok(rate.code().to_string())
}

/// Returns the forced rate of a line (`AppBuilder::derive_force` of [`LINE_RATE_RULE`]), that is, a
/// rate the law sets regardless of what the accountant typed: [`VAT_NON_PAYER`] while the seller is
/// not a VAT payer on the date (ст. 180, п. 198.6, 201.1 ПКУ), and `0_export` for a goods row of an
/// export (пп. 195.1.1 ПКУ; «не є об'єктом» that the accountant chose for goods sold outside the
/// customs territory stays). `None` means there is no such reason, and the line follows
/// [`derive_line_rate`] (a rate the force wrote returns to the rate of the item once the reason is
/// gone).
pub fn force_line_rate(ctx: &ReadCtx<'_>, s: &DeriveScope<'_>) -> Result<Option<Value>> {
    let (Some(org), Some(date)) = (s.org, s.date) else {
        return Ok(None);
    };
    let app = ctx.app();
    let Some(meta) = app.document_meta(s.form) else {
        return Ok(None);
    };
    let mut doc = Document::new(s.form, org, date);
    doc.header = s.header.clone();
    // saturate: a header field reads the header (there is no row)
    let row = s.row.unwrap_or(s.header);
    let rate = |code: &str| Ok(Some(Value::String(code.to_string())));
    if let Some(side) = seller_side_of(app, s.form)
        && line_vat_treatment(ctx, &doc, side)?.is_some()
    {
        return rate(VAT_NON_PAYER);
    }
    let item = item_card(ctx, row)?;
    let service = match &item {
        Some(i) => ItemKind::of(i)? == ItemKind::Service,
        None => false,
    };
    let has_mode = meta.fields.iter().any(|f| f.name == VAT_MODE);
    let none = has_mode && s.header.get(VAT_MODE).and_then(Value::as_str) == Some(VAT_MODE_NONE);
    let not_object = row.get(LINE_RATE).and_then(Value::as_str) == Some(VAT_NOT_OBJECT);
    if !service
        && !none
        && !not_object
        && super::supply::sells(app, s.form)
        && ctx.is_vat_payer(&org, date)?
        && let Some(contract) = doc.header.get_id(CONTRACT)?
        && crate::accounting::catalogs::is_export_contract(ctx, &contract)?
    {
        return rate(VAT_ZERO_EXPORT);
    }
    Ok(None)
}

/// The `item.lineVatRate` rule for the derived rate of a line (see the module docs). Returns the
/// rate code for the row of the scope, or `None` outside a document (no organization or date).
pub fn derive_line_rate(ctx: &ReadCtx<'_>, s: &DeriveScope<'_>) -> Result<Option<Value>> {
    let (Some(org), Some(date)) = (s.org, s.date) else {
        return Ok(None);
    };
    let app = ctx.app();
    let Some(meta) = app.document_meta(s.form) else {
        return Ok(None);
    };
    let mut doc = Document::new(s.form, org, date);
    doc.header = s.header.clone();
    // saturate: a header field reads the header (there is no row)
    let row = s.row.unwrap_or(s.header);
    let item = item_card(ctx, row)?;
    let service = match &item {
        Some(i) => ItemKind::of(i)? == ItemKind::Service,
        None => false,
    };
    let rate = |code: &str| Ok(Some(Value::String(code.to_string())));
    // 1. the seller is not a VAT payer on the date (ст. 180, п. 198.6, 201.1 ПКУ)
    let side = seller_side_of(app, s.form);
    if let Some(side) = side
        && line_vat_treatment(ctx, &doc, side)?.is_some()
    {
        return rate(VAT_NON_PAYER);
    }
    let org_payer = ctx.is_vat_payer(&org, date)?;
    let has = |name: &str| meta.fields.iter().any(|f| f.name == name);
    // 2. services supplied outside Ukraine: not an object (пп. «б» п. 185.1, п. 186.3 ПКУ)
    if org_payer && service && has(CONTRACT) && services_supplied_abroad(ctx, &doc, CONTRACT)? {
        return rate(VAT_NOT_OBJECT);
    }
    // 3. «Без ПДВ» of the prices: the organization is not a payer (ст. 180 ПКУ), or the accountant
    //    chose it while the seller is a payer (ст. 196, 197 ПКУ). A purchase from a supplier who is
    //    not a payer (a nonresident) keeps the rates of its items: the operation is taxed at
    //    customs or by the recipient (п. 187.8, 208.2 ПКУ).
    if has(VAT_MODE) {
        let supplier_non_payer =
            side == Some(Side::Supplier) && counterparty_vat_payer(ctx, &doc)? == Some(false);
        let none = s.header.get(VAT_MODE).and_then(Value::as_str) == Some(VAT_MODE_NONE);
        if !org_payer || (none && !supplier_non_payer) {
            return rate(VAT_EXEMPT);
        }
    }
    // 4. an export of goods: the zero rate (пп. 195.1.1 ПКУ)
    if !service
        && org_payer
        && super::supply::sells(app, s.form)
        && let Some(contract) = doc.header.get_id(CONTRACT)?
        && crate::accounting::catalogs::is_export_contract(ctx, &contract)?
    {
        return rate(VAT_ZERO_EXPORT);
    }
    // 5. The rate of the item, or else the basic rate on the date of the document (пп. «а» п. 193.1
    //    ПКУ; the rates are data with a date of effect), the same rule as [`super::item_rate`]. The
    //    list of the rates is read only for a card without its own rate (a derived field is
    //    recalculated on every change of the form).
    if let Some(card) = &item
        && let Some(own) = super::supply::card_rate(card)?
    {
        return rate(own.code());
    }
    rate(super::VatRates::on(ctx, date)?.standard()?.code())
}

/// Returns whether the rate of the lines of `table` of the document type is a derived field
/// ([`LINE_RATE_RULE`]), which [`apply_line_rates`] leaves alone.
fn derived_rate(app: &crate::platform::app::App, doc_type: &str, table: &str) -> bool {
    app.document_meta(doc_type)
        .and_then(|m| m.tables.iter().find(|t| t.name == table))
        .and_then(|t| t.fields.iter().find(|f| f.name == LINE_RATE))
        .is_some_and(|f| f.derive.is_some())
}

/// The recalculation rule for the lines of the types whose rate is not derived yet
/// ([`crate::document::RecalcRules`]). After the recalculation of the type, every line of a
/// non-payer seller bears [`VAT_NON_PAYER`]. Before it, a line that bears it while the seller is a
/// payer gets the rate of its item back. A derived rate belongs to [`derive_line_rate`].
pub fn apply_line_rates(
    ctx: &dyn crate::InteractiveReads,
    doc: &mut Document,
    phase: RecalcPhase,
) -> Result<()> {
    let Some(side) = seller_side_of(ctx.app(), &doc.doc_type) else {
        return Ok(());
    };
    let tables: Vec<String> = rated_tables(ctx, &doc.doc_type)
        .into_iter()
        .filter(|t| !derived_rate(ctx.app(), &doc.doc_type, t))
        .collect();
    if tables.is_empty() {
        return Ok(());
    }
    let non_payer = line_vat_treatment(ctx, doc, side)?.is_some();
    // The rates on the date of the document are read once, and only when a line takes the rate of
    // its item.
    let mut rates: Option<super::VatRates> = None;
    for table in &tables {
        for i in 0..doc.rows(table).len() {
            let row = &doc.rows(table)[i];
            let rate = match (non_payer, phase) {
                (true, RecalcPhase::After) => VAT_NON_PAYER.to_string(),
                (false, RecalcPhase::Before)
                    if row.text_of(
                        LINE_RATE,
                        &ctx.app()
                            .doc_field_label(&doc.doc_type, Some(table), LINE_RATE),
                    )? == VAT_NON_PAYER =>
                {
                    let rates = match rates {
                        Some(ref r) => r,
                        None => rates.insert(super::VatRates::on(ctx, doc.date)?),
                    };
                    item_rate(rates, item_card(ctx, row)?.as_ref())?
                }
                _ => continue,
            };
            doc.rows_mut(table)[i].put(LINE_RATE, rate);
        }
    }
    Ok(())
}
