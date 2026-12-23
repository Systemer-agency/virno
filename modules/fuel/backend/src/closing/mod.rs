//! The closing step of the module: `fuel.check` (order 29) checks the waybills of the month and the
//! fuel in the tanks.

pub mod fuel_check;

use engine::ModuleBuilder;

pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.closing_step(fuel_check::FuelCheck);
}
