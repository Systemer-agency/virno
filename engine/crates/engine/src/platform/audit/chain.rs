//! The SHA-256 chain of operations.
//!
//! When operation `k` is sealed:
//!
//! ```text
//! entries = sha256( for r in audit_log WHERE op_id = k ORDER BY id:
//!                      json([r.id, r.at, r.action, r.entity, r.entity_id, r.details, r.user_id,
//!                            r.org_id, r.object_type, r.label, r.version]) + "\n"
//!                   ++ for v in doc_versions WHERE op_id = k ORDER BY doc_id, version:
//!                      json(["doc", v.doc_id, v.version, sha256(v.body), v.action, v.changed_at,
//!                            v.user_id, v.restored_from, v.status, v.same_as, v.deletion_mark,
//!                            v.author]) + "\n"
//!                   ++ the same for catalog_versions with "catalog" (null — a column it has not) )
//! hash    = sha256( prev_hash + "\n" + json([id, at, user_id, user_name, session_id, client,
//!                   method, kind, title, org_id, params, objects, actor_kind,
//!                   request_id]) + "\n" + entries )
//! ```
//!
//! The `on_date` column of an entry (the date in the books that it concerns) is not in `entries`:
//! it is a function of `details` ([`super::on_date_of`]), which is. [`verify`] compares it with
//! that function for every entry it hashes, so a changed `on_date` breaks the check just as a
//! changed `details` does, and a second copy of one fact is not hashed.
//!
//! `prev_hash` is the hash of the previous operation (64 zeros for the first). `entries` is kept in
//! `pri_core_audit_operations.entries_hash`, so a check can tell a changed object record from a
//! changed operation row. The chain has no secret: it **detects** edits of the file by another
//! program but does not protect against somebody who recomputes every hash.

use kernel::Id;
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::error::Result;

/// `prev_hash` of the first operation.
pub const ZERO_HASH: &str = "0000000000000000000000000000000000000000000000000000000000000000";

fn sha256_hex(data: &[u8]) -> String {
    hex::encode(Sha256::digest(data))
}

/// The id of the first entry of operation `op` whose `on_date` column differs from the date its
/// `details` give ([`super::on_date_of`]), or `None` if every entry agrees.
fn on_date_mismatch(conn: &Connection, op: i64) -> Result<Option<i64>> {
    let mut stmt = conn.prepare_cached(
        "SELECT id, details, on_date FROM pri_core_audit_entries WHERE op_id = ?1 ORDER BY id",
    )?;
    let mut rows = stmt.query([op])?;
    while let Some(r) = rows.next()? {
        let details: String = r.get(1)?;
        let stored: Option<String> = r.get(2)?;
        // The digest of the entries, checked earlier, covers the details, so they are the writer's
        // JSON.
        let parsed: Value = serde_json::from_str(&details).map_err(|e| {
            crate::error::Error::internal(format!(
                "деталі запису журналу змін операції № {op} не є JSON: {e}"
            ))
        })?;
        if stored.as_deref() != super::on_date_of(&parsed) {
            return Ok(Some(r.get(0)?));
        }
    }
    Ok(None)
}

/// The digest of the object records and versions of operation `op`.
pub fn entries_digest(conn: &Connection, op: i64) -> Result<String> {
    let mut h = Sha256::new();
    {
        let mut stmt = conn.prepare_cached(
            "SELECT id, at, action, entity, entity_id, details, user_id, org_id, object_type,
                    label, version
             FROM pri_core_audit_entries WHERE op_id = ?1 ORDER BY id",
        )?;
        let mut rows = stmt.query([op])?;
        while let Some(r) = rows.next()? {
            let line = json!([
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, Option<String>>(6)?,
                r.get::<_, Option<String>>(7)?,
                r.get::<_, String>(8)?,
                r.get::<_, String>(9)?,
                r.get::<_, Option<i64>>(10)?,
            ]);
            h.update(line.to_string().as_bytes());
            h.update(b"\n");
        }
    }
    // Includes every column of a version: who, when, the status, the deletion mark, what it
    // restores and the module that wrote it are as much a part of the history as the body.
    for (kind, sql) in [
        (
            "doc",
            "SELECT doc_id, version, body, action, changed_at, user_id, restored_from, status,
                    same_as, deletion_mark, author
             FROM pri_core_document_versions WHERE op_id = ?1 ORDER BY doc_id, version",
        ),
        (
            "catalog",
            "SELECT item_id, version, body, action, changed_at, user_id, restored_from, NULL,
                    NULL, NULL, NULL
             FROM pri_core_catalog_versions WHERE op_id = ?1 ORDER BY item_id, version",
        ),
    ] {
        let mut stmt = conn.prepare(sql)?;
        let mut rows = stmt.query([op])?;
        while let Some(r) = rows.next()? {
            let body: String = r.get(2)?;
            let line = json!([
                kind,
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?,
                sha256_hex(body.as_bytes()),
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, Option<String>>(5)?,
                r.get::<_, Option<i64>>(6)?,
                r.get::<_, Option<String>>(7)?,
                r.get::<_, Option<i64>>(8)?,
                r.get::<_, Option<i64>>(9)?,
                r.get::<_, Option<i64>>(10)?,
            ]);
            h.update(line.to_string().as_bytes());
            h.update(b"\n");
        }
    }
    Ok(hex::encode(h.finalize()))
}

