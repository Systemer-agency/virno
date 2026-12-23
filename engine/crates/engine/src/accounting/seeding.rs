//! Helpers for seeders: «create the catalog item with this code if it is missing», and looking up a
//! seeded item by its code (one shared helper instead of boilerplate in each crate).
//!
//! A seeder runs once per database (`AppBuilder::seeder`), but it must not duplicate an item with
//! the same code that already exists, whether an earlier seeder (of another module or of an older
//! version of the database) or the user created it. [`ensure_catalog_item`] creates the item only
//! if no item of the type has the code (an item marked for deletion does not count, as in
//! `ReadCtx::catalog_by_code`); the data of an existing item is left as it is.

use kernel::Id;
use serde_json::Value;

use crate::ctx::WriteCtx;
use crate::error::{Error, Result};
use crate::platform::catalog::predefined::is_predefined;
use crate::posting::PostingReads;

/// Creates an item of `catalog_type` with `code`, `name` and `data` (validated like any save:
/// `WriteCtx::create_catalog_item`) unless an item with the code exists; returns `true` if it was
/// created. The item is predefined: a code that the core or the module did not declare
/// (`ModuleBuilder::predefined`) is a program error, so the list that saving a card checks against
/// is complete.
pub fn ensure_catalog_item(
    ctx: &mut WriteCtx<'_>,
    catalog_type: &str,
    code: &str,
    name: &str,
    data: Value,
) -> Result<bool> {
    if !is_predefined(ctx.app(), catalog_type, code) {
        return Err(Error::internal(format!(
            "початкове заповнення створює елемент «{code}» довідника «{catalog_type}», не \
             оголошений наперед заданим (ModuleBuilder::predefined)"
        )));
    }
    if ctx.catalog_by_code(catalog_type, code)?.is_some() {
        return Ok(false);
    }
    ctx.create_catalog_item(catalog_type, code, name, data)?;
    Ok(true)
}

/// [`ensure_catalog_item`] for a list of `(code, name, data)`, in its order.
pub fn ensure_catalog_items(
    ctx: &mut WriteCtx<'_>,
    catalog_type: &str,
    items: impl IntoIterator<Item = (impl AsRef<str>, impl AsRef<str>, Value)>,
) -> Result<()> {
    for (code, name, data) in items {
        ensure_catalog_item(ctx, catalog_type, code.as_ref(), name.as_ref(), data)?;
    }
    Ok(())
}

/// The id of a seeded item by its code, when it exists (the user may have marked it for
/// deletion).
pub fn seeded(
    ctx: &dyn crate::posting::BoundedReads,
    catalog_type: &str,
    code: &str,
) -> Result<Option<Id>> {
    Ok(ctx.catalog_by_code(catalog_type, code)?.map(|i| i.id))
}

/// The id of a seeded item by its code; `NotFound` when it does not exist.
pub fn require_seeded(ctx: &dyn PostingReads, catalog_type: &str, code: &str) -> Result<Id> {
    Ok(ctx.require_catalog_by_code(catalog_type, code)?.id)
}

/// Income item «Відшкодування раніше списаних активів» (716): the recovery of a loss from the
/// culpable party. The modules that write off stock seed it (`mod-inventory`, `mod-retail`), and
/// the modules that book the recovery read it (also `mod-fuel`). Its code lives in the core so that
/// no module names a constant of another.
pub const LOSS_RECOVERY_ITEM: &str = "loss_recovery";

/// Expense item «Природний убуток у межах норм» (947): natural loss written off within the norms,
/// with no VAT liabilities under п. 198.5 ПКУ. The modules that write off stock seed it
/// (`mod-inventory`, `mod-retail`); its code lives in the core, like [`LOSS_RECOVERY_ITEM`].
pub const NATURAL_LOSS_ITEM: &str = "natural_loss";

/// Expense item «Уцінка запасів нижче собівартості» (946; НП(С)БО 9 п. 25, 28): the write-down of
/// stock to its net realizable value (`mod-inventory`) and a shop's markdown of goods below their
/// cost (`mod-retail`). It is a predefined item of the core, so its code belongs to the core rather
/// than to either module.
pub const INVENTORY_WRITEDOWN_ITEM: &str = "inventory_writedown";
