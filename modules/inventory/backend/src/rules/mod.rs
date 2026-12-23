//! The module's rules: what the provider of the costing protocol guarantees, checked after every
//! commit.
//!
//! * [`nrv_restoration`], `inventory.nrv_restoration_within_writedown`: a restoration of inventory
//!   value never exceeds the earlier write-downs of the item to net realisable value (НП(С)БО 9
//!   п. 28);
//! * [`return_within_sale`], `inventory.return_cost_from_sale`: goods that customers return at the
//!   cost of a sale (`returnOf`) do not exceed what the sale issued (НП(С)БО 9 п. 16).
//!
//! «The cost written off = the batches of the method» (`inventory.issue_cost_equals_batches` of the
//! catalogue) is `inventory.costing.incremental_equals_full`, the rule the core derives from the
//! calculator `inventory.costing` (`Calculator::verify`: a full recalculation in a dry run equals
//! what is written).

pub mod notices;
pub mod nrv_restoration;
pub mod return_within_sale;

use engine::ModuleBuilder;

/// Registers the rules of the module.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.notices::<notices::InventoryNotice>();
    use engine::caps::Cap;
    use engine::settlements::Side;
    m.rule(nrv_restoration::NrvRestorationWithinWritedown);
    // The legal path of the rule is a customer return at the cost of its sale together with the
    // sale itself: documents of another module, named by their capabilities.
    m.rule(return_within_sale::ReturnWithinSale)
        .legal_path_of(Cap::SupplyReturn(Side::Customer))
        .legal_path_of(Cap::Supply(Side::Customer));
}
