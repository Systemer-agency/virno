//! The derived fields of retail documents (`engine::meta::derived`): values that the program takes
//! from another field or object until the accountant changes them by hand, namely the PRRO fiscal
//! number of a Z-report's store, a parcel's cash on delivery, a refused parcel's warehouse and the
//! VAT flag of a regrading offset. The rules are declared on the fields (`derived(rule, &[from])`)
//! and registered here; a type's recalculation never writes these fields.

use engine::ReadCtx;
use engine::meta::derived::DeriveScope;
use engine::prelude::*;
use engine::typed::{FieldSet, Ref};
use serde_json::Value;

use super::retail_delivery_handover::HandoverHeader;
use super::retail_delivery_report::handover_total;
use crate::model::catalogs::Store;

/// A Z-report's PRRO fiscal number, taken from the card of its store.
pub const PRRO_FISCAL_NUMBER: &str = "retail.prroFiscalNumber";
/// The cash on delivery a delivery service collected for a parcel: the amount of the parcel (the
/// goods of its handover with VAT).
pub const COLLECTED: &str = "retail.collected";
/// The warehouse the refused goods return to: the warehouse they were sent from.
pub const RETURN_WAREHOUSE: &str = "retail.returnWarehouse";
/// The conditional supply flag for the sum difference of a regrading: on for a VAT payer (пп. «г»
/// п. 198.5 ПКУ; Положення № 879, розд. IV п. 5).
pub const PAYER_MARK: &str = "retail.payerMark";

/// The handover chosen in the field `handover` of the form.
fn handover(ctx: &ReadCtx<'_>, s: &DeriveScope<'_>) -> Result<Option<Document>> {
    match s.id("handover") {
        Some(id) => ctx.document_opt(&id),
        None => Ok(None),
    }
}

/// Registers the derived field rules of the module's documents.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.derive_rule(
        super::retail_inventory::PREVIOUS_INVENTORY,
        engine::meta::derived::or_gone(super::retail_inventory::derive_previous_inventory),
    );
    m.derive_rule(
        PRRO_FISCAL_NUMBER,
        // The number names the fiscal report: a stored Z-report keeps the one of its PRRO when the
        // card of the store gets another.
        engine::meta::derived::offers(|ctx: &ReadCtx<'_>, s: &DeriveScope<'_>| {
            let (Some(org), Some(store)) = (s.org, s.id("store")) else {
                return Ok(None);
            };
            // A store of another organization, or one marked for deletion, gives no number; the
            // save rejects the store itself (`Store::load`)
            let store = Store::load(ctx, &org, &Ref::new(store), "store");
            let Some(store) = engine::unless_refused(store)? else {
                return Ok(None);
            };
            Ok(Some(Value::String(store.prro)).filter(|v| !engine::meta::derived::blank(v)))
        }),
    );
    m.derive_rule(
        COLLECTED,
        engine::meta::derived::or_gone(|ctx: &ReadCtx<'_>, s: &DeriveScope<'_>| {
            let Some(h) = handover(ctx, s)? else {
                return Ok(None);
            };
            Ok(Some(engine::typed::FieldValue::write_value(
                &handover_total(ctx, &h)?,
            )))
        }),
    );
    m.derive_rule(
        RETURN_WAREHOUSE,
        engine::meta::derived::or_gone(|ctx: &ReadCtx<'_>, s: &DeriveScope<'_>| {
            let Some(h) = handover(ctx, s)? else {
                return Ok(None);
            };
            // The handover is a stored document: a damaged value is an error naming it.
            Ok(HandoverHeader::read_draft(&h.header)
                .strict()?
                .warehouse
                .map(|w| Value::String(w.id().to_string())))
        }),
    );
    m.derive_rule(
        PAYER_MARK,
        engine::meta::derived::or_gone(|ctx: &ReadCtx<'_>, s: &DeriveScope<'_>| {
            let (Some(org), Some(date)) = (s.org, s.date) else {
                return Ok(None);
            };
            Ok(Some(Value::Bool(payer(ctx, &org, date)?)))
        }),
    );
}

/// Whether the organization is a VAT payer on the date (the tax profile of the core).
fn payer(ctx: &ReadCtx<'_>, org: &Id, date: Date) -> Result<bool> {
    let reads: &dyn engine::BoundedReads = ctx;
    reads.is_vat_payer(org, date)
}
