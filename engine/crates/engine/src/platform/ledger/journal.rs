//! The journal of movements (`led_core_journal`): an append-only record of every replacement of a
//! recorder's rows, sealed into a SHA-256 chain. It serves Закон № 996-XIV ст. 9 ч. 7 (measures
//! against unauthorised and unnoticed correction of records in the registers) and Положення № 88
//! п. 6.4 (storage whose integrity can be checked).
//!
//! **When a record is written.** At commit (`WriteCtx::check_invariants`, stage 9 «seal»), for
//! every recorder whose entries or movements the transaction wrote or deleted through the write
//! API, and for every source of its rows, the current digest of the rows ([`super::digest`]) is
//! compared with the digest of the last record of (recorder, source); if it differs, a record is
//! appended. A source whose rows are all gone gets a record with [`super::digest::EMPTY_DIGEST`]. A
//! repost that writes the same rows again changes nothing in the books and appends nothing. All
//! records of one commit share `tx` (the previous `tx` + 1).
//!
//! **The chain.** For the record `id`:
//!
//! ```text
//! hash = hex(sha256(prev_hash + "\n" +
//!            json([id, tx, recorder_id, source, doc_version, rows_digest, actor, at])))
//! ```
//!
//! `prev_hash` is the hash of record `id − 1` ([`ZERO_HASH`] for the first one), `actor` is the id
//! of the calling user, `at` is the UTC commit time and `doc_version` is the document version at
//! commit. Triggers reject updating or deleting a record; re-initializing the database («Скидання
//! бази»: «Адміністрування → Ця база» or the login screen) drops the journal with it.
//!
//! **What the check finds** ([`verify_journal`], the rule `engine.ledger_journal_intact`): a
//! changed or removed record (the chain does not recompute or is broken), and rows of a recorder
//! that differ from what the journal sealed last, that is, a change to `led_core_gl_entries` or
//! `led_core_reg_movements` that bypassed the write API. Like the operations journal, the chain has
//! no secret: it **detects** an edit of the file by another program but does not protect against
//! someone who recomputes every hash.

use std::collections::{BTreeMap, BTreeSet};

use kernel::Id;
use rusqlite::{Connection, OptionalExtension};
use serde_json::json;
use sha2::{Digest as _, Sha256};

use super::canonical::stored_line;
use super::columns::{GlEntryRow, InfoRecordRow, RegMovementRow};
use super::digest::{EMPTY_DIGEST, INFO_SOURCE, digest_lines, recorder_digests};
use crate::ctx::WriteCtx;
use crate::error::Result;
use crate::platform::sql;
use crate::typed::BookColumns;

/// `prev_hash` of the first record.
pub const ZERO_HASH: &str = "0000000000000000000000000000000000000000000000000000000000000000";

/// How many records one statement of the seal inserts.
const CHUNK: usize = 50;

/// How many records one portion of the check reads.
const PORTION: i64 = 10_000;

/// The hash of a record.
#[expect(
    clippy::too_many_arguments,
    reason = "the separate inputs of one step; grouping them is a separate refactor"
)]
fn record_hash(
    prev: &str,
    id: i64,
    tx: i64,
    recorder: &str,
    source: &str,
    doc_version: i64,
    digest: &str,
    actor: &str,
    at: &str,
) -> String {
    let fields = json!([id, tx, recorder, source, doc_version, digest, actor, at]);
    let mut h = Sha256::new();
    h.update(prev.as_bytes());
    h.update(b"\n");
    h.update(fields.to_string().as_bytes());
    hex::encode(h.finalize())
}

/// How many recorders one query of the seal reads.
const RECORDERS: usize = 400;

