//! Closing steps of the module:
//! * `inventory.costing_check` (order 30): makes the cost of the month final (a full recalculation
//!   from the first open day of the month) and checks the stock;
//! * `inventory.nrv_writedown` (order 43): on a balance sheet date (month, quarter or year,
//!   according to the policy `inventory.nrvTestPeriod`), reports the write-downs of the period to
//!   net realisable value (П(С)БО 9 п. 24–28) once the cost is final (after production 32–39,
//!   before 70), and gives a reminder when the stock was not tested.

mod costing_check;
mod inventory_nrv_writedown;

pub use costing_check::CostingCheck;
pub use inventory_nrv_writedown::{NRV_STEP, NrvWritedownStep};

use engine::ModuleBuilder;

/// Registers the steps.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.closing_step(CostingCheck).closing_step(NrvWritedownStep);
}
