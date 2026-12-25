//! The module's model: its code, its own table (manual classification of receipts), the typed
//! policy section, the year's statutory parameters, the dated tax status, the payer's taxes, the
//! rows of the declaration forms, the visibility of the types, and the choice predicate for the
//! kinds of activity of the status (the classes of the core classifier `kved`).

pub mod changed_rules;
pub mod choice;
pub mod dated;
pub mod declaration_rows;
pub mod overrides;
pub mod policy;
pub mod rates;
pub mod settings;
pub mod status;
pub mod taxes;
pub mod visibility;

use engine::ModuleBuilder;

/// Code of the module (`ModuleInfo.code`, the RPC prefix `fop.*`, the policy section `fop`).
pub const MODULE: &str = "fop";

/// Registers the module's own table, the check of the policy section and the choice predicate.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.migrations(overrides::MIGRATIONS);
    m.tables(overrides::TABLES);
    // Section `fop` of the accounting policy: options of the policy form, checked by
    // their metadata when `policy.set` writes the policy.
    policy::register(m);
    choice::register(m);
    settings::register(m);
}

/// Records the module's document types that have no print form of their own (`Manifest::unprinted`,
/// D13 of `App::build`). These are gaps in the product, and the list may only shrink
/// (`server/tests/it/d13_exceptions.txt`).
pub(crate) const UNPRINTED: &str = "the document type has no print form of its own yet";
