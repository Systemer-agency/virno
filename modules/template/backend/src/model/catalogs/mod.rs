//! The module's catalogs, one file per catalog type.

pub mod template_item;

pub use template_item::{TEMPLATE_ITEM, TemplateItem, TemplateItemData};

use engine::ModuleBuilder;

/// Registers the catalog types. The verb returns the handle of the type; `.typed::<K>()` ties it to
/// its marker (a marker with a different code is `build` error D02), and the invariants of the card
/// belong to the marker (`impl CatalogInvariants`).
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.catalog(TemplateItem).typed::<TemplateItem>().invariants();
}
