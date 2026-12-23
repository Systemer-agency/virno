//! The extension of «Склад» (`warehouse`) with the kind of place where fuel is kept: a fuel store
//! or tank, the tank of a vehicle, coupons at a supplier, a litre fuel card — the structure
//! [`WarehouseFuelData`] of the card.

use engine::core_catalogs::Vehicle;
use engine::extension::{Checks, Draft, Extension, Of, Phase, Read};
use engine::kinds::Warehouse;
use engine::meta::Condition;
use engine::prelude::*;
use engine::typed::{CatalogFields, FieldEnum, NoTables, Ref, TypedRow};

/// Kinds of a place of fuel (`warehouse.fuelPlace`).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FuelPlace {
    #[value(code = "STORE", label = "Склад / ємність ПММ")]
    Store,
    #[value(code = "TANK", label = "Бак транспортного засобу")]
    Tank,
    #[value(code = "COUPONS", label = "Талони в постачальника")]
    Coupons,
    #[value(code = "CARD", label = "Літрова паливна картка")]
    Card,
}

impl FuelPlace {
    /// Whether a waybill refuels from the place (a store, coupons, a litre card — not a tank).
    pub fn is_refuel_source(self) -> bool {
        match self {
            FuelPlace::Store | FuelPlace::Coupons | FuelPlace::Card => true,
            FuelPlace::Tank => false,
        }
    }
}

/// The codes of the places a waybill refuels from (the choice of `refuels[].source`).
pub const REFUEL_PLACES: &[&str] = &[
    FuelPlace::Store.code(),
    FuelPlace::Coupons.code(),
    FuelPlace::Card.code(),
];

/// The fuel section of a warehouse card.
#[derive(CatalogFields, Debug, Clone, PartialEq)]
pub struct WarehouseFuelData {
    #[field(
        key,
        label = "Вид місця зберігання пального",
        hint = "Для пального: склад або ємність ПММ, бак ТЗ, талони в постачальника, літрова паливна картка. Порожнє — звичайний склад"
    )]
    pub fuel_place: Option<FuelPlace>,
    #[field(
        label = "Транспортний засіб (бак)",
        read_only,
        hint = "Заповнює команда {cmd:fuel.tank.create} картки транспортного засобу",
        visible_when(Condition::field_in(Self::F.fuel_place, &[FuelPlace::Tank.code()]))
    )]
    pub vehicle: Option<Ref<Vehicle>>,
}

/// Field of the warehouse extension: the kind of place.
pub const FUEL_PLACE: &str = WarehouseFuelData::F.fuel_place.name();

/// The kind of fuel place of a warehouse card (`None` for an ordinary warehouse).
pub fn fuel_place_of(item: &CatalogItem) -> Result<Option<FuelPlace>> {
    Ok(item.data_draft::<WarehouseFuelData>().strict()?.fuel_place)
}

/// The kind of place of a warehouse (`None` for an ordinary warehouse or if there is no such card).
pub fn fuel_place(ctx: &dyn PostingReads, warehouse: &Id) -> Result<Option<FuelPlace>> {
    match ctx.catalog_item_opt(warehouse)? {
        Some(w) => fuel_place_of(&w),
        None => Ok(None),
    }
}

/// The extension of «Склад» (`warehouse` of the core, `Of<Warehouse>`): the kind of
/// place of fuel and the vehicle of a tank at the end of the card.
pub struct FuelOnWarehouse;

impl Extension for FuelOnWarehouse {
    type On = Of<Warehouse>;
    type Fields = WarehouseFuelData;
    type Tables = NoTables;

    /// The vehicle of a tank only on a place of the kind «Бак ТЗ» (on saving the card).
    fn check(
        _r: &dyn engine::BoundedReads,
        on: &Read<Self>,
        _ext: &Draft<Self>,
        phase: Phase,
        out: &mut Checks<Self>,
    ) -> Result<()> {
        let f = WarehouseFuelData::F;
        match phase {
            Phase::Commit => {
                if !on.item.data.blank_at(f.vehicle)
                    && fuel_place_of(&on.item)? != Some(FuelPlace::Tank)
                {
                    out.error(
                        f.vehicle,
                        "Транспортний засіб вказують лише для місця виду «Бак транспортного засобу»",
                    );
                }
            }
            Phase::Edit | Phase::Withdraw => {}
        }
        Ok(())
    }
}
