//! The model of the module: its code and menu section, the accounts ([`accounts`]), the account
//! classes and tax groups ([`groups`]), the typed policy section `assets` ([`policy`]), the
//! extension of the core card `fixed_asset` with its typed view ([`catalogs`]), the choice
//! predicate `@assetState` of the asset fields ([`choice`]), and the legal norms outside the tax
//! groups ([`norms`]).

pub mod accounts;
pub mod catalogs;
pub mod choice;
pub mod groups;
pub mod norms;
pub mod policy;

pub use catalogs::fixed_asset::{AssetCard, CATALOG};

use engine::ModuleBuilder;

/// Code of the module (`ModuleInfo.code`, `DocumentTypeMeta.module`, the RPC prefix and the
/// policy section).
pub const MODULE: &str = "assets";
/// Section of the user interface the module places its types in.
pub const SECTION: &str = "assets";

/// Registers the policy section, the extensions of the core card of a fixed asset and the choice
/// predicate.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    // The `assets` section of the accounting policy: the typed options on the policy form
    // (`policy.set` refuses what their reader refuses).
    policy::register(m);
    crate::extensions::register(m);
    choice::register(m);
}

/// Records the module's document types that have no print form of their own (`Manifest::unprinted`,
/// D13 of `App::build`). These are gaps in the product, and the list may only shrink
/// (`server/tests/it/d13_exceptions.txt`).
pub(crate) const UNPRINTED: &str = "the document type has no print form of its own yet";
