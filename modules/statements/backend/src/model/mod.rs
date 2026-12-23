//! The concepts of the statements: the forms as data (editions), the published mapping of the chart
//! of accounts, the policy options, the module's own tables, the legal norms and the extension of
//! the organization card.

/// Code of the module (`module` of its objects in the metadata and in `rpc.discover`).
pub const MODULE: &str = "statements";

/// Code of the «Податок на прибуток» items in the core catalogs `tax` (641) and `expense_item`
/// (981): the cash flow statement uses it to tell profit tax from other taxes (lines 3116, 3580 and
/// the working capital of form 3-н).
pub const PROFIT_TAX_ITEM: &str = "profit_tax";

pub mod edition;
pub mod forms;
pub mod mapping;
pub mod norms;
pub mod policy;
pub mod schema;

use engine::prelude::*;

/// Registers the module's own tables and the section of the policy (the warning on the organization
/// card is in [`crate::extensions::organization`]).
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.migrations(schema::MIGRATIONS);
    m.tables(schema::TABLES);
    policy::register(m);
    norms::register(m);
}
