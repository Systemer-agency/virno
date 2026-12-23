//! Applies the sets of the packs to a database: the writer of `pri_core_reference_sets` and
//! `pri_core_reference_rows`.
//!
//! A set newer than the database ([`pending`]) is applied under the writer of the database, in its
//! transaction:
//! * **a catalog** is merged by the code: a missing card is created by «Система»; a card of
//!   «Система» gets the name and the fields of the set; a card the accountant created with that
//!   code is left as it is («залишено картку бухгалтера»); a code that left the set is not removed
//!   (a warning: the program does not invent dates);
//! * **a table** has its rows replaced all together (a set is cumulative, so the closed rows stay
//!   with their dates);
//! * the set's row in `pri_core_reference_sets` and the database change `Reference` are written
//!   (the verdicts that read a set are judged again by the marks, with no rebuild of the derived
//!   data);
//! * **one** journal entry covers the whole application ([`ACTION`]).
//!
//! The version of a set never goes down: an older pack does not touch a database with a newer set.

use std::collections::{BTreeMap, BTreeSet};

use rusqlite::{Connection, params};
use serde::Serialize;

use super::{Candidate, CatalogRow, ReferenceSetDef, SetRow, SetTarget};
use crate::catalog::CatalogItem;
use crate::ctx::WriteCtx;
use crate::error::{Error, Result};
use crate::fields::Row;
use crate::platform::ledger::writer::{ChangeFrom, InputClass, Scope};
use crate::platform::reference::manifest::CalVer;

/// The journal action for applying sets.
pub const ACTION: &str = "REFERENCE_DATA_APPLY";
/// The journal entity for applying sets.
pub const ENTITY: crate::audit::AuditEntity = crate::audit::AuditEntity::Reference;

/// How many codes of a set the journal and the report name.
const NAMED: usize = 50;

/// What became of a set in an application.
#[derive(
    Debug, Clone, Default, PartialEq, Eq, Serialize, serde::Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub struct SetReport {
    pub code: String,
    pub label: String,
    /// The previous version in the database (`None` if the set was not there).
    pub from: Option<String>,
    pub to: String,
    pub added: u64,
    pub changed: u64,
    /// The rows (cards) that got a date «діє до».
    pub closed: u64,
    /// The accountant's cards that have a code from the set and are left as they are.
    pub kept: u64,
    /// The first codes added or changed.
    pub codes: Vec<String>,
    /// More codes changed than [`SetReport::codes`] names.
    pub truncated: bool,
    pub warnings: Vec<String>,
}

/// What an application did.
#[derive(
    Debug, Clone, Default, PartialEq, Eq, Serialize, serde::Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub struct ApplyReport {
    pub sets: Vec<SetReport>,
}

impl ApplyReport {
    /// The label of the journal entry: «Оновлено довідкові дані: КВЕД +12, змінено 3, закрито 2;
    /// ДПІ змінено 1».
    pub fn label(&self) -> String {
        let parts: Vec<String> = self
            .sets
            .iter()
            .map(|s| {
                let mut p = Vec::new();
                if s.added > 0 {
                    p.push(format!("+{}", s.added));
                }
                if s.changed > 0 {
                    p.push(format!("змінено {}", s.changed));
                }
                if s.closed > 0 {
                    p.push(format!("закрито {}", s.closed));
                }
                if p.is_empty() {
                    p.push("без змін".to_string());
                }
                format!("{} {}", s.label, p.join(", "))
            })
            .collect();
        format!("Оновлено довідкові дані: {}", parts.join("; "))
    }
}

/// A set as applied to a database.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BaseSet {
    pub version: String,
    pub schema: i64,
    pub pack: String,
    pub pack_version: String,
    pub checked_through: String,
    pub signed_by: String,
    pub rows: i64,
    pub applied_at: String,
}

/// [`base_sets`] of a read of a use case.
pub fn base_sets_of<C: crate::platform::document::posting::reads::BoundedReads + ?Sized>(
    reads: &C,
) -> Result<BTreeMap<String, BaseSet>> {
    base_sets(crate::platform::document::posting::reads::reads_of(reads).conn())
}

