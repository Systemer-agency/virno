//! Ports of the core that the module provides and consumes (`engine::ports`):
//!
//! * provides `BudgetPayee`, the payee of a local tax payment, which is the budget of its community
//!   ([`budget_payee`]; consumer: `mod-cash`). The field «Громада» of bank payments, its check and
//!   the movement of the settlements with the budget are the module's payment extension
//!   (`crate::extensions::bank_payment`); without the module a payment has no such field;
//! * consumes `AssetUsage`, the disposal of an object's fixed asset ([`asset_usage`]; provider:
//!   `mod-assets`), optional.

pub mod asset_usage;
pub mod budget_payee;

use engine::ModuleBuilder;

/// Provides the module's ports.
pub fn register(m: &mut ModuleBuilder<'_>) {
    m.contribute::<dyn engine::ports::BudgetPayee>(budget_payee::LocalTaxPayee);
}
