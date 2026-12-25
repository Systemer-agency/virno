//! The derived fields of the tax documents (`engine::meta::derived`). In a row of a tax invoice, an
//! adjustment calculation or their incoming registrations, the description, the code УКТЗЕД / ДКПП,
//! the unit, the VAT rate and the VAT benefit code come from the item card, the contract and the
//! seller's VAT status on the date, until the accountant changes them by hand. The dates of the
//! registration of an incoming tax invoice are derived too. The platform derives all of these
//! (`doc.new`, `doc.recalculate`, `doc.save`); recalculating the rows only computes the amounts
//! from them (`rows::recalc_row`).
//!
//! The cards have no dates, but a tax invoice has one: what it took from them is as of its date.
//! The rate of a written document stays (the liability is dated by the first event, п. 187.1, 193.1
//! ПКУ) as long as its item, parties and date do. The description, the code, the unit and the
//! benefit code follow a corrected card until the document is in ЄРПН and stay fixed from then on:
//! a registered invoice is corrected only by an adjustment (п. 192.1, 201.10 ПКУ, п. 21, 22 Порядку
//! № 1307). An incoming one is the supplier's document, registered by the time it is entered.
//!
//! The row rate is deliberately not a `default_value` of 20: a row typed in the form would then be
//! «not blank» and keep 20 % instead of the 7 % of the item (a tax credit of 6 000,00 instead of
//! 2 100,00).

use engine::core_catalogs::ItemData;
use engine::meta::derived::{DeriveFn, DeriveScope, Derived};
use engine::prelude::*;
use engine::typed::{FieldValue, TypedRow};
use engine::vat::{Treatment, VatRate};

use super::rows::InvoiceRow;
use super::{INCOMING, INCOMING_ADJUSTMENT};
use crate::invoices::registers::erpn;

/// The rule for a row's description: the name of the item.
pub const ROW_DESCRIPTION: &str = "vat.rowDescription";
/// The rule for a row's code: УКТЗЕД for goods, ДКПП for services (п. 16 Порядку № 1307).
pub const ROW_CODE: &str = "vat.rowCode";
/// The rule for a row's unit: the unit of the item.
pub const ROW_UNIT: &str = "vat.rowUnit";
/// The rule for a row's VAT rate ([`row_rate`]).
pub const ROW_RATE: &str = "vat.rowRate";
/// The rule for the VAT benefit code of an exempt row ([`row_benefit_code`]).
pub const ROW_BENEFIT_CODE: &str = "vat.rowBenefitCode";
/// The rule for the type of a tax invoice that is not given to the buyer
/// ([`super::based_on::auto_reason_type`]).
pub const REASON_TYPE: &str = "vat.reasonType";
/// The rule for a registration date of an incoming adjustment: the date of the document.
pub const REGISTRATION_DATE: &str = "vat.registrationDate";
/// The rule for the state of a supplier's tax invoice in ЄРПН: by its date of the registration.
pub const REGISTRATION_STATE: &str = "vat.registrationState";
/// The rule for the date of the supplier's tax invoice: the date of the purchase (`purchase`) that
/// the document registers.
pub const SUPPLIER_DATE: &str = "vat.supplierDate";
/// The rule of the date an incoming decreasing adjustment was received: the date of the
/// supplier's adjustment.
pub const RECEIVED_DATE: &str = "vat.receivedDate";

/// The item card of the row in the scope (`None` if the row has no item or the card no longer
/// exists).
fn item_of(ctx: &dyn engine::BoundedReads, s: &DeriveScope<'_>) -> Result<Option<CatalogItem>> {
    match s.id(InvoiceRow::F.item.name()) {
        Some(id) => ctx.catalog_item_opt(&id),
        None => Ok(None),
    }
}

/// Which side is the seller of a tax document: the organization for an issued one, the supplier for
/// an incoming one.
fn side_of(form: &str) -> engine::settlements::Side {
    if form == INCOMING || form == INCOMING_ADJUSTMENT {
        engine::settlements::Side::Supplier
    } else {
        engine::settlements::Side::Customer
    }
}

/// The VAT treatment of the operation in the form (`engine::vat::vat_treatment`: the seller's
/// status on the date, the mode of the contract); `None` if the organization or the date is
/// missing.
fn treatment_of(ctx: &dyn engine::BoundedReads, s: &DeriveScope<'_>) -> Result<Option<Treatment>> {
    let (Some(org), Some(date)) = (s.org, s.date) else {
        return Ok(None);
    };
    let mut doc = Document::new(s.form, org, date);
    doc.header = s.header.clone();
    engine::vat::vat_treatment(ctx, &doc, side_of(s.form), "contract").map(Some)
}