/// The sets applied to the database of `conn`, by code; empty if the database has no table yet.
pub fn base_sets(conn: &Connection) -> Result<BTreeMap<String, BaseSet>> {
    if !store::table_exists(conn, crate::platform::storage::tables::REFERENCE_SETS)? {
        return Ok(BTreeMap::new());
    }
    let mut stmt = conn.prepare_cached(
        "SELECT code, version, schema, pack, pack_version, checked_through, signed_by, rows,
                applied_at
         FROM pri_core_reference_sets ORDER BY code",
    )?;
    let rows = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                BaseSet {
                    version: r.get(1)?,
                    schema: r.get(2)?,
                    pack: r.get(3)?,
                    pack_version: r.get(4)?,
                    checked_through: r.get(5)?,
                    signed_by: r.get(6)?,
                    rows: r.get(7)?,
                    applied_at: r.get(8)?,
                },
            ))
        })?
        .collect::<rusqlite::Result<BTreeMap<_, _>>>()?;
    Ok(rows)
}

/// Whether the candidate is newer than the set in the database.
fn newer(candidate: &Candidate, base: Option<&BaseSet>) -> bool {
    newer_than(candidate, base.map(|b| b.version.as_str()))
}

/// [`newer`], given the version of the set in the database (`None`: the database has no such set).
fn newer_than(candidate: &Candidate, base: Option<&str>) -> bool {
    match base {
        None => true,
        Some(version) => CalVer::parse(version).is_none_or(|v| candidate.version > v),
    }
}

/// The codes of the sets in the store of `app` that are newer than the database of `conn` and may
/// be applied. A set that its module rejected is not pending: it would be rejected at every
/// opening.
pub fn pending(app: &crate::app::App, conn: &Connection) -> Result<Vec<&'static str>> {
    if app.reference_state().candidates.is_empty() {
        return Ok(Vec::new());
    }
    let versions: BTreeMap<String, String> = base_sets(conn)?
        .into_iter()
        .map(|(code, set)| (code, set.version))
        .collect();
    Ok(pending_of(app, &versions))
}

/// [`pending`], given the versions of the database's sets (`code` → `version`), which the opening
/// of a current database reads together with its revision in one statement
/// ([`crate::platform::base_meta::revision_release_and_sets`]).
pub fn pending_of(app: &crate::app::App, versions: &BTreeMap<String, String>) -> Vec<&'static str> {
    app.reference_state()
        .candidates
        .iter()
        .filter(|(code, c)| {
            c.admitted.is_ok() && newer_than(c, versions.get(**code).map(String::as_str))
        })
        .map(|(code, _)| *code)
        .collect()
}

/// What an application does to a set: the counts and, to write, the cards and the rows.
struct SetPlan {
    report: SetReport,
    /// The cards to make (a catalog).
    inserts: Vec<CatalogItem>,
    /// The cards of «Система» to refresh: the card, the new name and data (a catalog).
    refreshes: Vec<(CatalogItem, String, Row)>,
}

/// What applying the pending sets would do, read only (`referenceData.diff`): only the sets `only`
/// among them, with every code named up to `limit`.
pub fn plan<C: crate::platform::document::posting::reads::BoundedReads + ?Sized>(
    reads: &C,
    only: Option<&[String]>,
    limit: usize,
) -> Result<ApplyReport> {
    let ctx = crate::platform::document::posting::reads::reads_of(reads);
    let state = ctx.app().reference_state();
    let base = base_sets(ctx.conn())?;
    let mut report = ApplyReport::default();
    for (code, candidate) in &state.candidates {
        if let Some(p) = plan_set(ctx, &base, code, candidate, only, limit)? {
            report.sets.push(p.report);
        }
    }
    Ok(report)
}

