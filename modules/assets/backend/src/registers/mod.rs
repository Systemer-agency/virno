//! Registers of the module. The general ledger is the source of truth about the amounts (the asset
//! accounts 10–12 with the asset as subconto, 13, 15, 286). The registers keep what the ledger does
//! not: whether an asset is in use, suspended or held for sale, its tax cost and accumulated tax
//! depreciation (ПКУ п. 138.3), and the output of the production method.
//!
//! One file per register: its code and its `RegisterDef`.

pub mod assets_held_for_sale;
pub mod assets_in_use;
pub mod assets_output;
pub mod assets_suspended;
pub mod tax_depreciation;

pub use assets_held_for_sale::{HeldRecord, REG_HELD};
pub use assets_in_use::{InUseAttrs, InUseRecord, REG_IN_USE};
pub use assets_output::{OutputRecord, REG_OUTPUT};
pub use assets_suspended::{REG_SUSPENDED, SuspendedAttrs, SuspendedRecord};
pub use tax_depreciation::{REG_TAX, TaxOp, TaxRecord};

use engine::ModuleBuilder;

/// Registers the accumulation registers of the module, in the order of `meta.registers`.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.register(assets_in_use::def());
    m.register(assets_held_for_sale::def());
    m.register(tax_depreciation::def());
    m.register(assets_output::def());
    m.register(assets_suspended::def());
}
