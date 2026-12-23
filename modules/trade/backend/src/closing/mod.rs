//! The module's closing steps, one per file: [`trade.settlements_check`] (order 45), the
//! diagnostics of a month's trade documents and settlements.

pub mod trade_settlements_check;

use engine::ModuleBuilder;

/// Registers the closing steps of the module.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.closing_step(trade_settlements_check::SettlementsCheck);
}