/// The plan for one pending set (`None` if it is not pending, was rejected or was not asked for).
fn plan_set(
    ctx: &crate::ctx::ReadCtx<'_>,
    base: &BTreeMap<String, BaseSet>,
    code: &str,
    candidate: &Candidate,
    only: Option<&[String]>,
    limit: usize,
) -> Result<Option<SetPlan>> {
    if only.is_some_and(|o| !o.iter().any(|c| c == code)) {
        return Ok(None);
    }
    let Ok(cards) = &candidate.admitted else {
        return Ok(None);
    };
    let have = base.get(code);
    if !newer(candidate, have) {
        return Ok(None);
    }
    let def = ctx
        .app()
        .reference_set(code)
        .ok_or_else(|| Error::internal(format!("набір «{code}» не оголошено")))?;
    let mut plan = SetPlan {
        report: SetReport {
            code: code.to_string(),
            label: def.label.to_string(),
            from: have.map(|b| b.version.clone()),
            to: candidate.entry.version.clone(),
            ..SetReport::default()
        },
        inserts: Vec::new(),
        refreshes: Vec::new(),
    };
    match def.target {
        SetTarget::Catalog { catalog, .. } => plan_catalog(ctx, catalog, cards, &mut plan, limit)?,
        SetTarget::Table => plan_rows(ctx.conn(), def, candidate, &mut plan.report, limit)?,
    }
    Ok(Some(plan))
}

/// Applies the pending sets from the application's store (`only`: just those), with one journal
/// entry; does nothing if none is pending.
pub(crate) fn apply_pending(
    ctx: &mut WriteCtx<'_>,
    only: Option<&[String]>,
) -> Result<ApplyReport> {
    let app = ctx.app();
    let state = app.reference_state();
    let base = base_sets(ctx.conn())?;
    let mut report = ApplyReport::default();
    let mut details = Vec::new();
    for (code, candidate) in &state.candidates {
        let Some(plan) = plan_set(&ctx.read(), &base, code, candidate, only, NAMED)? else {
            continue;
        };
        let def = app
            .reference_set(code)
            .ok_or_else(|| Error::internal(format!("набір «{code}» не оголошено")))?;
        for item in &plan.inserts {
            ctx.insert_catalog_row(item)?;
        }
        for (card, name, data) in &plan.refreshes {
            ctx.refresh_classifier_row(card, name, data)?;
        }
        if def.target_is_table() {
            replace_rows(ctx, def, candidate)?;
        }
        record_set(ctx, def, candidate)?;
        let set = plan.report;
        details.push(serde_json::json!({
            "set": code,
            "from": set.from,
            "to": set.to,
            "added": set.added,
            "changed": set.changed,
            "closed": set.closed,
            "kept": set.kept,
            "codes": set.codes,
            "warnings": set.warnings,
        }));
        report.sets.push(set);
    }
    if report.sets.is_empty() {
        return Ok(report);
    }
    ctx.tx_changes_mut()
        .note(Scope::Global, InputClass::Reference, ChangeFrom::Start);
    let packs: BTreeSet<(String, String, String, String)> = state
        .candidates
        .values()
        .filter(|c| {
            report
                .sets
                .iter()
                .any(|s| s.to == c.entry.version && s.code == c.entry.code)
        })
        .map(|c| {
            (
                c.pack.manifest.pack.clone(),
                c.pack.manifest.version.clone(),
                c.pack.manifest.checked_through.to_string(),
                // saturate: an unsigned pack has no key
                c.pack.signed_by.clone().unwrap_or_default(),
            )
        })
        .collect();
    ctx.audit_entry(crate::audit::AuditEntry {
        action: ACTION,
        entity: ENTITY.into(),
        entity_id: String::new(),
        object_type: String::new(),
        label: report.label(),
        org: None,
        version: None,
        details: serde_json::json!({
            "packs": packs.iter().map(|(pack, version, checked, signed)| serde_json::json!({
                "pack": pack,
                "version": version,
                "checkedThrough": checked,
                // An unsigned pack has no key.
                "signedBy": (!signed.is_empty()).then_some(signed),
            })).collect::<Vec<_>>(),
            "sets": details,
        }),
    })?;
    Ok(report)
}