/// Whether the form is a type 14 tax invoice, drawn up by the recipient of a nonresident's services
/// (п. 208.2 ПКУ), or an adjustment of one (`taxInvoice`).
fn is_reverse_charge(ctx: &dyn engine::BoundedReads, s: &DeriveScope<'_>) -> Result<bool> {
    let type14 = |h: &Row| {
        h.get("reasonType").and_then(Value::as_str)
            == Some(crate::model::reasons::ReasonType::NonresidentServices.code())
    };
    Ok(type14(s.header)
        || match s.id("taxInvoice") {
            Some(id) => ctx.document_opt(&id)?.is_some_and(|ti| type14(&ti.header)),
            None => false,
        })
}

/// The VAT rate of a row of a tax document. It is the rate the operation forces (an exempt
/// contract, ст. 197 ПКУ; an export, пп. 195.1.1; services supplied abroad, п. 186.3), else the
/// rate of the item card (`item.vatRate`: 7 % for medicines, пп. «в» п. 193.1 ПКУ), else the basic
/// rate on the date (пп. «а» п. 193.1). Only a VAT payer draws up a tax invoice (п. 201.1 ПКУ), so
/// the seller's status «не є платником» does not set the rate of the rows (the check of the
/// document reports such an invoice), and the rows keep the rate of the item.
pub fn row_rate(ctx: &dyn engine::BoundedReads, s: &DeriveScope<'_>) -> Result<Option<VatRate>> {
    // The rate of a tax invoice of type 14 is the rate of the service, never the treatment of the
    // contract with the nonresident (services supplied abroad, an exempt or export mode).
    let treatment = if is_reverse_charge(ctx, s)? {
        None
    } else {
        treatment_of(ctx, s)?
    };
    if let Some(t) = &treatment
        && t.forced
        && !t.is_non_payer()
        && let Some(rate) = VatRate::parse(&t.code)
    {
        return Ok(Some(rate));
    }
    if let Some(item) = item_of(ctx, s)?
        && let Some(rate) = engine::vat::supply::card_rate(&item)?
        && rate != VatRate::NonPayer
    {
        return Ok(Some(rate));
    }
    match (s.org, s.date) {
        (Some(_), Some(date)) => Ok(Some(engine::vat::VatRates::on(ctx, date)?.standard()?)),
        _ => Ok(None),
    }
}

/// The VAT benefit code of an exempt row (графа 9 ПН, Порядок № 1307 п. 16 пп. 7): the one of the
/// contract (`contract.vatBenefitCode`), else of the item card (`item.vatBenefitCode`). A row that
/// is not exempt has none.
pub fn row_benefit_code(
    ctx: &dyn engine::BoundedReads,
    s: &DeriveScope<'_>,
) -> Result<Option<Value>> {
    let exempt = s
        .value(InvoiceRow::F.vat_rate)
        .and_then(Value::as_str)
        .and_then(VatRate::parse)
        == Some(VatRate::Exempt);
    if !exempt {
        return Ok(Some(Value::Null));
    }
    let contract = s.id("contract");
    if let Some(code) = engine::vat::benefits::contract_benefit_code(ctx, contract.as_ref())? {
        return Ok(Some(Value::String(code)));
    }
    Ok(match s.id(InvoiceRow::F.item.name()) {
        Some(item) => engine::vat::benefits::item_benefit_code(ctx, &item)?.map(Value::String),
        None => None,
    })
}

