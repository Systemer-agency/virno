//! The rules of the module:
//!
//! * [`consumption`] — `fuel.register_matches_ledger`: the actual consumption of a waybill in
//!   `fuel.vehicle_fuel` equals the litres its entries write off the tank (Кт 203 to the expenses);
//! * [`tank`] — `fuel.tank_bounds`: the fuel in the tank of a vehicle never exceeds the capacity of
//!   the tank (the card of the vehicle).
//!
//! The fuel itself is core stock (`stock` on 203 by places): its mirroring, negative balance
//! control and batches are checked by the rules of the core.

pub mod consumption;
pub mod notices;
pub mod tank;

use engine::ModuleBuilder;

/// Registers the rules of the module.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.rule(consumption::RegisterMatchesLedger);
    m.rule(tank::TankBounds);
    m.notices::<notices::FuelNotice>();
}