impl WriteCtx<'_> {
    /// Stage 9: appends a record for every (recorder, source) of `recorders` whose rows changed
    /// since its last record (see the module documentation). The rows, last records and versions
    /// are read for one batch of recorders at a time.
    pub(crate) fn seal_journal(&mut self, recorders: &[Id]) -> Result<()> {
        if recorders.is_empty() {
            return Ok(());
        }
        let conn = self.conn();
        // (recorder, source, digest, doc_version)
        let mut pending: Vec<(Id, String, String, i64)> = Vec::new();
        for portion in recorders.chunks(RECORDERS) {
            let ids =
                serde_json::Value::from(portion.iter().map(|r| r.to_string()).collect::<Vec<_>>())
                    .to_string();
            let now = digests_of(conn, &ids)?;
            let mut last: BTreeMap<(Id, String), String> = BTreeMap::new();
            {
                // SQLite returns the other columns of the row with MAX(id)
                let mut stmt = conn.prepare_cached(
                    "SELECT recorder_id, source, rows_digest, MAX(id) FROM led_core_journal
                      WHERE recorder_id IN (SELECT value FROM json_each(?1))
                      GROUP BY recorder_id, source",
                )?;
                let mut rows = stmt.query([&ids])?;
                while let Some(r) = rows.next()? {
                    last.insert((r.get(0)?, r.get(1)?), r.get(2)?);
                }
            }
            let mut versions: BTreeMap<Id, i64> = BTreeMap::new();
            {
                let mut stmt = conn.prepare_cached(
                    "SELECT id, version FROM pri_core_documents WHERE id IN (SELECT value FROM json_each(?1))",
                )?;
                let mut rows = stmt.query([&ids])?;
                while let Some(r) = rows.next()? {
                    versions.insert(r.get(0)?, r.get(1)?);
                }
            }
            for id in portion {
                let mine = |m: &BTreeMap<(Id, String), String>| -> Vec<(String, String)> {
                    m.range((*id, String::new())..)
                        .take_while(|((r, _), _)| r == id)
                        .map(|((_, s), d)| (s.clone(), d.clone()))
                        .collect()
                };
                let now_r: BTreeMap<String, String> = mine(&now).into_iter().collect();
                let last_r: BTreeMap<String, String> = mine(&last).into_iter().collect();
                let sources: BTreeSet<&String> = now_r.keys().chain(last_r.keys()).collect();
                for s in sources {
                    let digest = now_r.get(s).map_or(EMPTY_DIGEST, String::as_str);
                    let sealed = last_r.get(s).map(String::as_str);
                    if sealed == Some(digest) || (sealed.is_none() && digest == EMPTY_DIGEST) {
                        continue;
                    }
                    let version = versions.get(id).copied().unwrap_or(0);
                    pending.push((*id, s.clone(), digest.to_string(), version));
                }
            }
        }
        if pending.is_empty() {
            return Ok(());
        }
        let (mut id, mut prev, tx): (i64, String, i64) = conn
            .prepare_cached(
                "SELECT id, hash, tx + 1 FROM led_core_journal ORDER BY id DESC LIMIT 1",
            )?
            .query_row([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .optional()?
            .unwrap_or_else(|| (0, ZERO_HASH.to_string(), 1));
        let actor = self.actor().user_id.to_string();
        let at = crate::platform::ctx::now_ts();
        // (id, recorder, source, doc_version, rows_digest, prev_hash, hash)
        let mut rows: Vec<(i64, String, String, i64, String, String, String)> = Vec::new();
        for (recorder, source, digest, version) in pending {
            id += 1;
            let recorder = recorder.to_string();
            let hash = record_hash(
                &prev, id, tx, &recorder, &source, version, &digest, &actor, &at,
            );
            rows.push((id, recorder, source, version, digest, prev, hash.clone()));
            prev = hash;
        }
        for chunk in rows.chunks(CHUNK) {
            let mut sql = String::from(
                "INSERT INTO led_core_journal(id, tx, recorder_id, source, doc_version, rows_digest,
                   prev_hash, hash, actor, at) VALUES ",
            );
            let mut params: Vec<Box<dyn rusqlite::ToSql>> = Vec::new();
            for (i, (id, recorder, source, version, digest, prev, hash)) in chunk.iter().enumerate()
            {
                if i > 0 {
                    sql.push(',');
                }
                sql.push_str("(?,?,?,?,?,?,?,?,?,?)");
                params.push(Box::new(*id));
                params.push(Box::new(tx));
                params.push(Box::new(recorder.clone()));
                params.push(Box::new(source.clone()));
                params.push(Box::new(*version));
                params.push(Box::new(digest.clone()));
                params.push(Box::new(prev.clone()));
                params.push(Box::new(hash.clone()));
                params.push(Box::new(actor.clone()));
                params.push(Box::new(at.clone()));
            }
            let refs: Vec<&dyn rusqlite::ToSql> = params.iter().map(|p| p.as_ref()).collect();
            crate::platform::write_guard::platform_write(|| conn.execute(&sql, refs.as_slice()))?;
        }
        Ok(())
    }
}

