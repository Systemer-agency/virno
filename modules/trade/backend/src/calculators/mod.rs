//! The module's calculators, one per file: the price difference on returns to suppliers
//! ([`trade.return_diff`]) and the minimum VAT base of sales ([`trade.min_base`]). Both watch
//! `stock` and run before `inventory.costing` of `mod-inventory` (module order): the written-off
//! cost re-triggers them, so they converge in the next round.

pub mod trade_min_base;
pub mod trade_return_diff;

use engine::ModuleBuilder;

/// Registers the calculators in the order they run.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.calculator(trade_return_diff::ReturnPriceDifference)
        .calculator(trade_min_base::MinBaseCalculator);
}