/// A card's data after the merge: the fields the set fills come from the row (a set field missing
/// from the row is dropped), and the other fields stay.
fn merged(existing: &Row, row: &Row, owned: &BTreeSet<&str>) -> Row {
    let mut out = existing.clone();
    for k in owned {
        if !row.contains_key(*k) {
            out.remove(*k);
        }
    }
    for (k, v) in row {
        out.insert(k.clone(), v.clone());
    }
    out
}

/// Plans the merge of the cards `cards` of a set into the catalog `catalog`.
fn plan_catalog(
    ctx: &crate::ctx::ReadCtx<'_>,
    catalog: &str,
    cards: &[CatalogRow],
    plan: &mut SetPlan,
    limit: usize,
) -> Result<()> {
    let system = crate::users::SYSTEM_USER;
    let existing = ctx.classifier_cards(catalog)?;
    let mut by_code: BTreeMap<&str, &CatalogItem> = BTreeMap::new();
    for card in &existing {
        // The program's card takes precedence; an accountant's card with the same code is kept.
        let mine = card.created_by == Some(system);
        match by_code.get(card.code.as_str()) {
            Some(have) if have.created_by == Some(system) || !mine => {}
            Some(_) | None => {
                by_code.insert(card.code.as_str(), card);
            }
        }
    }
    let owned: BTreeSet<&str> = cards
        .iter()
        .flat_map(|c| c.data.keys().map(String::as_str))
        .collect();
    let codes: BTreeSet<&str> = cards.iter().map(|c| c.code.as_str()).collect();
    let set = &mut plan.report;
    for row in cards {
        match by_code.get(row.code.as_str()) {
            None => {
                plan.inserts.push(CatalogItem {
                    code: row.code.clone(),
                    data: row.data.clone(),
                    created_by: Some(system),
                    updated_by: Some(system),
                    ..CatalogItem::new(catalog, &row.name)
                });
                set.added += 1;
                name_code(set, &row.code, limit);
            }
            Some(card) if card.created_by != Some(system) => {
                set.kept += 1;
                set.warnings
                    .push(format!("код {}: залишено картку бухгалтера", row.code));
            }
            Some(card) => {
                let data = merged(&card.data, &row.data, &owned);
                if card.name != row.name || card.data != data {
                    if !card.data.contains_key("validTo") && data.contains_key("validTo") {
                        set.closed += 1;
                    }
                    set.changed += 1;
                    name_code(set, &row.code, limit);
                    plan.refreshes
                        .push(((*card).clone(), row.name.clone(), data));
                }
            }
        }
    }
    // A program card whose code left the set is kept, with a warning.
    for card in &existing {
        if card.created_by == Some(system)
            && !card.deletion_mark
            && !codes.contains(card.code.as_str())
        {
            set.warnings.push(format!(
                "код {} відсутній у новій версії набору: картку залишено",
                card.code
            ));
        }
    }
    set.warnings.truncate(limit);
    Ok(())
}

fn name_code(set: &mut SetReport, code: &str, limit: usize) {
    if set.codes.len() < limit {
        set.codes.push(code.to_string());
    } else {
        set.truncated = true;
    }
}

/// The row's date as used in the table key (`''` if there is no lower bound).
fn valid_from_of(r: &SetRow) -> String {
    // saturate: a row without a lower bound is keyed by the empty date
    r.valid_from.map(|d| d.to_string()).unwrap_or_default()
}

