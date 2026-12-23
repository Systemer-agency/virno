//! The reads behind the RPC methods of the module and the reads that several places in it share:
//! the chain of the posted waybills ([`waybills`]), the fuel in the tank of a vehicle
//! ([`tank_state`]), the last odometer reading ([`last_odometer`]) and the norm of a trip
//! ([`norm_calc`]).

pub mod last_odometer;
pub mod norm_calc;
pub mod tank_state;
pub mod waybills;
