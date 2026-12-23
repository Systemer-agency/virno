//! Extensions of objects the module does not own: one file per target, with its fields and behavior
//! together.
//!
//! * [`purchase`]: a purchase received straight into a store at sale prices, with the store
//!   registers it moves and records through the port `engine::stock::RetailPricing`
//!   (`crate::ports`).

pub mod purchase;

use engine::ModuleBuilder;

/// Registers the extensions.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.extend::<purchase::StoreOfPurchase>();
}
