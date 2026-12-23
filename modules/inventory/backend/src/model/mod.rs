//! The module's model: its code and menu section, the stock accounts and shops at sale prices
//! ([`accounts`]), the catalog «Норма природного убутку» ([`catalogs`]) with its choice predicate
//! ([`choice`]), the module's legislation norms ([`norms`]), the typed policy section `inventory`
//! ([`policy`]) and the module's own table (`schema.rs`: the checkpoints of the calculator
//! `inventory.costing`).

pub mod accounts;
pub mod catalogs;
pub mod choice;
pub mod items;
pub mod norms;
pub mod policy;
pub mod roles;
pub(crate) mod schema;

use engine::ModuleBuilder;
use engine::app::Policy;

/// The module code, used by the manifest, as the RPC prefix and for the policy section. The
/// `module` in the metadata of its types is the module that registers them.
pub const MODULE: &str = "inventory";
/// Section of the user interface the module places its types in.
pub const SECTION: &str = "inventory";

/// Registers the options of the policy section and the module's own table.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    // Options of the `inventory` section on the policy form (`meta.policyOptions`).
    m.policy(Policy::section(policy::order_section()));
    policy::register_options(m);
    policy::register_statements(m);
    m.migrations(schema::MIGRATIONS);
    m.tables(schema::TABLES);
    m.derived(&schema::COST_CHECKPOINTS_DERIVED);
    catalogs::register(m);
    choice::register(m);
    norms::register(m);
}
