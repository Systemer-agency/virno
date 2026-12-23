//! «Подорожній лист» (`fuel.waybill`) — the primary document of a trip (Закон № 996-XIV, ст. 9: the
//! enterprise uses its own form, because the standard forms were cancelled by наказ від 10.12.2013
//! № 1005/1454 and наказ Держстату від 19.03.2013 № 95; verified on zakon.rada: `v1005733-13`,
//! `z0521-13`).
//!
//! **What the waybill computes** (`fill`, the same function checks and posts it):
//! * the fuel in the tank on departure (`fuelOut`) — the book quantity in the tank after the
//!   previous posted waybill of the vehicle, or at the start of the day for the first one;
//! * «Заправлено» (`refuelQty`) — everything received into the tank after the previous waybill (a
//!   purchase on a hryvnia card) plus the refuel rows of the waybill;
//! * the norm by the formulas of the МР, segment by segment ([`crate::domain::norms`], [`calc`]),
//!   from the order in force on the date of departure ([`crate::documents::fuel_norm_order`]);
//! * the actual consumption = departure + refuelled − left on return
//!   (`fuel.writeoffMethod = actual`), or the norm (`norm`: the fuel left is computed);
//! * the part above the norm or the saving.
//!
//! **Posting** (П(С)БО 9 п. 16 — at cost by FIFO or the average of the tank):
//! * refuel rows — transfers into the tank: Dt 203 [fuel, tank] Ct 203 [fuel, source];
//! * within the norm — Dt 23 / 91 / 92 / 93 [expense item; division; product] Ct 203 [tank];
//! * above the norm by the decision of the waybill: unjustified — Dt 949 (policy)
//!   [«Перевитрата палива понад норми»] Ct 203 and the VAT of a conditional supply (п. 198.5 «г»
//!   ПКУ, [`crate::calculators::fuel_conditional`]); justified by an order — the expense account of
//!   the waybill; charged to the driver — Dt 947 [«Нестачі»] Ct 203 (VAT by the flag) and Dt 375 Ct
//!   716 ([`posting`]);
//! * the turnover registers `fuel.vehicle_work` (km, t·km, hours) and `fuel.vehicle_fuel` (litres
//!   by the norm, the fact, above the norm, the saving).
//!
//! The document is a structure ([`meta`]: [`WaybillHeader`], [`WaybillTables`]); the code reads it
//! through its types.

mod amounts;
pub mod calc;
mod fill;
pub mod meta;
mod posting;
pub mod print;
pub mod repost;
pub(crate) mod validate;

pub use amounts::{WaybillAmounts, amounts};
pub use calc::{Calc, Snapshot, apply, compute};
pub use fill::{fill, fill_defaults};
pub use meta::{
    NormCalcLine, OverNormReason, REASONS, RefuelLine, RouteLine, Waybill, WaybillHeader,
    WaybillTables,
};
pub use validate::check;

use engine::document::Phase;
use engine::kinds::Item;
use engine::prelude::*;
use engine::stock::MovesStock;
use engine::typed::{DocFields, FieldSet, Kind, Ref, TypedRow};

/// Code of the document type.
pub const DOC_TYPE: &str = Waybill::CODE;

/// The flag of the VAT liabilities of a conditional supply.
pub const CONDITIONAL_FIELD: &str = WaybillHeader::F.conditional_supply.name();

/// «Подорожній лист».
pub struct WaybillType;

impl DocumentType for WaybillType {
    fn meta(&self) -> DocumentTypeMeta {
        meta::meta()
    }

    fn fill(&self, r: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        fill_defaults(r, doc)?;
        let c = compute(r, doc)?;
        apply(doc, &c);
        Ok(())
    }

    /// The warnings of a waybill compare it with the previous and the next waybill of the vehicle
    /// and the fuel in its tank: they read other documents, so they are shown on posting, not in
    /// the form.
    fn check_books(
        &self,
        r: &dyn PostingReads,
        doc: &Document,
        phase: Phase,
        out: &mut DocChecks,
    ) -> Result<()> {
        if phase == Phase::Commit && out.shows_warnings() {
            out.notices(validate::warnings(r, doc)?);
        }
        Ok(())
    }

    fn post(&self, ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
        posting::post(ctx, doc)
    }
}

/// Registers the document type (the extension `crate::extensions::vehicle` puts the waybills on the
/// vehicle card); its print forms are registered by `documents::register`.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    // The derived fields of the waybill (`fill::rules`).
    m.derive_rule(
        fill::rules::RETURN_DATE,
        engine::meta::derived::or_gone(fill::derive_return_date),
    )
    .derive_rule(
        fill::rules::DRIVER,
        engine::meta::derived::or_undecided(fill::derive_driver),
    )
    .derive_rule(
        fill::rules::REFUEL_FUEL,
        engine::meta::derived::or_undecided(fill::derive_refuel_fuel),
    )
    .derive_rule(
        fill::rules::CONDITIONAL_SUPPLY,
        engine::meta::derived::or_gone(fill::derive_conditional_supply),
    )
    .derive_rule(
        fill::rules::RECOVERY_INCOME_ITEM,
        engine::meta::derived::or_gone(fill::derive_recovery_income_item),
    )
    .derive_rule(
        fill::rules::ODOMETER_OUT,
        engine::meta::derived::or_gone(fill::derive_odometer_out),
    )
    .derive_rule(
        fill::rules::EXPENSE,
        engine::meta::derived::or_undecided(fill::derive_expense),
    )
    // An address given without its account (a division alone) is completed from the vehicle.
    .derive_force(
        fill::rules::EXPENSE,
        engine::meta::derived::complete_address(
            engine::meta::derived::or_undecided(fill::derive_expense),
            &[engine::kinds::ExpenseItem::CODE],
        ),
    );
    m.document(WaybillType)
        .place("inventory", 55)
        // The waybills of a vehicle are read by the index of the references
        // (`queries::waybills::vehicle_waybills`).
        .typed::<Waybill>()
        .invariants()
        // A waybill refuels a tank from a store and consumes its fuel, a legal operation for the
        // mirror of the core stock (Інструкція № 291 субрах. 203; МР № 2 п. 5.3).
        .moves_stock();
    // The consolidated tax invoice of type 13 takes the fuel above the norm, not the refuels
    // (п. 198.5 ПКУ).
    let rows: engine::vat::conditional::SupplyRows = over_norm_rows;
    m.contribute::<engine::vat::conditional::ConditionalSupplyRows>(engine::app::ByDocType::of::<
        Waybill,
    >(rows));
}

/// The waybills of a vehicle in the related objects of its card.
pub(crate) fn related() -> engine::meta::RelatedMeta {
    engine::meta::RelatedMeta::document(DOC_TYPE, WaybillHeader::F.vehicle.name(), "")
}

/// A row of the goods of a conditional supply (`engine::vat::conditional::SupplyRows`: `item`
/// and `qty`).
#[derive(DocFields, Debug, Clone, PartialEq)]
struct SupplyRow {
    #[field(no_meta)]
    item: Option<Ref<Item>>,
    #[field(no_meta, default)]
    qty: Qty,
}

/// The goods of the conditional supply of a waybill: its fuel in the quantity above the norm.
fn over_norm_rows(doc: &Document) -> Result<Vec<Row>> {
    let h = WaybillHeader::F;
    let mut row = Row::new();
    SupplyRow {
        item: doc.header.read(h.fuel_item)?,
        // saturate: a blank over-norm quantity means nothing above the norm
        qty: doc.header.read(h.over_norm_qty)?.unwrap_or(Qty::ZERO),
    }
    .write(&mut row);
    Ok(vec![row])
}
