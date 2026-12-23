//! The memo of one call (`CallMemo`).
//!
//! The answer of a form names every reference it holds: a document of 200 rows, each with a
//! product, a unit and an account, would otherwise read every name one by one. The call memo reads
//! the names of the references of a whole object in one query (`IN (…)`,
//! [`ReadCtx::prefetch_names`]) and keeps what the call has already read ([`ReadCtx::repr`]).
//!
//! It is not a cache between calls: the dispatcher creates one per call and drops it with the call.
//! Inside a write it is cleared at every change the transaction notifies
//! ([`crate::WriteCtx::notify`]), so a card renamed or a policy changed by the same call is read
//! again by the next read.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

use kernel::Id;
use serde_json::Value;

use crate::ctx::ReadCtx;
use crate::error::Result;
use crate::meta::{FieldKind, FieldMeta};

/// The memo of one call (see the module docs).
#[derive(Debug, Default)]
pub struct CallMemo {
    /// The display text of a referenced id (a catalog item's name, a document's title).
    names: Mutex<HashMap<String, String>>,
    /// How many names were read one by one (not found in the memory): the budget of a form.
    misses: AtomicU64,
}

impl CallMemo {
    /// An empty memory.
    pub fn new() -> CallMemo {
        CallMemo::default()
    }

    /// The names; a panic in another lock holder leaves nothing inconsistent here, since each name
    /// is a whole value.
    fn names(&self) -> MutexGuard<'_, HashMap<String, String>> {
        self.names.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Forgets everything (a change of the transaction).
    pub(crate) fn forget(&self) {
        self.names().clear();
    }

    pub(crate) fn name(&self, id: &str) -> Option<String> {
        self.names().get(id).cloned()
    }

    /// A name read one by one ([`ReadCtx::repr`] past the memory).
    pub(crate) fn missed(&self) {
        self.misses.fetch_add(1, Ordering::Relaxed);
    }

    /// How many names the call read one by one.
    pub fn misses(&self) -> u64 {
        self.misses.load(Ordering::Relaxed)
    }

    pub(crate) fn keep(&self, id: &str, text: &str) {
        self.names().insert(id.to_string(), text.to_string());
    }

    /// The number of names in the memo (for tests).
    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.names().len()
    }
}

/// The ids referenced by the fields `fields` of `row`.
pub(crate) fn ref_ids(
    fields: &[FieldMeta],
    row: &serde_json::Map<String, Value>,
    out: &mut HashSet<String>,
) {
    for f in fields {
        if f.kind == FieldKind::Ref
            && let Some(Value::String(id)) = row.get(&f.name)
            && !id.is_empty()
        {
            out.insert(id.clone());
        }
    }
}

impl ReadCtx<'_> {
    /// Reads the names of the catalog items among `ids` in one query into the call memo, so a later
    /// [`ReadCtx::repr`] of any of them reads nothing. Without a memo (a context the platform made
    /// itself), does nothing.
    pub fn prefetch_names(&self, ids: &HashSet<String>) -> Result<()> {
        let Some(memo) = self.memo() else {
            return Ok(());
        };
        let wanted: Vec<Id> = ids
            .iter()
            .filter(|id| memo.name(id).is_none())
            // saturate(not_only_ids): one prefetch gathers the values of any field, and a code or a
            // date is not a catalog item; `repr` reads each value itself later
            .filter_map(|id| Id::parse(id).ok())
            .collect();
        if wanted.is_empty() {
            return Ok(());
        }
        // Reads in chunks to stay under the limit of variables in a statement.
        for chunk in wanted.chunks(500) {
            let mut p = crate::platform::sql::SqlParams::new();
            let set: HashSet<Id> = chunk.iter().copied().collect();
            let cond = p.ids_in("id", &set, false);
            let mut stmt = self.conn().prepare_cached(&format!(
                "SELECT id, name FROM pri_core_catalog_items WHERE {cond}"
            ))?;
            let rows = stmt.query_map(p.refs().as_slice(), |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
            })?;
            for row in rows {
                let (id, name) = row?;
                memo.keep(&id, &name);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::testing::TestApp;

    /// The reference names of an object are read in one query: after the prefetch no name is read
    /// one by one, and a change made by the call clears them.
    #[test]
    fn the_names_of_an_object_are_read_at_once() {
        let mut t = TestApp::new();
        let ids: HashSet<String> = (0..12)
            .map(|i| {
                t.ok(
                    "catalog.save",
                    json!({"type": "counterparty", "item": {"name": format!("ТОВ «Пам'ять {i}»"),
                        "data": {"kind": "LEGAL"}}}),
                )["id"]
                    .as_str()
                    .unwrap()
                    .to_string()
            })
            .collect();
        let memo = CallMemo::new();
        let app = std::sync::Arc::clone(&t.app);
        let ctx = crate::testing::write_ctx(&app, &t.conn).with_memo(&memo);
        ctx.prefetch_names(&ids).unwrap();
        for id in &ids {
            assert!(ctx.repr(id).unwrap().starts_with("ТОВ «Пам'ять"));
        }
        assert_eq!(memo.misses(), 0, "every name came from the one query");
        assert_eq!(memo.len(), ids.len());
        let mut ctx = ctx;
        ctx.notify(crate::audit::AuditEntity::Catalog, "x", "SAVED");
        assert_eq!(memo.len(), 0, "a change forgets the names");
    }

    #[test]
    fn the_memory_keeps_and_forgets() {
        let m = CallMemo::new();
        m.keep("a", "ТОВ «Альфа»");
        assert_eq!(m.name("a").as_deref(), Some("ТОВ «Альфа»"));
        assert_eq!(m.len(), 1);
        m.forget();
        assert_eq!(m.name("a"), None);
    }
}