/// The fields of an operation that the hash covers.
struct OpRow {
    id: i64,
    at: String,
    user_id: String,
    user_name: String,
    session_id: Option<String>,
    client: String,
    method: String,
    kind: String,
    title: String,
    org_id: Option<String>,
    params: String,
    objects: i64,
    actor_kind: String,
    request_id: Option<String>,
    prev_hash: Option<String>,
    hash: Option<String>,
    entries_hash: Option<String>,
}

const OP_COLS: &str = "id, at, user_id, user_name, session_id, client, method, kind, title, org_id,
                       params, objects, prev_hash, hash, entries_hash, actor_kind, request_id";

fn op_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<OpRow> {
    Ok(OpRow {
        id: r.get(0)?,
        at: r.get(1)?,
        user_id: r.get(2)?,
        user_name: r.get(3)?,
        session_id: r.get(4)?,
        client: r.get(5)?,
        method: r.get(6)?,
        kind: r.get(7)?,
        title: r.get(8)?,
        org_id: r.get(9)?,
        params: r.get(10)?,
        objects: r.get(11)?,
        prev_hash: r.get(12)?,
        hash: r.get(13)?,
        entries_hash: r.get(14)?,
        actor_kind: r.get(15)?,
        request_id: r.get(16)?,
    })
}

fn op_hash(prev: &str, op: &OpRow, entries: &str) -> String {
    let fields = json!([
        op.id,
        op.at,
        op.user_id,
        op.user_name,
        op.session_id,
        op.client,
        op.method,
        op.kind,
        op.title,
        op.org_id,
        op.params,
        op.objects,
        op.actor_kind,
        op.request_id
    ]);
    sha256_hex(format!("{prev}\n{fields}\n{entries}").as_bytes())
}

/// Seals operation `id`: fills in the object count, the title, the organization, the digest of its
/// records and the hash (the only update that the trigger `pri_core_audit_operations__trg_seal`
/// allows).
pub fn seal(conn: &Connection, id: i64, objects: i64, title: &str, org: Option<&Id>) -> Result<()> {
    let mut op = conn
        .prepare_cached(&format!(
            "SELECT {OP_COLS} FROM pri_core_audit_operations WHERE id = ?1"
        ))?
        .query_row([id], op_row)?;
    op.objects = objects;
    op.title = title.to_string();
    if let Some(org) = org {
        op.org_id = Some(org.to_string());
    }
    let entries = entries_digest(conn, id)?;
    let prev = op
        .prev_hash
        .clone()
        .unwrap_or_else(|| ZERO_HASH.to_string());
    let hash = op_hash(&prev, &op, &entries);
    crate::platform::write_guard::platform_write(|| {
        conn.execute(
        "UPDATE pri_core_audit_operations SET objects = ?2, title = ?3, org_id = ?4, entries_hash = ?5, hash = ?6
         WHERE id = ?1",
        params![id, op.objects, op.title, op.org_id, entries, hash],
    )
    })?;
    Ok(())
}

/// Why the chain is broken ([`Broken::reason`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, crate::CodeEnum)]
pub enum BreakReason {
    /// The operation row changed.
    #[value(code = "hash")]
    Hash,
    /// The chain is torn: the previous operation changed or was removed.
    #[value(code = "link")]
    Link,
    /// Object records or versions of the operation changed.
    #[value(code = "entries")]
    Entries,
    /// The operation has no hash.
    #[value(code = "unsealed")]
    Unsealed,
}

