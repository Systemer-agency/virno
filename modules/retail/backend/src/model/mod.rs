//! The model of the module: the code, the catalog `retail.store`, the typed policy section
//! `retail`, the choice predicates, the scope of the average markup percentage, the conditional
//! buyer «Неплатник», the items the module posts to and the roles of the parties of its documents.

pub mod catalogs;
pub mod choice;
pub mod items;
pub mod nonpayer;
pub mod policy;
pub mod roles;
pub mod scope;

use engine::ModuleBuilder;

/// Code of the module (`ModuleInfo.code`, the RPC prefix `retail.*`, the policy section and the
/// menu section `retail`).
pub const MODULE: &str = "retail";

/// The analytic type «Точка продажу»: the shop warehouses.
pub const POINT_TYPE: &str = "retail.point";

/// Registers the catalogs, the choice predicates and the section of the policy with its options.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    catalogs::register(m);
    choice::register(m);
    policy::register(m);
}
