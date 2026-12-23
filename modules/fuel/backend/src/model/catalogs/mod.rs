//! Catalogs of the module: the section «Подорожні листи і
//! пальне» of the shared «Транспортні засоби» (`vehicle` of the core), «Паливна картка»
//! (`fuel.card`) and the extension of «Склад» (`warehouse`) with the kind of place where fuel is
//! kept (a fuel store or tank, the tank of a vehicle, coupons at a supplier, a litre fuel card).
//!
//! The fuel is stock on 203 «Паливо» (Інструкція до Плану рахунків, наказ Мінфіну № 291) with
//! the existing subconto [item, warehouse]: the warehouse is the place of storage, so the
//! balance by places is the trial balance by subconto, without subaccounts of 203.

pub mod fuel_card;
pub mod fuel_coefficient_kind;

/// The section of the vehicle card and the extension of «Склад» (`crate::extensions`), under
/// their former paths.
pub use crate::extensions::{vehicle, warehouse};

pub use fuel_card::{FUEL_CARD, FuelCard, FuelCardData};
pub use vehicle::{
    FUEL_ACCOUNTING, FUEL_TYPES, FuelVehicle, OWNERSHIP, Ownership, VEHICLE, VEHICLE_TYPES,
    Vehicle, VehicleFuelData, fuel_accounting, load_vehicle,
};
pub use warehouse::{FUEL_PLACE, FuelPlace, REFUEL_PLACES, WarehouseFuelData, fuel_place};

use engine::ModuleBuilder;

/// Registers the section of the vehicle card, «Паливна картка», the coefficient kinds and the
/// extension of «Склад» (in this order).
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    crate::extensions::register_vehicle(m);
    m.catalog(fuel_card::fuel_card_meta())
        .place("inventory", 52);
    m.catalog(fuel_coefficient_kind::catalog_meta())
        .place("inventory", 58);
    crate::extensions::register_warehouse(m);
}