/// Digests by (recorder, source) for the recorders in the JSON array `ids`.
fn digests_of(conn: &Connection, ids: &str) -> Result<BTreeMap<(Id, String), String>> {
    let mut lines: BTreeMap<(Id, String), Vec<Vec<u8>>> = BTreeMap::new();
    lines_of::<GlEntryRow<'static>>(conn, entries_of_sql(), ids, &mut lines)?;
    lines_of::<RegMovementRow<'static>>(conn, movements_of_sql(), ids, &mut lines)?;
    lines_of::<InfoRecordRow<'static>>(conn, records_of_sql(), ids, &mut lines)?;
    Ok(lines
        .into_iter()
        .map(|(k, l)| (k, digest_lines(l)))
        .collect())
}

/// Canonical lines of the rows of `C` for the recorders of `ids` (`sql` selects the recorder, the
/// source, then the guarded columns).
fn lines_of<C: BookColumns>(
    conn: &Connection,
    sql: &str,
    ids: &str,
    out: &mut BTreeMap<(Id, String), Vec<Vec<u8>>>,
) -> Result<()> {
    let mut stmt = conn.prepare_cached(sql)?;
    let mut rows = stmt.query([ids])?;
    while let Some(r) = rows.next()? {
        out.entry((r.get(0)?, r.get(1)?))
            .or_default()
            .push(stored_line::<C>(r, 2)?);
    }
    Ok(())
}

fn entries_of_sql() -> &'static str {
    static SQL: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    SQL.get_or_init(|| {
        format!(
            "SELECT recorder_id, source, {} FROM {}
              WHERE recorder_id IN {}",
            GlEntryRow::GUARDED_COLUMNS,
            GlEntryRow::TABLE,
            sql::json_list(1),
        )
    })
}

fn movements_of_sql() -> &'static str {
    static SQL: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    SQL.get_or_init(|| {
        format!(
            "SELECT recorder_id, source, {} FROM {}
              WHERE recorder_id IN {}",
            RegMovementRow::GUARDED_COLUMNS,
            RegMovementRow::TABLE,
            sql::json_list(1),
        )
    })
}

fn records_of_sql() -> &'static str {
    static SQL: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    SQL.get_or_init(|| {
        format!(
            "SELECT recorder_id, '{INFO_SOURCE}', {} FROM {}
              WHERE recorder_id IN {}",
            InfoRecordRow::GUARDED_COLUMNS,
            InfoRecordRow::TABLE,
            sql::json_list(1),
        )
    })
}

/// What [`verify_journal`] found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JournalProblem {
    /// Record `id` does not recompute (it was changed) or does not link to the previous one (a
    /// record was removed or inserted); `reason` is `hash` or `link`.
    Chain { id: i64, reason: &'static str },
    /// The rows of (recorder, source) differ from the digest the journal sealed last
    /// (`sealed: None` if the journal has no record of existing rows).
    Rows {
        recorder: Id,
        source: String,
        sealed: Option<String>,
        now: String,
    },
}

/// The result of [`verify_journal`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct JournalCheck {
    /// How many records the journal has.
    pub records: i64,
    /// The hash of the last record.
    pub head: Option<String>,
    pub problems: Vec<JournalProblem>,
}

