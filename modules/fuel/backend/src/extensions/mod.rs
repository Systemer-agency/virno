//! What the module adds to the cards of the core it does not own: one file per
//! target, its fields and its behaviour together.
//!
//! * [`vehicle`] — the section «Подорожні листи і пальне» of the shared card of a vehicle, its
//!   checks, the default expense item of its fuel and the waybills and the write-off acts in its
//!   related objects;
//! * [`warehouse`] — the kind of a place of fuel on the card of «Склад».

pub mod vehicle;
pub mod warehouse;

use engine::ModuleBuilder;

/// Registers the extensions; the order is the order of the old registration functions they
/// replace (the vehicle card, then «Склад»).
pub(crate) fn register_vehicle(m: &mut ModuleBuilder<'_>) {
    m.extend::<vehicle::FuelOnVehicle>();
    // The fuel expense item in the cost address of the vehicle card of the core is a derived part.
    m.derive_rule(
        vehicle::FUEL_ITEM_RULE,
        engine::meta::derived::or_gone(vehicle::derive_fuel_item),
    )
    .derive_field_part(
        <engine::core_catalogs::Vehicle as engine::typed::Kind>::CODE,
        engine::core_catalogs::VehicleData::F.expense.name(),
        &vehicle::fuel_item_part(),
        vehicle::FUEL_ITEM_RULE,
        &[
            engine::core_catalogs::VehicleData::F.expense.name(),
            vehicle::FUEL_ACCOUNTING,
        ],
    );
}

/// The extension of «Склад», registered after the catalogs of the module.
pub(crate) fn register_warehouse(m: &mut ModuleBuilder<'_>) {
    m.extend::<warehouse::FuelOnWarehouse>();
}
