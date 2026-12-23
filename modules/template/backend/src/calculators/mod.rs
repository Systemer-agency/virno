//! The module's calculators, one file each. A calculator derives movements: the core recalculates
//! them from the movements that the calculator watches.
//!
//! * [`template.place_balance`]: the values on safekeeping by place, computed from the movements of
//!   `template.balance` and the place of each act.

pub mod template_place_balance;

pub use template_place_balance::PlaceBalanceCalculator;

use engine::ModuleBuilder;

/// Registers the calculators (the order of the calls is the order of a round).
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.calculator(PlaceBalanceCalculator);
}
