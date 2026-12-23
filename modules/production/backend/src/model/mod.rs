//! The model of the module: the code and the menu section, the typed policy section, the concepts
//! with their typed reads (cost articles, division settings, planned cost), the shared field
//! metadata and the catalog `production.bom`.

pub mod articles;
pub mod catalogs;
pub mod divisions;
pub mod fields;
pub mod plan;
pub mod policy;

use engine::ModuleBuilder;
use engine::app::Policy;
use engine::policy_checks::PolicyChecks;

/// Code of the module (`ModuleInfo.code`, `DocumentTypeMeta.module`).
pub const MODULE: &str = "production";
/// Section of the user interface the module places its types in.
pub const SECTION: &str = "production";

/// The «Виробниче замовлення» analytics type: a separate list, a cost object of job-order costing;
/// a production order refers to its object.
pub const ORDER_TYPE: &str = "production.order";

/// The organizations the module applies to: those that declare they have their own production («Є
/// власне виробництво»), whatever the kind of person. A ФОП may have production too: on the single
/// tax the cost is management accounting, and the tax base is the income (п. 292.1 ПКУ). The steps
/// of legal entity accounting (class 8, 79) narrow themselves at the step
/// (`ClosingStep::legal_entity_only`). This is the one declaration of the area: the manifest and
/// the «Виробництво» section read it; the section of the order on the accounting policy inherits
/// the module.
pub fn applies() -> engine::Visibility {
    engine::Visibility::flag(engine::ProfileFlag::HasProduction)
}

/// Registers the policy section and the catalogs (the module has no separate table).
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    // Section `production` of the accounting policy: shown on the policy form and checked by
    // `policy.set` before it is written.
    m.policy(Policy::section(policy::order_section()));
    policy::register_options(m);
    m.contribute::<PolicyChecks>(policy::check);
    catalogs::register(m);
}

/// Records the module's document types that have no print form of their own (`Manifest::unprinted`,
/// D13 of `App::build`). These are gaps in the product, and the list may only shrink
/// (`server/tests/it/d13_exceptions.txt`).
pub(crate) const UNPRINTED: &str = "the document type has no print form of its own yet";
