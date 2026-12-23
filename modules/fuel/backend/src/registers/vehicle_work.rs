//! Turnover register `fuel.vehicle_work` «Робота транспортних засобів»: km, t·km and hours of the
//! special equipment and the heater by vehicle and driver (written by the waybill). The register
//! keeps them as quantities (to 0,001).

use engine::core_catalogs::Vehicle;
use engine::kinds::Employee;
use engine::prelude::*;
use engine::typed::{Ref, RegisterRecord};

/// A record of `fuel.vehicle_work`: the work of a vehicle with a driver.
#[derive(RegisterRecord, Debug, Clone, PartialEq)]
#[register(
    code = "fuel.vehicle_work",
    label = "Робота транспортних засобів",
    turnover
)]
pub struct VehicleWorkRecord {
    #[dim(label = "Транспортний засіб")]
    pub vehicle: Ref<Vehicle>,
    #[dim(label = "Водій")]
    pub driver: Ref<Employee>,
    #[resource(label = "Пробіг, км")]
    pub km: Qty,
    #[resource(label = "Транспортна робота, ткм")]
    pub tkm: Qty,
    #[resource(label = "Робота спецобладнання, год")]
    pub equipment_hours: Qty,
    #[resource(label = "Робота обігрівача, год")]
    pub heater_hours: Qty,
}

/// Register of the work of vehicles.
pub const WORK: &str = VehicleWorkRecord::CODE;

/// The description of the register (generated from [`VehicleWorkRecord`]).
pub fn def() -> RegisterDef {
    VehicleWorkRecord::register_def()
}