/// Where the chain is broken.
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "AuditChainBroken")]
pub struct Broken {
    pub id: i64,
    pub at: String,
    /// `hash`: the operation row changed; `link`: the chain is broken; `entries`: object records or
    /// versions changed; `unsealed`: the operation has no hash.
    #[schemars(extend("enum" = <BreakReason as crate::codes::CodeEnum>::CODES))]
    pub reason: String,
    /// Ukrainian explanation.
    pub message: String,
}

/// The result of checking a portion of the chain.
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "AuditChainCheck")]
pub struct Verify {
    pub ok: bool,
    pub checked: i64,
    /// The first id of the next portion, or `None` if the check reached the head.
    pub next_from_id: Option<i64>,
    pub head_id: Option<i64>,
    pub head_hash: Option<String>,
    pub broken: Option<Broken>,
}

/// Re-checks the operations from `from_id` (the first one when `None`), at most `limit`.
pub fn verify(conn: &Connection, from_id: Option<i64>, limit: i64) -> Result<Verify> {
    let head: Option<(i64, Option<String>)> = conn
        .prepare_cached("SELECT id, hash FROM pri_core_audit_operations ORDER BY id DESC LIMIT 1")?
        .query_row([], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()?;
    // saturate: with no start, the chain is checked from its first operation
    let from = from_id.unwrap_or(0);
    // The hash the first operation of the portion must link to.
    let mut prev: String = conn
        .query_row(
            "SELECT hash FROM pri_core_audit_operations WHERE id < ?1 ORDER BY id DESC LIMIT 1",
            [from],
            |r| r.get::<_, Option<String>>(0),
        )
        .optional()?
        .flatten()
        .unwrap_or_else(|| ZERO_HASH.to_string());
    let mut stmt = conn.prepare_cached(&format!(
        "SELECT {OP_COLS} FROM pri_core_audit_operations WHERE id >= ?1 ORDER BY id LIMIT ?2"
    ))?;
    let ops: Vec<OpRow> = stmt
        .query_map(params![from, limit + 1], op_row)?
        .collect::<rusqlite::Result<_>>()?;
    let mut checked = 0;
    let mut next_from_id = None;
    let mut broken = None;
    for (i, op) in (0_i64..).zip(ops.iter()) {
        if i == limit {
            next_from_id = Some(op.id);
            break;
        }
        checked += 1;
        let fail = |reason: BreakReason, message: String| Broken {
            id: op.id,
            at: op.at.clone(),
            reason: reason.code().into(),
            message,
        };
        let Some(hash) = op.hash.clone() else {
            broken = Some(fail(
                BreakReason::Unsealed,
                format!("Операцію № {} не завершено (немає хешу)", op.id),
            ));
            break;
        };
        let stored_prev = op
            .prev_hash
            .clone()
            .unwrap_or_else(|| ZERO_HASH.to_string());
        if stored_prev != prev {
            broken = Some(fail(
                BreakReason::Link,
                format!(
                    "Розірвано ланцюжок перед операцією № {}: попередню операцію змінено або видалено",
                    op.id
                ),
            ));
            break;
        }
        let entries = entries_digest(conn, op.id)?;
        if op.entries_hash.as_deref() != Some(entries.as_str()) {
            broken = Some(fail(
                BreakReason::Entries,
                format!("Змінено записи об'єктів або версії операції № {}", op.id),
            ));
            break;
        }
        if let Some(entry) = on_date_mismatch(conn, op.id)? {
            broken = Some(fail(
                BreakReason::Entries,
                format!(
                    "Змінено дату обліку запису № {entry} операції № {}: вона не відповідає деталям запису",
                    op.id
                ),
            ));
            break;
        }
        if op_hash(&stored_prev, op, &entries) != hash {
            broken = Some(fail(
                BreakReason::Hash,
                format!("Змінено запис операції № {}", op.id),
            ));
            break;
        }
        prev = hash;
    }
    Ok(Verify {
        ok: broken.is_none(),
        checked,
        next_from_id: if broken.is_some() { None } else { next_from_id },
        head_id: head.as_ref().map(|h| h.0),
        head_hash: head.and_then(|h| h.1),
        broken,
    })
}

/// `{id, hash}` of the last operation (the head of the chain), for the first operation of a rebuilt
/// database (reset, restore).
pub fn head(conn: &Connection) -> Result<Value> {
    let head: Option<(i64, Option<String>)> = conn
        .prepare_cached("SELECT id, hash FROM pri_core_audit_operations ORDER BY id DESC LIMIT 1")?
        .query_row([], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()?;
    Ok(match head {
        Some((id, hash)) => json!({"id": id, "hash": hash}),
        None => Value::Null,
    })
}