/// Counts for replacing the rows of a table set.
fn plan_rows(
    conn: &Connection,
    def: &ReferenceSetDef,
    candidate: &Candidate,
    set: &mut SetReport,
    limit: usize,
) -> Result<()> {
    type Old = (Option<String>, String, String);
    let old: BTreeMap<(String, String), Old> = conn
        .prepare_cached(
            "SELECT key, valid_from, valid_to, name, data FROM pri_core_reference_rows
             WHERE set_code = ?1",
        )?
        .query_map([def.code], |r| {
            Ok((
                (r.get::<_, String>(0)?, r.get::<_, String>(1)?),
                (r.get(2)?, r.get(3)?, r.get(4)?),
            ))
        })?
        .collect::<rusqlite::Result<_>>()?;
    let rows = candidate.pack.rows(def.code);
    for r in rows {
        let data = serde_json::Value::Object(r.data.clone()).to_string();
        let to = r.valid_to.map(|d| d.to_string());
        match old.get(&(r.key.clone(), valid_from_of(r))) {
            None => {
                set.added += 1;
                name_code(set, &r.key, limit);
            }
            Some((old_to, name, old_data))
                if *old_to != to || *name != r.name || *old_data != data =>
            {
                set.changed += 1;
                if old_to.is_none() && to.is_some() {
                    set.closed += 1;
                }
                name_code(set, &r.key, limit);
            }
            Some(_) => {}
        }
    }
    let new_keys: BTreeSet<(String, String)> = rows
        .iter()
        .map(|r| (r.key.clone(), valid_from_of(r)))
        .collect();
    for (key, _) in old.keys().filter(|k| !new_keys.contains(*k)) {
        set.warnings.push(format!(
            "рядок {key} відсутній у новій версії набору: набір має бути кумулятивним"
        ));
    }
    set.warnings.truncate(limit);
    Ok(())
}

/// Replaces all rows of a table set together.
fn replace_rows(
    ctx: &mut WriteCtx<'_>,
    def: &ReferenceSetDef,
    candidate: &Candidate,
) -> Result<()> {
    let conn = ctx.conn();
    let rows = candidate.pack.rows(def.code);
    crate::platform::write_guard::platform_write(|| -> rusqlite::Result<()> {
        conn.execute(
            "DELETE FROM pri_core_reference_rows WHERE set_code = ?1",
            [def.code],
        )?;
        // A write is never cached (`cached-writes`): prepared once for the rows of the set.
        let mut insert = conn.prepare(
            "INSERT INTO pri_core_reference_rows(set_code, key, valid_from, valid_to, name, data)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        )?;
        for r in rows {
            insert.execute(params![
                def.code,
                r.key,
                valid_from_of(r),
                r.valid_to.map(|d| d.to_string()),
                r.name,
                serde_json::Value::Object(r.data.clone()).to_string(),
            ])?;
        }
        Ok(())
    })?;
    Ok(())
}

/// Writes the set's row in `pri_core_reference_sets`.
fn record_set(ctx: &mut WriteCtx<'_>, def: &ReferenceSetDef, c: &Candidate) -> Result<()> {
    let user = ctx.actor().user_id;
    let conn = ctx.conn();
    let m = &c.pack.manifest;
    let rows = i64::try_from(c.entry.rows)
        .map_err(|_| Error::internal(format!("набір «{}»: забагато рядків", def.code)))?;
    crate::platform::write_guard::platform_write(|| {
        conn.execute(
            "INSERT INTO pri_core_reference_sets(code, schema, version, sha256, pack, pack_version,
                 checked_through, signed_by, rows, applied_at, applied_by)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, strftime('%Y-%m-%dT%H:%M:%fZ','now'), ?10)
             ON CONFLICT(code) DO UPDATE SET schema = excluded.schema, version = excluded.version,
                 sha256 = excluded.sha256, pack = excluded.pack, pack_version = excluded.pack_version,
                 checked_through = excluded.checked_through, signed_by = excluded.signed_by,
                 rows = excluded.rows, applied_at = excluded.applied_at,
                 applied_by = excluded.applied_by",
            params![
                def.code,
                c.entry.schema,
                c.entry.version,
                c.entry.sha256,
                m.pack,
                m.version,
                m.checked_through.to_string(),
                // saturate: an unsigned pack is applied with an empty key
                c.pack.signed_by.clone().unwrap_or_default(),
                rows,
                user,
            ],
        )
    })?;
    Ok(())
}
