//! The module's model: its code, the accounts of trade postings ([`accounts`], policy key
//! `trade_accounts`), a line's accounts by its item's kind ([`items`]), the `trade` section of the
//! accounting policy ([`policy`]), the norms of currency supervision of exports and imports
//! ([`norms`]) and the choice predicates ([`choice`]).

pub mod accounts;
pub mod choice;
pub mod items;
pub mod norms;
pub mod policy;
pub mod roles;
pub mod settings;

use engine::ModuleBuilder;

/// Code of the module (the manifest, the RPC prefix `trade.*` and the policy section).
pub const MODULE: &str = "trade";

/// Registers the option of the policy section `trade` and the choice predicates.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    policy::register(m);
    choice::register(m);
    settings::register(m);
}
