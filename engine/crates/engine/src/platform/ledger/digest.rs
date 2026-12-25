//! The canonical digest of a recorder's rows: what the journal of movements seals
//! ([`super::journal`]) and what `Calculator::verify` and `integrity.repost.start` compare.
//!
//! **Definition (deterministic, independent of row ids and of row order).** For a recorder and a
//! source, every GL entry, register movement and information register record becomes one line: the
//! canonical line of its guarded columns ([`super::canonical`]: sparse, named, built in Rust from
//! the raw columns). The row id, the line number and the subject of an explanation are left out (a
//! rewrite renumbers the row ids but does not change the books):
//!
//! ```text
//! entry    = canonical_line('gl', <the columns closing_input, analytic, protected of gl_entries>)
//! movement = canonical_line('reg', <the same of reg_movements>)
//! record   = canonical_line('info', <the same of info_records>)   -- under the source 'info'
//! digest   = hex(sha256(for line in sorted(lines): line + "\n"))
//! ```
//!
//! The columns come from the single declaration of the books' columns ([`super::columns`]), so the
//! class 8 function account (`origin_*`), the cost objects, the dimension sets, the entry kind and
//! the movement attributes are sealed with the rest. A `NULL` column writes no bytes, so adding a
//! column later leaves every digest unchanged. Lines are sorted as byte strings; a line never
//! contains the byte `\n` (control characters in text are escaped). A source without rows has the
//! digest of the empty input, [`EMPTY_DIGEST`]. Costing requests are calculator inputs, not
//! movements of the books, so they are not part of the digest.

use std::collections::BTreeMap;

use kernel::Id;
use rusqlite::Connection;
use sha2::{Digest as _, Sha256};

use super::canonical::stored_line;
use super::columns::{GlEntryRow, InfoRecordRow, RegMovementRow};
use crate::error::Result;
use crate::typed::BookColumns;

/// The digest of no rows: `sha256("")`.
pub const EMPTY_DIGEST: &str = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";

/// The source the records of the information registers of a recorder are digested under (the
/// table has no source: a document writes them with its posting).
pub(crate) const INFO_SOURCE: &str = "info";

/// The digest of a set of canonical lines (sorted here as byte strings).
pub(crate) fn digest_lines(mut lines: Vec<Vec<u8>>) -> String {
    lines.sort_unstable();
    let mut h = Sha256::new();
    for l in &lines {
        h.update(l);
        h.update(b"\n");
    }
    hex::encode(h.finalize())
}

/// The canonical lines of a recorder by source.
pub(crate) fn recorder_lines(
    conn: &Connection,
    recorder: &Id,
) -> Result<BTreeMap<String, Vec<Vec<u8>>>> {
    let mut out: BTreeMap<String, Vec<Vec<u8>>> = BTreeMap::new();
    lines_into::<GlEntryRow<'static>>(conn, entries_by_recorder_sql(), recorder, &mut out)?;
    lines_into::<RegMovementRow<'static>>(conn, movements_by_recorder_sql(), recorder, &mut out)?;
    lines_into::<InfoRecordRow<'static>>(conn, records_by_recorder_sql(), recorder, &mut out)?;
    Ok(out)
}

/// The canonical lines of a recorder's rows of `C`, by source (`sql` selects the source, then the
/// guarded columns).
fn lines_into<C: BookColumns>(
    conn: &Connection,
    sql: &str,
    recorder: &Id,
    out: &mut BTreeMap<String, Vec<Vec<u8>>>,
) -> Result<()> {
    let mut stmt = conn.prepare_cached(sql)?;
    let mut rows = stmt.query([recorder])?;
    while let Some(r) = rows.next()? {
        out.entry(r.get(0)?)
            .or_default()
            .push(stored_line::<C>(r, 1)?);
    }
    Ok(())
}

/// The digest of each source of a recorder that has rows.
pub(crate) fn recorder_digests(
    conn: &Connection,
    recorder: &Id,
) -> Result<BTreeMap<String, String>> {
    Ok(recorder_lines(conn, recorder)?
        .into_iter()
        .map(|(source, lines)| (source, digest_lines(lines)))
        .collect())
}

/// The digests of every recorder of `org` by source, of the rows dated after `after` whose source
/// passes `keep`: what a full recalculation is compared by when the former rule keeps the earlier
/// rows ([`crate::calc::Calculator::verified_after`]).
pub(crate) fn org_digests_after(
    conn: &Connection,
    org: &Id,
    after: chrono::NaiveDate,
    keep: impl Fn(&str) -> bool,
) -> Result<BTreeMap<Id, BTreeMap<String, String>>> {
    let mut lines: BTreeMap<(Id, String), Vec<Vec<u8>>> = BTreeMap::new();
    org_lines_into::<GlEntryRow<'static>>(conn, org, after, &keep, &mut lines)?;
    org_lines_into::<RegMovementRow<'static>>(conn, org, after, &keep, &mut lines)?;
    let mut out: BTreeMap<Id, BTreeMap<String, String>> = BTreeMap::new();
    for ((recorder, source), l) in lines {
        out.entry(recorder)
            .or_default()
            .insert(source, digest_lines(l));
    }
    Ok(out)
}

fn org_lines_into<C: BookColumns>(
    conn: &Connection,
    org: &Id,
    after: chrono::NaiveDate,
    keep: &impl Fn(&str) -> bool,
    out: &mut BTreeMap<(Id, String), Vec<Vec<u8>>>,
) -> Result<()> {
    let mut stmt = conn.prepare_cached(&format!(
        "SELECT recorder_id, source, {} FROM {} WHERE org_id = ?1 AND date > ?2",
        C::GUARDED_COLUMNS,
        C::TABLE
    ))?;
    let mut rows = stmt.query(rusqlite::params![org, after])?;
    while let Some(r) = rows.next()? {
        let source: String = r.get(1)?;
        if keep(&source) {
            out.entry((r.get(0)?, source))
                .or_default()
                .push(stored_line::<C>(r, 2)?);
        }
    }
    Ok(())
}

fn entries_by_recorder_sql() -> &'static str {
    // One text per process: the statement is cached by its text.
    static SQL: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    SQL.get_or_init(|| {
        format!(
            "SELECT source, {} FROM {} WHERE recorder_id = ?1",
            GlEntryRow::GUARDED_COLUMNS,
            GlEntryRow::TABLE
        )
    })
}

fn movements_by_recorder_sql() -> &'static str {
    static SQL: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    SQL.get_or_init(|| {
        format!(
            "SELECT source, {} FROM {} WHERE recorder_id = ?1",
            RegMovementRow::GUARDED_COLUMNS,
            RegMovementRow::TABLE
        )
    })
}

fn records_by_recorder_sql() -> &'static str {
    static SQL: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    SQL.get_or_init(|| {
        format!(
            "SELECT '{INFO_SOURCE}', {} FROM {} WHERE recorder_id = ?1",
            InfoRecordRow::GUARDED_COLUMNS,
            InfoRecordRow::TABLE
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_digest_ignores_the_order_and_has_a_fixed_empty_value() {
        assert_eq!(digest_lines(Vec::new()), EMPTY_DIGEST);
        let a = digest_lines(vec![b"gl|amount:1".to_vec(), b"gl|amount:2".to_vec()]);
        let b = digest_lines(vec![b"gl|amount:2".to_vec(), b"gl|amount:1".to_vec()]);
        assert_eq!(a, b);
        assert_ne!(a, digest_lines(vec![b"gl|amount:1".to_vec()]));
    }
}
