//! The module's calculators; all of them watch `stock`:
//!
//! * [`inventory.costing`]: the cost of goods, by FIFO batches or the moving weighted average
//!   according to the accounting policy (НП(С)БО 9 п. 16); it writes under the core's code
//!   `engine::stock::COSTING`;
//! * [`inventory.conditional`]: the VAT liabilities of a conditional supply of written-off stock
//!   (п. 198.5 ПКУ); runs after `inventory.costing` in the same round;
//! * [`inventory.off_balance`]: Dt 072 of the cost of a shortage or spoilage written off with no
//!   culpable person (П(С)БО 9 п. 27); runs after `inventory.costing` in the same round;
//! * [`inventory.regrading`]: the VAT liabilities and Dt 072 of the difference of a regrading
//!   offset that is a shortage beyond the norms (Положення № 879, розд. IV п. 5).

pub mod costing;
pub mod inventory_conditional;
pub mod inventory_off_balance;
pub mod inventory_regrading;

use engine::ModuleBuilder;

/// Registers the calculators (`inventory.costing` first: the conditional supply and the off-balance record read its cost).
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.calculator(costing::CostingCalculator)
        .calculator(inventory_conditional::CALCULATOR)
        .calculator(inventory_off_balance::OffBalanceCalculator)
        .calculator(inventory_regrading::RegradingCalculator);
}
