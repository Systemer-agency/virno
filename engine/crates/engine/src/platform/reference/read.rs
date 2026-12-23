//! Typed reading of a reference data set stored in the database table (`SetTarget::Table`): a
//! module names its set with a key of its row type, as it names a norm, and reads it through any
//! context:
//!
//! ```ignore
//! pub const TREASURY: RefSet<TreasuryRow> = RefSet::new("engine.treasury_kyiv");
//! let row = TREASURY.on(ctx, iban, date)?;
//! ```
//!
//! The rows are read from the database every time (a small table, by its primary key). There is no
//! copy in process memory, so two databases on one server may hold two versions of a set. Among the
//! inputs of a verdict the read has the class `Reference`: after a pack is applied, the verdict is
//! judged again.

use std::marker::PhantomData;

use chrono::NaiveDate;
use rusqlite::{Connection, params};
use serde::de::DeserializeOwned;

use crate::error::{Error, Result};
use crate::platform::document::posting::BoundedReads;
use crate::platform::document::posting::reads::reads_of;

/// A row of a set read from the database, with data of the set's type.
#[derive(Debug, Clone, PartialEq)]
pub struct RefRow<T> {
    pub key: String,
    pub valid_from: Option<NaiveDate>,
    pub valid_to: Option<NaiveDate>,
    pub name: String,
    pub data: T,
}

impl<T> RefRow<T> {
    /// Whether the row is in force on `on`.
    pub fn in_force(&self, on: NaiveDate) -> bool {
        self.valid_from.is_none_or(|f| f <= on) && self.valid_to.is_none_or(|t| on <= t)
    }
}

/// The key of a table set, typed by the type `T` of its rows.
#[repr(transparent)]
pub struct RefSet<T> {
    pub code: &'static str,
    row: PhantomData<fn() -> T>,
}

impl<T> Clone for RefSet<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> Copy for RefSet<T> {}

impl<T> std::fmt::Debug for RefSet<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "RefSet({})", self.code)
    }
}

impl<T: DeserializeOwned> RefSet<T> {
    pub const fn new(code: &'static str) -> Self {
        RefSet {
            code,
            row: PhantomData,
        }
    }

    /// All rows of the set in the database, by key and date; empty if the set is not applied.
    pub fn rows<C: BoundedReads + ?Sized>(&self, reads: &C) -> Result<Vec<RefRow<T>>> {
        let ctx = reads_of(reads);
        let _class = crate::platform::verdict::capture::reference(ctx.capture_key());
        rows_of(ctx.conn(), self.code, None, None)
    }

    /// The rows of the key `key`, by date.
    pub fn of_key<C: BoundedReads + ?Sized>(&self, reads: &C, key: &str) -> Result<Vec<RefRow<T>>> {
        let ctx = reads_of(reads);
        let _class = crate::platform::verdict::capture::reference(ctx.capture_key());
        rows_of(ctx.conn(), self.code, Some(key), None)
    }

    /// The rows whose key starts with `prefix` (`62.01/` for keys `<КВЕД>/<NACE>`), by key and
    /// date.
    pub fn with_prefix<C: BoundedReads + ?Sized>(
        &self,
        reads: &C,
        prefix: &str,
    ) -> Result<Vec<RefRow<T>>> {
        let ctx = reads_of(reads);
        let _class = crate::platform::verdict::capture::reference(ctx.capture_key());
        rows_of(ctx.conn(), self.code, None, Some(prefix))
    }

    /// The row of the key `key` in force on `on`.
    pub fn on<C: BoundedReads + ?Sized>(
        &self,
        reads: &C,
        key: &str,
        on: NaiveDate,
    ) -> Result<Option<RefRow<T>>> {
        Ok(self
            .of_key(reads, key)?
            .into_iter()
            .find(|r| r.in_force(on)))
    }

    /// Whether the set is applied to the database (a pack brought it).
    pub fn applied<C: BoundedReads + ?Sized>(&self, reads: &C) -> Result<bool> {
        let ctx = reads_of(reads);
        let _class = crate::platform::verdict::capture::reference(ctx.capture_key());
        applied_in(ctx.conn(), self.code)
    }
}

/// Whether the set `code` (of a table or of a catalog) is applied to the database, that is, a pack
/// brought it.
pub fn is_applied<C: BoundedReads + ?Sized>(reads: &C, code: &str) -> Result<bool> {
    let ctx = reads_of(reads);
    let _class = crate::platform::verdict::capture::reference(ctx.capture_key());
    applied_in(ctx.conn(), code)
}

/// Whether the set `code` is applied to the database of `conn`.
pub(crate) fn applied_in(conn: &Connection, code: &str) -> Result<bool> {
    Ok(conn
        .prepare_cached("SELECT EXISTS(SELECT 1 FROM pri_core_reference_sets WHERE code = ?1)")?
        .query_row([code], |r| r.get(0))?)
}

fn rows_of<T: DeserializeOwned>(
    conn: &Connection,
    set: &str,
    key: Option<&str>,
    prefix: Option<&str>,
) -> Result<Vec<RefRow<T>>> {
    let mut stmt = conn.prepare_cached(
        "SELECT key, valid_from, valid_to, name, data FROM pri_core_reference_rows
         WHERE set_code = ?1 AND (?2 IS NULL OR key = ?2)
           AND (?3 IS NULL OR substr(key, 1, length(?3)) = ?3)
         ORDER BY key, valid_from",
    )?;
    let raw = stmt
        .query_map(params![set, key, prefix], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Option<String>>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    raw.into_iter()
        .map(|(key, from, to, name, data)| {
            let date = |t: &str| -> Result<NaiveDate> {
                kernel::parse_date(t).map_err(|e| {
                    Error::internal(format!("набір «{set}», ключ «{key}»: дата «{t}»: {e}"))
                })
            };
            let valid_from = if from.is_empty() {
                None
            } else {
                Some(date(&from)?)
            };
            let valid_to = to.as_deref().map(date).transpose()?;
            let data: T = serde_json::from_str(&data).map_err(|e| {
                Error::internal(format!("набір «{set}», ключ «{key}»: дані рядка: {e}"))
            })?;
            Ok(RefRow {
                key,
                valid_from,
                valid_to,
                name,
                data,
            })
        })
        .collect()
}