/// A rule that reads the cards: what a card lacks today a written document does not lose.
fn rule(f: fn(&dyn engine::BoundedReads, &DeriveScope<'_>) -> Result<Option<Value>>) -> DeriveFn {
    engine::meta::derived::or_undecided(move |ctx, s| f(ctx, s))
}

/// A rule for a row detail that a card holds (the description, the code, the unit, the benefit):
/// the document follows the card until it is in ЄРПН, then keeps what it was registered with.
fn requisite(
    f: fn(&dyn engine::BoundedReads, &DeriveScope<'_>) -> Result<Option<Value>>,
) -> DeriveFn {
    std::sync::Arc::new(move |ctx: &engine::ReadCtx<'_>, s: &DeriveScope<'_>| {
        let Some(v) = f(ctx, s)? else {
            return Ok(Derived::Undecided);
        };
        Ok(if in_register(ctx, s)? {
            Derived::Offer(v)
        } else {
            Derived::Value(v)
        })
    })
}

/// Whether ЄРПН has the document of the form: the supplier's one always, an issued one while its
/// state freezes it ([`erpn::ErpnStatus::freezes_document`]).
fn in_register(ctx: &dyn engine::BoundedReads, s: &DeriveScope<'_>) -> Result<bool> {
    if side_of(s.form) == engine::settlements::Side::Supplier {
        return Ok(true);
    }
    match s.id {
        Some(id) => Ok(erpn::status_of(ctx, &id)?.freezes_document()),
        None => Ok(false),
    }
}

/// The date on which an incoming adjustment was registered in ЄРПН ([`REGISTRATION_DATE`]). While
/// no value is stored yet, it is the date of the document, because the accountant registers the
/// document on the day the supplier's one is registered. Once stored, the registration is a fact of
/// the past, and the rule returns the stored date. A later change of the document date means moving
/// the tax credit to a later period (п. 198.6 ПКУ: the credit is included within 365 days after the
/// date of the tax invoice). It does not move the registration, and the registration limit
/// (ΣНаклОтр, п. 200¹.3 ПКУ) counts incoming tax invoices by the date of their registration, not of
/// the credit (scenario `vat/derived/tax-credit-registration-months`).
fn registration_date(ctx: &dyn engine::BoundedReads, s: &DeriveScope<'_>) -> Result<Option<Value>> {
    if let Some(id) = s.id
        && let Some(stored) = ctx.document_opt(&id)?
        && let Some(v) = stored
            .header
            .get(s.field)
            .filter(|v| !engine::meta::derived::blank(v))
    {
        return Ok(Some(v.clone()));
    }
    Ok(s.date.map(|d| d.write_value()))
}

/// Registers the rules of the derived fields of the tax documents.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.derive_rule(
        ROW_DESCRIPTION,
        requisite(|ctx, s| Ok(item_of(ctx, s)?.map(|i| Value::String(i.name)))),
    );
    m.derive_rule(
        ROW_CODE,
        requisite(|ctx, s| {
            Ok(match item_of(ctx, s)? {
                Some(item) => Some(engine::vat::supply::item_code(&item)?)
                    .filter(|c| !c.is_empty())
                    .map(Value::String),
                None => None,
            })
        }),
    );
    m.derive_rule(
        ROW_UNIT,
        requisite(|ctx, s| {
            Ok(match item_of(ctx, s)? {
                Some(item) => item.data.read(ItemData::F.unit)?.map(|u| u.write_value()),
                None => None,
            })
        }),
    );
    m.derive_rule(
        ROW_RATE,
        std::sync::Arc::new(|ctx: &engine::ReadCtx<'_>, s: &DeriveScope<'_>| {
            let Some(rate) = row_rate(ctx, s)? else {
                return Ok(Derived::Undecided);
            };
            // Choosing type 14 in a written form removes the contract's rate from its rows: the
            // type is not a source of the field, and incoming documents have none.
            let follows = is_reverse_charge(ctx, s)? && !in_register(ctx, s)?;
            let rate = rate.write_value();
            Ok(if follows {
                Derived::Value(rate)
            } else {
                Derived::Offer(rate)
            })
        }),
    );
    m.derive_rule(ROW_BENEFIT_CODE, requisite(row_benefit_code));
    m.derive_rule(REGISTRATION_DATE, rule(registration_date));
    m.derive_rule(
        REGISTRATION_STATE,
        rule(super::incoming_tax_invoice::derive_registration_state),
    );
    // When the rule gives no type (a buyer that is a VAT payer; goods and services of a nonresident
    // together), the type it gave before is removed. The special types of the generators (05, 11,
    // 12, 14 …) are manual (`rows::set_taken`).
    m.derive_rule(
        REASON_TYPE,
        engine::meta::derived::or_gone(|ctx, s| {
            let (Some(org), Some(date), Some(tables)) = (s.org, s.date, s.tables) else {
                return Ok(None);
            };
            let mut doc = Document::new(s.form, org, date);
            doc.header = s.header.clone();
            doc.tables = tables.clone();
            Ok(super::based_on::auto_reason_type(ctx, &doc)?.map(|r| r.write_value()))
        }),
    );
    m.derive_rule(
        SUPPLIER_DATE,
        rule(|ctx, s| {
            Ok(match s.id("purchase") {
                Some(id) => ctx.document_opt(&id)?.map(|d| d.date.write_value()),
                None => None,
            })
        }),
    );
    // An increase of the credit has no term of registration by the buyer: its date of receipt is
    // not derived.
    m.derive_rule(
        RECEIVED_DATE,
        rule(|_, s| {
            let increase = s.get("kind").and_then(Value::as_str)
                == Some(crate::model::codes::AdjustmentKind::Increase.code());
            Ok(if increase {
                None
            } else {
                s.get("supplierDate").cloned()
            })
        }),
    );
}
