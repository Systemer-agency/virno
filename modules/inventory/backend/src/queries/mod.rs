//! Reads shared by several parts of the module:
//!
//! * [`book_balances`]: a warehouse's book balance by item and the unit cost of a balance (the
//!   inventory count, the write-down, their print forms);
//! * [`costing_state`]: the costing state of a key replayed from the stored events (the costing
//!   port, the write-down estimate, the balance by batch);
//! * `costing_events`: a key's events for the calculator `inventory.costing`, from the core's
//!   valuation storage (`engine::stock::store`);
//! * `costing_checkpoints`: the calculator's checkpoints (the module's own table) and the keys it
//!   values;
//! * [`negative_stock`]: the items with a negative balance in the warehouses (the signal «Від'ємні
//!   залишки» and the filter of «Залишки товарів»).

pub mod book_balances;
pub(crate) mod costing_checkpoints;
pub(crate) mod costing_events;
pub mod costing_state;
pub mod negative_stock;
