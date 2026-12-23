//! Where the analytic types and values are used in the books: the reads that the rules of the
//! catalogs and of the organization need (`engine.analytic_type_frozen`,
//! `engine.analytic_object_subtype_frozen`, `analytics.rule.set`). The SQL of the dimension sets
//! (`led_core_dim_set*`) lives only in `engine::platform::analytics` (the rule `raw-sql`), so other
//! layers query it here.

use chrono::NaiveDate;
use kernel::Id;
use rusqlite::Connection;

use crate::error::Result;

/// Whether any dimension set in the database has a pair of type `code`.
pub(crate) fn type_in_sets(conn: &Connection, code: &str) -> Result<bool> {
    Ok(conn
        .prepare_cached("SELECT EXISTS(SELECT 1 FROM led_core_dim_set_items WHERE type = ?1)")?
        .query_row([code], |r| r.get(0))?)
}

/// Whether any dimension set in the database has the value `value`.
pub(crate) fn value_in_sets(conn: &Connection, value: &Id) -> Result<bool> {
    Ok(conn
        .prepare_cached("SELECT EXISTS(SELECT 1 FROM led_core_dim_set_items WHERE value = ?1)")?
        .query_row([value], |r| r.get(0))?)
}

/// An entry with a value of a type on a side.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TypeOnEntry {
    pub(crate) recorder: Id,
    pub(crate) date: NaiveDate,
    pub(crate) dr: Option<String>,
    pub(crate) cr: Option<String>,
    /// The debit carries a value of the type (in its set or as its cost object).
    pub(crate) on_dr: bool,
    pub(crate) on_cr: bool,
}

/// The entries of `org` dated within `[from, until)` (no upper bound if `until` is `None`) that
/// carry a value of type `code` on a side, in the set or as the cost object (an object of the
/// type), ordered by date.
pub(crate) fn entries_with_type(
    conn: &Connection,
    org: &Id,
    from: NaiveDate,
    until: Option<NaiveDate>,
    code: &str,
) -> Result<Vec<TypeOnEntry>> {
    let mut stmt = conn.prepare_cached(
        "SELECT e.recorder_id, e.date, e.dr_account, e.cr_account,
                EXISTS(SELECT 1 FROM led_core_dim_set_items i WHERE i.set_key = e.dr_dims AND i.type = ?3)
                 OR EXISTS(SELECT 1 FROM pri_core_catalog_items o WHERE o.id = e.dr_carrier AND o.subtype = ?3),
                EXISTS(SELECT 1 FROM led_core_dim_set_items i WHERE i.set_key = e.cr_dims AND i.type = ?3)
                 OR EXISTS(SELECT 1 FROM pri_core_catalog_items o WHERE o.id = e.cr_carrier AND o.subtype = ?3)
           FROM led_core_gl_entries e
          WHERE e.org_id = ?1 AND e.date >= ?2 AND (?4 IS NULL OR e.date < ?4)
            AND (e.dr_dims IS NOT NULL OR e.cr_dims IS NOT NULL
                 OR e.dr_carrier IS NOT NULL OR e.cr_carrier IS NOT NULL)
          ORDER BY e.date",
    )?;
    let rows = stmt.query_map(rusqlite::params![org, from, code, until], |r| {
        Ok(TypeOnEntry {
            recorder: r.get(0)?,
            date: r.get(1)?,
            dr: r.get(2)?,
            cr: r.get(3)?,
            on_dr: r.get(4)?,
            on_cr: r.get(5)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}
