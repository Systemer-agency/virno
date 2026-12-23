//! Turnover register `fuel.vehicle_fuel` «Витрата палива транспортними засобами»: litres by the norm,
//! the fact, above the norm and the saving by vehicle, driver and fuel (written by the waybill).

use engine::core_catalogs::Vehicle;
use engine::kinds::{Employee, Item};
use engine::prelude::*;
use engine::typed::{Ref, RegisterRecord};

/// A record of `fuel.vehicle_fuel`: the litres of a trip.
#[derive(RegisterRecord, Debug, Clone, PartialEq)]
#[register(
    code = "fuel.vehicle_fuel",
    label = "Витрата палива транспортними засобами",
    turnover
)]
pub struct VehicleFuelRecord {
    #[dim(label = "Транспортний засіб")]
    pub vehicle: Ref<Vehicle>,
    #[dim(label = "Водій")]
    pub driver: Ref<Employee>,
    #[dim(label = "Пальне")]
    pub item: Ref<Item>,
    #[resource(label = "За нормою, л")]
    pub norm_qty: Qty,
    #[resource(label = "Фактично, л")]
    pub actual_qty: Qty,
    #[resource(label = "Понад норму, л")]
    pub over_norm_qty: Qty,
    #[resource(label = "Економія, л")]
    pub economy_qty: Qty,
}

/// Register of the fuel consumption of vehicles.
pub const FUEL: &str = VehicleFuelRecord::CODE;

/// The description of the register (generated from [`VehicleFuelRecord`]).
pub fn def() -> RegisterDef {
    VehicleFuelRecord::register_def()
}