/// Recomputes the chain of the journal and compares the rows of the recorders `recorders`
/// selects (by id) with the digests the journal sealed last.
pub fn verify_journal(conn: &Connection, recorders: &dyn Fn(&Id) -> bool) -> Result<JournalCheck> {
    let mut out = JournalCheck::default();
    let mut last: BTreeMap<(String, String), String> = BTreeMap::new();
    let mut prev = ZERO_HASH.to_string();
    let mut from = 0i64;
    let mut chain_ok = true;
    loop {
        let mut stmt = conn.prepare_cached(
            "SELECT id, tx, recorder_id, source, doc_version, rows_digest, prev_hash, hash, actor, at
               FROM led_core_journal WHERE id > ?1 ORDER BY id LIMIT ?2",
        )?;
        let mut rows = stmt.query(rusqlite::params![from, PORTION])?;
        let mut n = 0;
        while let Some(r) = rows.next()? {
            n += 1;
            let id: i64 = r.get(0)?;
            let recorder: String = r.get(2)?;
            let source: String = r.get(3)?;
            let digest: String = r.get(5)?;
            let stored_prev: String = r.get(6)?;
            let hash: String = r.get(7)?;
            from = id;
            out.records += 1;
            if chain_ok {
                if stored_prev != prev {
                    out.problems
                        .push(JournalProblem::Chain { id, reason: "link" });
                    chain_ok = false;
                } else if record_hash(
                    &stored_prev,
                    id,
                    r.get(1)?,
                    &recorder,
                    &source,
                    r.get(4)?,
                    &digest,
                    &r.get::<_, String>(8)?,
                    &r.get::<_, String>(9)?,
                ) != hash
                {
                    out.problems
                        .push(JournalProblem::Chain { id, reason: "hash" });
                    chain_ok = false;
                }
            }
            prev = hash.clone();
            out.head = Some(hash);
            last.insert((recorder, source), digest);
        }
        if n < PORTION {
            break;
        }
    }
    // The recorders that have rows now, plus those in the journal.
    let mut ids: BTreeSet<String> = last.keys().map(|(r, _)| r.clone()).collect();
    for sql in [
        "SELECT DISTINCT recorder_id FROM led_core_gl_entries",
        "SELECT DISTINCT recorder_id FROM led_core_reg_movements",
    ] {
        let mut stmt = conn.prepare_cached(sql)?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        for r in rows {
            ids.insert(r?);
        }
    }
    for text in ids {
        let Ok(id) = Id::parse(&text) else {
            continue;
        };
        if !recorders(&id) {
            continue;
        }
        // A row without a canonical line (a value of a storage class or form that its column does
        // not have, written around the write API) is a change of the rows, not an error of the
        // check, so the journal reports it.
        let now = match recorder_digests(conn, &id) {
            Ok(now) => now,
            Err(e) => {
                out.problems.push(JournalProblem::Rows {
                    recorder: id,
                    source: String::new(),
                    sealed: None,
                    now: format!("рядок не канонізується: {e}"),
                });
                continue;
            }
        };
        let sealed: BTreeMap<&String, &String> = last
            .range((text.clone(), String::new())..)
            .take_while(|((r, _), _)| *r == text)
            .map(|((_, s), d)| (s, d))
            .collect();
        let sources: BTreeSet<&String> = now.keys().chain(sealed.keys().copied()).collect();
        for s in sources {
            let digest = now.get(s).map_or(EMPTY_DIGEST, String::as_str);
            let stored = sealed.get(s).map(|d| d.as_str());
            if stored == Some(digest) || (stored.is_none() && digest == EMPTY_DIGEST) {
                continue;
            }
            out.problems.push(JournalProblem::Rows {
                recorder: id,
                source: s.clone(),
                sealed: stored.map(str::to_string),
                now: digest.to_string(),
            });
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hash_covers_every_field_and_the_previous_hash() {
        let h = |prev: &str, version: i64| {
            record_hash(prev, 1, 1, "r", "primary", version, EMPTY_DIGEST, "u", "t")
        };
        assert_eq!(h(ZERO_HASH, 1).len(), 64);
        assert_eq!(h(ZERO_HASH, 1), h(ZERO_HASH, 1));
        assert_ne!(h(ZERO_HASH, 1), h(ZERO_HASH, 2));
        assert_ne!(h(ZERO_HASH, 1), h(&h(ZERO_HASH, 1), 1));
    }
}
