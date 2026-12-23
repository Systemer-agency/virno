//! Registers of the module: the turnover registers of the work and the fuel consumption of vehicles
//! that «Подорожній лист» writes, and the information register of the norms in force that «Наказ
//! про норми витрат палива» writes. The fuel itself is core stock, kept in the register `stock` on
//! 203 by places.
//!
//! One file per register, with its record: the structure from which the definition is generated.

pub mod fuel_norms;
pub mod vehicle_fuel;
pub mod vehicle_work;

pub use fuel_norms::{NormsRecord, REGISTER as NORMS};
pub use vehicle_fuel::{FUEL, VehicleFuelRecord};
pub use vehicle_work::{VehicleWorkRecord, WORK};

use engine::ModuleBuilder;

/// Registers the turnover registers and the information register of the norms (written by the
/// norm order; declared, so its owner is known).
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    for def in [vehicle_work::def(), vehicle_fuel::def()] {
        m.register(def);
    }
    m.register(fuel_norms::def());
}
