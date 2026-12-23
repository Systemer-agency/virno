//! The journal of migrations: one record per successful import, even if nothing changed. Files are
//! recorded by name, size and SHA-256, never by their contents. The table is append-only, which the
//! triggers of the module's base schema guard ([`crate::schema`]).

use chrono::NaiveDate;
use engine::prelude::*;
use rusqlite::{OptionalExtension, params};
use serde::Serialize;

use crate::request::Request;

/// A document of a migration as recorded in the journal.
#[derive(Debug, Clone, Serialize, serde::Deserialize, PartialEq)]
pub struct BatchDocument {
    #[serde(rename = "type")]
    pub doc_type: String,
    pub id: Id,
    #[serde(default)]
    pub number: String,
    pub version: i64,
}

/// A file of an import in the journal (`files_json`).
#[derive(Serialize)]
struct FileEntry<'a> {
    name: &'a str,
    size: usize,
    sha256: String,
}

/// The options of an import in the journal (`options_json`).
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct OptionsEntry {
    update: &'static str,
    create_missing: bool,
    replace_balances: bool,
}

/// Writes the record of a successful import.
pub fn record(
    ctx: &mut WriteCtx<'_>,
    id: &Id,
    req: &Request,
    summary: &Value,
    documents: &[BatchDocument],
    hash: &str,
) -> Result<()> {
    let files: Vec<FileEntry> = req
        .files
        .iter()
        .map(|f| FileEntry {
            name: &f.name,
            size: f.bytes.len(),
            sha256: f.sha256(),
        })
        .collect();
    let options = OptionsEntry {
        update: req.options.update.code(),
        create_missing: req.options.create_missing,
        replace_balances: req.options.replace_balances,
    };
    let at = ctx.app().now().format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string();
    let actor = ctx.actor().clone();
    let from = match req.date {
        Some(d) => ChangeFrom::Date(d),
        None => ChangeFrom::Start,
    };
    let files = serde_json::to_string(&files).map_err(Error::internal)?;
    let options = serde_json::to_string(&options).map_err(Error::internal)?;
    let documents = serde_json::to_string(documents).map_err(Error::internal)?;
    ctx.write_own(crate::schema::BATCHES, Some(&req.org), from, |own| {
        own.execute(
            "INSERT INTO pri_migration_batches (id, org, at, user_id, user_name, date, files_json, options_json,
                 summary_json, documents_json, hash)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![
                id,
                req.org,
                at,
                actor.user_id,
                actor.user_name,
                req.date.map(|d| d.to_string()),
                files,
                options,
                summary.to_string(),
                documents,
                hash,
            ],
        )
    })?;
    Ok(())
}

/// The author of a migration.
#[derive(Debug, Clone, Serialize, schemars::JsonSchema)]
#[schemars(rename = "MigrationBatchUser")]
pub struct BatchUser {
    pub id: Option<String>,
    pub name: String,
}

/// A record of the journal for `migration.batch.list`.
#[derive(Debug, Clone, Serialize, schemars::JsonSchema)]
#[schemars(rename = "MigrationBatch")]
pub struct Batch {
    pub id: String,
    pub at: String,
    pub user: BatchUser,
    pub date: Option<String>,
    /// The files of the migration as recorded (names, kinds of their sheets).
    pub files: Value,
    /// The `summary` of the migration report (`MigrationSummary`).
    #[schemars(with = "crate::report::Summary")]
    pub summary: Value,
    /// The documents the migration wrote: `[{type, id, version}]`.
    pub documents: Value,
}

/// The columns of a record of the journal, in the order [`batch_of`] reads them.
const BATCH_COLUMNS: &str =
    "id, at, user_id, user_name, date, files_json, summary_json, documents_json";

/// A journal record from a row of [`BATCH_COLUMNS`]. The journal writes the JSON columns itself, so
/// one that does not parse is an error of the record, not a blank part of it.
fn batch_of(r: &rusqlite::Row<'_>) -> rusqlite::Result<Batch> {
    let parse = |i: usize, s: String| {
        serde_json::from_str::<Value>(&s).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(i, rusqlite::types::Type::Text, Box::new(e))
        })
    };
    Ok(Batch {
        id: r.get(0)?,
        at: r.get(1)?,
        user: BatchUser {
            id: r.get(2)?,
            name: r.get(3)?,
        },
        date: r.get(4)?,
        files: parse(5, r.get(5)?)?,
        summary: parse(6, r.get(6)?)?,
        documents: parse(7, r.get(7)?)?,
    })
}

/// The journal of an organization, newest first.
pub fn list(ctx: &dyn engine::BoundedReads, org: &Id) -> Result<Vec<Batch>> {
    // The module's own table, by organization.
    let mut stmt = ctx.own_tables().prepare_cached(&format!(
        "SELECT {BATCH_COLUMNS} FROM pri_migration_batches WHERE org = ?1
         ORDER BY at DESC, rowid DESC"
    ))?;
    let rows = stmt.query_map(params![org], batch_of)?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row?);
    }
    Ok(out)
}

/// The record of the journal `id` (the answer of `migration.import`, read after the commit).
pub fn get(ctx: &dyn engine::BoundedReads, id: &Id) -> Result<Batch> {
    // The module's own table, by its key.
    ctx.own_tables()
        .prepare_cached(&format!(
            "SELECT {BATCH_COLUMNS} FROM pri_migration_batches WHERE id = ?1"
        ))?
        .query_row(params![id], batch_of)
        .optional()?
        .ok_or_else(|| {
            Error::not_found(
                "migration_batch",
                id,
                "Запис журналу перенесень не знайдено",
            )
        })
}

/// The documents on a date from earlier migrations of an organization, the newest record of each
/// type first: (type, id, recorded version).
pub fn documents_on(ctx: &ReadCtx<'_>, org: &Id, date: NaiveDate) -> Result<Vec<BatchDocument>> {
    let mut stmt = ctx.own_tables().prepare_cached(
        "SELECT documents_json FROM pri_migration_batches WHERE org = ?1 AND date = ?2
         ORDER BY at DESC, rowid DESC",
    )?;
    let rows = stmt.query_map(params![org, date.to_string()], |r| r.get::<_, String>(0))?;
    let mut out: Vec<BatchDocument> = Vec::new();
    for row in rows {
        let docs: Vec<BatchDocument> = serde_json::from_str(&row?).map_err(|e| {
            Error::internal(format!(
                "Журнал перенесення: документи запису не читаються: {e}"
            ))
        })?;
        for d in docs {
            if !out.iter().any(|o| o.id == d.id) {
                out.push(d);
            }
        }
    }
    Ok(out)
}
