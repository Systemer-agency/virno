//! Calculators of the module: `retail.transfer_markup` calculates the trade markup of the goods
//! transferred into a store at sale prices, after the core's `inventory.costing`.

pub mod retail_transfer_markup;

pub use retail_transfer_markup::{TRANSFER_MARKUP, TransferMarkup};

use engine::ModuleBuilder;

/// Registers the calculators.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.calculator(TransferMarkup);
}
