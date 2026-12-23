//! Registers of the module: one file per register with its rules.

pub mod capital_withdrawal_tax;
pub mod dividend_advance;

use engine::ModuleBuilder;

pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    capital_withdrawal_tax::register(m);
    dividend_advance::register(m);
}
