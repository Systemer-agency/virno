//! The catalog reads that a query filter expands into: the items under groups and the names of the
//! items of a type.

use std::collections::HashSet;

use crate::ctx::ReadCtx;
use crate::error::Result;
use crate::platform::ledger::registers::SqlParams;

/// SQL for the names of the items of a type.
const NAMES: &str = "SELECT id, name FROM pri_core_catalog_items WHERE type = ?1";

impl ReadCtx<'_> {
    /// The ids of `groups` and of the catalog items under them, the groups first and then level by
    /// level; `None` if there are more than `max` of them (checked after every level).
    pub fn catalog_subtree(&self, groups: &[String], max: usize) -> Result<Option<Vec<String>>> {
        let mut seen: HashSet<String> = groups.iter().cloned().collect();
        let mut out: Vec<String> = groups.to_vec();
        let mut frontier: Vec<String> = groups.to_vec();
        while !frontier.is_empty() {
            let mut next = Vec::new();
            for chunk in frontier.chunks(500) {
                let mut p = SqlParams::new();
                let phs: Vec<String> = chunk.iter().map(|id| p.push(id.clone())).collect();
                let sql = format!(
                    "SELECT id FROM pri_core_catalog_items WHERE parent_id IN ({})",
                    phs.join(", ")
                );
                #[cfg(any(test, feature = "test-stubs"))]
                super::trace::push(&sql, &p);
                let mut stmt = self.conn().prepare(&sql)?;
                let refs = p.refs();
                let rows = stmt.query_map(refs.as_slice(), |r| r.get::<_, String>(0))?;
                for id in rows {
                    let id = id?;
                    if seen.insert(id.clone()) {
                        next.push(id.clone());
                        out.push(id);
                    }
                }
            }
            if out.len() > max {
                return Ok(None);
            }
            frontier = next;
        }
        Ok(Some(out))
    }

    /// The ids and the names of the items of `catalog_type`.
    pub fn catalog_names(&self, catalog_type: &str) -> Result<Vec<(String, String)>> {
        #[cfg(any(test, feature = "test-stubs"))]
        {
            let mut p = SqlParams::new();
            p.push(catalog_type.to_string());
            super::trace::push(NAMES, &p);
        }
        let mut stmt = self.conn().prepare_cached(NAMES)?;
        let rows = stmt.query_map([catalog_type], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}

#[cfg(test)]
mod tests {
    use crate::testing::TestApp;

    #[test]
    fn a_subtree_over_the_limit_is_none() {
        let t = TestApp::new();
        let groups = vec!["g".to_string()];
        assert_eq!(
            t.read(|ctx| ctx.catalog_subtree(&groups, 1)),
            Some(groups.clone())
        );
        assert_eq!(t.read(|ctx| ctx.catalog_subtree(&groups, 0)), None);
        assert!(t.read(|ctx| ctx.catalog_names("no_such_type")).is_empty());
    }
}
