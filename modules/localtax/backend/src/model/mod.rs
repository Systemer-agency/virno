//! The module's model: its code, accounts, taxes, legal norms (dated data), tax expense, typed
//! views of the objects of taxation and catalogs.

pub mod accounts;
pub mod catalogs;
pub mod eco_rates;
pub mod expense;
pub mod norms;
pub mod objects;
pub mod taxes;
pub mod water_rates;

use engine::ModuleBuilder;

/// Code of the module and of its section of the client.
pub const MODULE: &str = "localtax";

pub fn register(m: &mut ModuleBuilder<'_>) {
    catalogs::register(m);
}
