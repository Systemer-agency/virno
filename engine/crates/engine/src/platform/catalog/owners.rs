//! The owner index of subordinate catalog items
//! ([`crate::platform::storage::tables::CATALOG_OWNERS`]): one row per item whose type declares an
//! owner ([`crate::meta::OwnerMeta`]: a counterparty's contracts and bank accounts) and whose owner
//! field names one. It is a projection of the card (`DerivedKind::Projection`): the generic
//! projection writer (`storage::projection::write_object`) writes it in the transaction of every
//! card write, and it is rebuilt and checked by projecting every card. So reading «the items of an
//! owner» is a keyed read: O(result) however large the catalog, never a scan or a silently
//! truncated page.

use kernel::Id;
use rusqlite::types::Value as SqlValue;

use rusqlite::params;

use super::{CatalogItem, ITEM_COLS, row_to_item};
use crate::app::App;
use crate::ctx::ReadCtx;
use crate::error::Result;
use crate::fields::Fields;
use crate::platform::storage::projection::{Object, Source};
use crate::platform::storage::{Derived, DerivedKind, Projection, tables};

/// The owner index: a projection of the card ([`owner_of`]).
pub static DERIVED: Derived = Derived {
    tables: &[tables::CATALOG_OWNERS],
    version: 2,
    title: "Власники елементів підпорядкованих довідників (договори контрагента)",
    kind: DerivedKind::Projection(&OwnerOf),
};

/// The projection behind [`DERIVED`]: one row `(item_id, owner_id, type)` for a card whose type
/// declares an owner and that names one.
#[derive(Debug)]
struct OwnerOf;

impl Projection for OwnerOf {
    fn source(&self) -> Source {
        Source::CatalogItems
    }

    fn object_column(&self) -> &'static str {
        "item_id"
    }

    fn project(&self, app: &App, object: Object<'_>) -> Result<Vec<Vec<SqlValue>>> {
        let Object::Card(item) = object else {
            return Ok(Vec::new());
        };
        Ok(owner_of(app, item)?
            .map(|owner| {
                vec![
                    SqlValue::Text(item.id.to_string()),
                    SqlValue::Text(owner.to_string()),
                    SqlValue::Text(item.catalog_type.clone()),
                ]
            })
            .into_iter()
            .collect())
    }
}

/// The owner that an item names in the owner field of its type. `None` if the type has no owner or
/// the field is blank; a value that is not an id is an error.
pub(crate) fn owner_of(app: &App, item: &CatalogItem) -> Result<Option<Id>> {
    let Some(field) = app
        .catalog_meta(&item.catalog_type)
        .and_then(|m| m.owner.as_ref())
        .map(|o| o.field.clone())
    else {
        return Ok(None);
    };
    // A value that is not an id is an error of the card, not an item without an owner.
    item.data.get_id(&field)
}

/// The SQL of [`ReadCtx::catalog_items_of_owner`]: `?1` the owner, `?2` the type.
pub(super) fn of_owner_sql() -> String {
    format!(
        "SELECT {ITEM_COLS} FROM pri_core_catalog_items \
         WHERE id IN (SELECT o.item_id FROM drv_core_catalog_owners o \
         WHERE o.owner_id = ?1 AND o.type = ?2) \
         AND deletion_mark = 0 AND is_group = 0 ORDER BY ulower(name), id"
    )
}

impl ReadCtx<'_> {
    /// Items of the catalog `catalog_type` whose owner is `owner` (a counterparty's contracts),
    /// sorted by name, without groups and items marked for deletion. A keyed read of the owner
    /// index: complete and O(result).
    pub fn catalog_items_of_owner(
        &self,
        catalog_type: &str,
        owner: &Id,
    ) -> Result<Vec<CatalogItem>> {
        // Records what class of data this read depends on, for the verdict, just as a read through
        // the posting context does (the engine or a module calls the method directly;
        // `platform::verdict::capture::of_method`).
        let _read =
            crate::platform::verdict::capture::method(self.capture_key(), "catalog_items_of_owner");
        // The items by the index of the owners (`drv_core_catalog_owners__ix_owner`), each by its
        // primary key.
        let mut stmt = self.conn().prepare_cached(&of_owner_sql())?;
        let rows = stmt.query_map(params![owner, catalog_type], row_to_item)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}
