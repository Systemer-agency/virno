//! The model of the module: its code, the operations of the money documents with their
//! directions and cash-flow items ([`ops`]) and the typed policy section `cash` ([`policy`]).

pub mod ops;
pub mod policy;
pub mod settings;

use engine::ModuleBuilder;

/// Code of the module (`ModuleInfo.code`, `DocumentTypeMeta.module`, the policy section).
pub const MODULE: &str = "cash";

/// Registers the section `cash` of the accounting policy.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    policy::register(m);
    settings::register(m);
}

/// Records the module's document types that have no print form of their own (`Manifest::unprinted`,
/// D13 of `App::build`). These are gaps in the product, and the list may only shrink
/// (`server/tests/it/d13_exceptions.txt`).
pub(crate) const UNPRINTED: &str = "the document type has no print form of its own yet";
