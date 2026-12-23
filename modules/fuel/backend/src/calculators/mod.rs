//! Calculators of the module: `fuel.conditional` — the VAT liabilities of the fuel above the
//! norm (п. 198.5 «г» ПКУ).

pub mod fuel_conditional;

use engine::ModuleBuilder;

pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.calculator(fuel_conditional::FuelConditionalCalculator);
}
