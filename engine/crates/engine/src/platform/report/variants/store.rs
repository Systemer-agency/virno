//! Report variants: shared by every user of the database, versioned with an optimistic lock (1005),
//! deleted only by a mark, with an append-only history (`pri_core_report_variant_versions`) and a
//! personal default variant per report (`pri_core_report_user_defaults`).
//!
//! The user of a request is the actor of the call ([`ReadCtx::actor`]); every change is recorded in
//! the change journal (`WriteCtx::audit_entry`, entity `report_variant`, group «Варіанти звітів»).

use kernel::Id;
use rusqlite::{OptionalExtension, params};
use serde::Serialize;
use serde_json::{Value, json};

use crate::ctx::{ReadCtx, WriteCtx, now_ts};
use crate::error::{Error, FieldError, Result};
use crate::meta::FieldMeta;

use super::{spec_of, spec_reports};

/// The entity of variants in the audit journal and in `notify.changed`.
pub const ENTITY: crate::audit::AuditEntity = crate::audit::AuditEntity::ReportVariant;

// `BUILDER` is a spec of a report with a `VariantSpec` (the report builder); the doc comment is the
// description of the kind in `rpc.discover`.
/// Kind of a variant: a spec of the builder or saved params of a ready report.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, schemars::JsonSchema, crate::CodeEnum)]
#[schemars(rename = "ReportVariantKind")]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum VariantKind {
    #[value(code = "BUILDER")]
    Builder,
    #[value(code = "PARAMS")]
    Params,
}

/// The action of a version of a variant (`pri_core_report_variant_versions.action`, also the
/// action of its record in the journal of changes).
#[derive(Debug, Clone, Copy, PartialEq, Eq, crate::CodeEnum)]
pub enum VariantAction {
    #[value(code = "SAVE")]
    Save,
    #[value(code = "MARK_DELETED")]
    MarkDeleted,
    #[value(code = "UNMARK_DELETED")]
    UnmarkDeleted,
    /// Created by `report.variant.import`.
    #[value(code = "IMPORT")]
    Import,
}

/// A stored variant.
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "ReportVariant")]
pub struct Variant {
    pub id: Id,
    pub kind: VariantKind,
    pub report: String,
    pub name: String,
    pub description: String,
    pub folder: String,
    pub section: Option<String>,
    pub template: Option<String>,
    pub version: i64,
    pub deletion_mark: bool,
    pub is_default: bool,
    pub created_at: String,
    pub updated_at: String,
    /// The name of the user who last changed the variant (`null` for a change made before the
    /// database had users).
    pub updated_by_name: Option<String>,
    #[serde(skip)]
    pub spec: Value,
    #[serde(skip)]
    pub updated_by: Option<String>,
}

/// The user of the request, whose default variants are read and written: the actor of the call
/// («Система» for the CLI, the scenario runner and the seeders).
pub fn current_user(ctx: &ReadCtx<'_>) -> String {
    ctx.actor().user_id.to_string()
}

/// The author of a variant change (`created_by` / `updated_by`).
fn author(ctx: &ReadCtx<'_>) -> Option<String> {
    Some(ctx.actor().user_id.to_string())
}

/// Writes the record of a change of a variant to the journal of changes: entity
/// `REPORT_VARIANT`, the action (`SAVE`, `MARK_DELETED`, `UNMARK_DELETED`, `SET_DEFAULT`,
/// `UNSET_DEFAULT`, `IMPORT`), the name, the report and the version.
pub fn audit(ctx: &mut WriteCtx<'_>, action: &str, v: &Variant) -> Result<()> {
    ctx.audit_entry(crate::audit::AuditEntry {
        action,
        entity: ENTITY.into(),
        entity_id: v.id.to_string(),
        object_type: v.report.clone(),
        label: v.name.clone(),
        org: None,
        version: Some(v.version),
        details: json!({"name": v.name, "report": v.report, "kind": v.kind.code(), "version": v.version}),
    })?;
    ctx.notify(ENTITY, v.id, action);
    Ok(())
}

/// The name of the user who last changed the variant.
fn author_name(ctx: &ReadCtx<'_>, by: Option<&str>) -> Result<Option<String>> {
    // saturate(own_value): the server itself writes the author, as the id of a user or the mark of
    // the system
    match by.and_then(|s| Id::parse(s).ok()) {
        Some(id) => Ok(Some(ctx.user_name(Some(&id))?)),
        None => Ok(None),
    }
}

const COLS: &str = "id, kind, report, name, description, folder, section, template, version, \
                    deletion_mark, created_at, updated_at, spec, updated_by";

fn row_to_variant(r: &rusqlite::Row<'_>) -> rusqlite::Result<Variant> {
    let kind: String = r.get(1)?;
    let spec: String = r.get(12)?;
    Ok(Variant {
        id: r.get(0)?,
        // The platform writes the kind and the spec itself, so an unknown kind or a spec that is
        // not JSON means a damaged row, and the read fails.
        kind: VariantKind::parse(&kind)
            .ok_or_else(|| crate::error::DamagedRow::at(1, "вид варіанта звіту"))?,
        report: r.get(2)?,
        name: r.get(3)?,
        description: r.get(4)?,
        folder: r.get(5)?,
        section: r.get(6)?,
        template: r.get(7)?,
        version: r.get(8)?,
        deletion_mark: r.get(9)?,
        is_default: false,
        created_at: r.get(10)?,
        updated_at: r.get(11)?,
        updated_by_name: None,
        spec: serde_json::from_str(&spec)
            .map_err(|_| crate::error::DamagedRow::at(12, "налаштування варіанта звіту"))?,
        updated_by: r.get(13)?,
    })
}

/// The default variant of the user for a report.
pub fn default_of(ctx: &ReadCtx<'_>, report: &str) -> Result<Option<Id>> {
    Ok(ctx
        .conn()
        .prepare_cached(
            "SELECT d.variant_id FROM pri_core_report_user_defaults d JOIN pri_core_report_variants v ON v.id = d.variant_id
             WHERE d.user_id = ?1 AND d.report = ?2 AND v.deletion_mark = 0",
        )?
        .query_row(params![current_user(ctx), report], |r| r.get(0))
        .optional()?)
}

fn with_default(ctx: &ReadCtx<'_>, mut v: Variant) -> Result<Variant> {
    v.is_default = default_of(ctx, &v.report)? == Some(v.id);
    v.updated_by_name = author_name(ctx, v.updated_by.as_deref())?;
    Ok(v)
}

/// A variant by id, deleted ones included.
pub fn get_opt(ctx: &ReadCtx<'_>, id: &Id) -> Result<Option<Variant>> {
    let v = ctx
        .conn()
        .prepare_cached(&format!(
            "SELECT {COLS} FROM pri_core_report_variants WHERE id = ?1"
        ))?
        .query_row([id], row_to_variant)
        .optional()?;
    v.map(|v| with_default(ctx, v)).transpose()
}

/// A variant by id; 1004 when there is none.
pub fn get(ctx: &dyn crate::InteractiveReads, id: &Id) -> Result<Variant> {
    let ctx = crate::platform::api::interactive::platform_reads(ctx);
    get_opt(ctx, id)?.ok_or_else(|| {
        Error::not_found(
            "report_variant",
            id,
            format!("Варіант звіту {id} не знайдено"),
        )
    })
}

/// A filter of `report.variant.list`.
#[derive(Debug, Clone, Default)]
pub struct ListFilter {
    pub report: Option<String>,
    pub kind: Option<VariantKind>,
    pub search: Option<String>,
    pub include_deleted: bool,
}

/// Variants by folder and name (the Ukrainian alphabet).
pub fn list(ctx: &dyn crate::InteractiveReads, f: &ListFilter) -> Result<Vec<Variant>> {
    let ctx = crate::platform::api::interactive::platform_reads(ctx);
    let mut stmt = ctx
        .conn()
        .prepare_cached(&format!("SELECT {COLS} FROM pri_core_report_variants"))?;
    let rows = stmt.query_map([], row_to_variant)?;
    let search = f.search.as_deref();
    let mut out = Vec::new();
    for v in rows {
        let v = v?;
        if (!f.include_deleted && v.deletion_mark)
            || f.report.as_deref().is_some_and(|r| r != v.report)
            || f.kind.is_some_and(|k| k != v.kind)
            || search.is_some_and(|s| !kernel::search::contains(&v.name, s))
        {
            continue;
        }
        out.push(with_default(ctx, v)?);
    }
    out.sort_by_cached_key(|v| {
        (
            crate::catalog::uk_sort_key(&v.folder),
            crate::catalog::uk_sort_key(&v.name),
        )
    });
    Ok(out)
}

/// Fields of a saved variant.
#[derive(Debug, Clone)]
pub struct Draft {
    pub id: Option<Id>,
    pub version: Option<i64>,
    pub kind: VariantKind,
    pub report: String,
    pub name: String,
    pub description: String,
    pub folder: String,
    pub section: Option<String>,
    pub spec: Value,
    pub template: Option<String>,
}

fn name_taken(ctx: &ReadCtx<'_>, report: &str, name: &str, except: Option<&Id>) -> Result<bool> {
    let key = name.trim().to_lowercase();
    Ok(list(
        ctx,
        &ListFilter {
            report: Some(report.to_string()),
            ..Default::default()
        },
    )?
    .iter()
    .any(|v| Some(&v.id) != except && v.name.trim().to_lowercase() == key))
}

/// 1005 of a stale variant: who changed it and when.
fn conflict(ctx: &ReadCtx<'_>, v: &Variant, yours: i64) -> Result<Error> {
    let action: Option<String> = ctx
        .conn()
        .prepare_cached("SELECT action FROM pri_core_report_variant_versions WHERE variant_id = ?1 ORDER BY version DESC LIMIT 1")?
        .query_row([v.id],
            |r| r.get(0),
        )
        .optional()?;
    // saturate(own_value): the server itself writes the author, as the id of a user or the mark of
    // the system
    let by = v.updated_by.as_deref().and_then(|s| Id::parse(s).ok());
    let who = crate::audit::diff::user_ref(ctx, by.as_ref())?;
    let when = crate::audit::diff::when_text(&v.updated_at);
    let changed = if who.id == ctx.actor().user_id && !ctx.actor().is_system() {
        format!("його змінено у вашому іншому вікні ({when})")
    } else {
        format!("його змінено: {}, {when}", who.name)
    };
    Ok(Error::conflict_with(
        format!(
            "Поки ви редагували варіант «{}», {changed} (версія {}, у вашій формі — {yours}). \
             Ваші зміни ще не записано: перечитайте варіант і повторіть зміни",
            v.name, v.version
        ),
        json!({"kind": "CONFLICT", "entity": "report_variant", "id": v.id, "currentVersion": v.version,
               "yourVersion": yours, "changedBy": {"id": who.id, "name": who.name},
               // saturate: a version without its action is a save
               "changedAt": v.updated_at, "action": action.as_deref().unwrap_or("SAVE")}),
    ))
}

/// The error for a `BUILDER` variant of the report `report`, which has no spec: it names the
/// reports that have such variants; in a build without any, it names the module of another build
/// that the report belongs to (the report builder of the Enterprise edition,
/// `modules_seen::report_of_lacking_module`).
fn not_a_spec_report(ctx: &ReadCtx<'_>, report: &str) -> Result<FieldError> {
    let reports = spec_reports(ctx.app());
    if reports.is_empty() {
        let lacking = crate::platform::modules_seen::report_of_lacking_module(ctx, report)?;
        return Ok(FieldError::new(
            "report",
            // saturate: a report that belongs to no module the database has seen is simply unknown
            lacking.unwrap_or_else(|| "Невідомий звіт".to_string()),
        ));
    }
    Ok(FieldError::new(
        "report",
        format!(
            "Варіант конструктора належить звіту «{}»",
            reports.join("», «")
        ),
    ))
}

/// Checks the draft: the report, the section, the name, the spec (1001 with paths `spec.*`).
fn check_draft(ctx: &ReadCtx<'_>, d: &Draft) -> Result<()> {
    let mut errors = Vec::new();
    let spec = spec_of(ctx.app(), &d.report);
    match d.kind {
        VariantKind::Builder => {
            if spec.is_none() {
                errors.push(not_a_spec_report(ctx, &d.report)?);
            }
        }
        VariantKind::Params => {
            // A report with a spec keeps only its specs.
            if spec.is_some() || ctx.app().report_meta(&d.report).is_none() {
                errors.push(FieldError::new("report", "Невідомий звіт"));
            }
        }
    }
    if let Some(s) = &d.section
        && !ctx.app().sections().iter().any(|m| m.code == *s)
    {
        errors.push(FieldError::new("section", "Невідомий розділ"));
    }
    if d.name.trim().is_empty() {
        errors.push(FieldError::new("name", "Не заповнено поле «Назва»"));
    } else if name_taken(ctx, &d.report, &d.name, d.id.as_ref())? {
        errors.push(FieldError::new("name", "Варіант з такою назвою вже є"));
    }
    // Spec errors join the others; any other failure stops the validation.
    match (d.kind, spec) {
        (VariantKind::Builder, Some(spec)) => errors.extend(spec.check(ctx, &d.spec)?),
        (VariantKind::Builder, None) => {}
        // For the params of a ready report, the type of the spec is also its schema.
        (VariantKind::Params, _) => errors.extend(
            <super::ParamsVariantSpec as crate::usecase::ParsedObject>::errors(&d.spec, "spec"),
        ),
    }
    Error::check(errors)
}

fn insert_version(ctx: &WriteCtx<'_>, v: &Variant, action: VariantAction) -> Result<()> {
    crate::platform::write_guard::platform_write(|| {
        ctx.conn().execute(
        "INSERT INTO pri_core_report_variant_versions(variant_id, version, action, name, spec, changed_at, changed_by)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            v.id,
            v.version,
            action.code(),
            v.name,
            v.spec.to_string(),
            v.updated_at,
            v.updated_by
        ],
    )
    })?;
    Ok(())
}

/// Creates or changes a variant (`report.variant.save`): an existing one needs its current version
/// (1005 otherwise).
pub fn save(ctx: &mut WriteCtx<'_>, d: Draft, action: VariantAction) -> Result<Variant> {
    let existing = match &d.id {
        Some(id) => Some(get(ctx, id)?),
        None => None,
    };
    if let Some(v) = &existing {
        // saturate: a save without the client version is a new variant (0)
        let yours = d.version.unwrap_or(0);
        if v.version != yours {
            return Err(conflict(ctx, v, yours)?);
        }
        if v.kind != d.kind || v.report != d.report {
            return Err(Error::field(
                "report",
                "Варіант належить іншому звіту, змінити звіт не можна",
            ));
        }
    }
    check_draft(ctx, &d)?;
    let now = now_ts();
    let by = author(ctx);
    // Checked above: a variant of kind `BUILDER` has the spec of its report.
    let spec_version = match (d.kind, spec_of(ctx.app(), &d.report)) {
        (VariantKind::Builder, Some(spec)) => i64::from(spec.version()),
        (VariantKind::Builder, None) | (VariantKind::Params, _) => 0,
    };
    let id = existing.as_ref().map(|v| v.id).unwrap_or_else(Id::new);
    // saturate: a new variant starts at version 1
    let version = existing.as_ref().map(|v| v.version + 1).unwrap_or(1);
    let spec_text = d.spec.to_string();
    if existing.is_some() {
        crate::platform::write_guard::platform_write(|| {
            ctx.conn().execute(
                "UPDATE pri_core_report_variants SET name = ?2, description = ?3, folder = ?4, section = ?5,
                    spec = ?6, spec_version = ?7, template = ?8, version = ?9, updated_at = ?10,
                    updated_by = ?11
             WHERE id = ?1",
                params![
                    id,
                    d.name.trim(),
                    d.description,
                    d.folder,
                    d.section,
                    spec_text,
                    spec_version,
                    d.template,
                    version,
                    now,
                    by
                ],
            )
        })?;
    } else {
        crate::platform::write_guard::platform_write(|| {
            ctx.conn().execute(
            "INSERT INTO pri_core_report_variants(id, kind, report, name, description, folder, section, spec,
                    spec_version, template, version, deletion_mark, created_at, created_by,
                    updated_at, updated_by)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, 0, ?12, ?13, ?12, ?13)",
            params![
                id,
                d.kind.code(),
                d.report,
                d.name.trim(),
                d.description,
                d.folder,
                d.section,
                spec_text,
                spec_version,
                d.template,
                version,
                now,
                by
            ],
        )
        })?;
    }
    let v = get(ctx, &id)?;
    insert_version(ctx, &v, action)?;
    audit(ctx, action.code(), &v)?;
    Ok(v)
}

/// Sets or clears the deletion mark (`report.variant.markDeleted`).
pub fn mark_deleted(ctx: &mut WriteCtx<'_>, id: &Id, mark: bool, version: i64) -> Result<Variant> {
    let v = get(ctx, id)?;
    if v.version != version {
        return Err(conflict(ctx, &v, version)?);
    }
    if v.deletion_mark == mark {
        return Ok(v);
    }
    if !mark && name_taken(ctx, &v.report, &v.name, Some(id))? {
        return Err(Error::field(
            "id",
            format!(
                "Відновити варіант «{}» не можна: варіант з такою назвою вже є",
                v.name
            ),
        ));
    }
    crate::platform::write_guard::platform_write(|| {
        ctx.conn().execute(
            "UPDATE pri_core_report_variants SET deletion_mark = ?2, version = version + 1, updated_at = ?3,
                updated_by = ?4 WHERE id = ?1",
            params![id, mark, now_ts(), author(ctx)],
        )
    })?;
    let v = get(ctx, id)?;
    let action = if mark {
        VariantAction::MarkDeleted
    } else {
        VariantAction::UnmarkDeleted
    };
    insert_version(ctx, &v, action)?;
    audit(ctx, action.code(), &v)?;
    Ok(v)
}

crate::receipt! {
    /// The user's default variant for a report (`report.variant.setDefault`); it is also the
    /// receipt of that call.
    #[derive(PartialEq, schemars::JsonSchema)]
    #[schemars(rename = "ReportDefaultVariant")]
    pub struct DefaultVariant {
        #[schemars(with = "String")]
        pub report: crate::usecase::Code,
        /// `None` if the default is cleared.
        pub variant: Option<Id>,
    }
}

/// Sets the user's default variant for a report, or clears it when there is no `variant`.
pub fn set_default(
    ctx: &mut WriteCtx<'_>,
    report: &str,
    variant: Option<&Id>,
) -> Result<DefaultVariant> {
    if ctx.app().report_meta(report).is_none() {
        return Err(Error::field("report", "Невідомий звіт"));
    }
    let user = current_user(ctx);
    match variant {
        Some(id) => {
            let v = get(ctx, id)?;
            if v.report != report {
                return Err(Error::field("variant", "Варіант належить іншому звіту"));
            }
            if v.deletion_mark {
                return Err(Error::field("variant", "Варіант позначено на вилучення"));
            }
            crate::platform::write_guard::platform_write(|| {
                ctx.conn().execute(
                    "INSERT INTO pri_core_report_user_defaults(user_id, report, variant_id, updated_at)
                 VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT (user_id, report) DO UPDATE SET variant_id = excluded.variant_id,
                    updated_at = excluded.updated_at",
                    params![user, report, id, now_ts()],
                )
            })?;
            audit(ctx, "SET_DEFAULT", &v)?;
        }
        None => {
            let current = default_of(ctx, report)?;
            crate::platform::write_guard::platform_write(|| {
                ctx.conn().execute(
                    "DELETE FROM pri_core_report_user_defaults WHERE user_id = ?1 AND report = ?2",
                    params![user, report],
                )
            })?;
            if let Some(id) = current {
                let v = get(ctx, &id)?;
                audit(ctx, "UNSET_DEFAULT", &v)?;
            }
        }
    }
    Ok(DefaultVariant {
        report: crate::usecase::Code::new(report)?,
        variant: variant.copied(),
    })
}

/// A row of a variant's history.
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "ReportVariantVersion")]
pub struct VariantVersion {
    pub version: i64,
    /// `SAVE`, `IMPORT`, `MARK_DELETED`, `UNMARK_DELETED`, …
    #[schemars(extend("enum" = <VariantAction as crate::codes::CodeEnum>::CODES))]
    pub action: String,
    pub name: String,
    pub changed_at: String,
    pub changed_by_name: Option<String>,
    #[schemars(with = "crate::usecase::refs::ReportSpec")]
    pub spec: Value,
}

/// A variant's history, newest first.
pub fn history(ctx: &dyn crate::InteractiveReads, id: &Id) -> Result<Vec<VariantVersion>> {
    let ctx = crate::platform::api::interactive::platform_reads(ctx);
    get(ctx, id)?;
    let mut stmt = ctx.conn().prepare_cached(
        "SELECT version, action, name, changed_at, spec, changed_by FROM pri_core_report_variant_versions
         WHERE variant_id = ?1 ORDER BY version DESC",
    )?;
    let rows = stmt.query_map([id], |r| {
        let spec: String = r.get(4)?;
        Ok((
            VariantVersion {
                version: r.get(0)?,
                action: r.get(1)?,
                name: r.get(2)?,
                changed_at: r.get(3)?,
                changed_by_name: None,
                spec: serde_json::from_str(&spec).map_err(|_| {
                    crate::error::DamagedRow::at(12, "налаштування версії варіанта звіту")
                })?,
            },
            r.get::<_, Option<String>>(5)?,
        ))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (mut v, by) = row?;
        v.changed_by_name = author_name(ctx, by.as_deref())?;
        out.push(v);
    }
    Ok(out)
}

/// A local variant on the client, to be moved into the database (`report.variant.import`).
#[derive(Debug, Clone)]
pub struct LocalVariant {
    pub report: String,
    pub name: String,
    pub params: Value,
    pub with_interval: bool,
}

/// An imported variant (`report.variant.import`).
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "ReportImportedVariant")]
pub struct ImportedVariant {
    /// The name of the local variant.
    pub name: String,
    pub id: Id,
    /// The name it got when its own was taken (« (2)», « (3)»…).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub renamed_to: Option<String>,
}

crate::receipt! {
    /// A variant saved by `report.variant.import`: its id and the number « (n)» that its name got
    /// if its own was taken ([`imported_json`] makes the [`ImportedVariant`] from it).
    pub struct VariantImported {
        pub id: Id,
        pub copy: Option<u32>,
    }
}

/// The [`ImportedVariant`] of a saved one, read again: the name of the local variant is the saved
/// name without the « (n)» it got.
pub fn imported_json(
    ctx: &dyn crate::InteractiveReads,
    done: &VariantImported,
) -> Result<ImportedVariant> {
    let v = get(ctx, &done.id)?;
    Ok(match done.copy {
        Some(n) => ImportedVariant {
            name: match v.name.strip_suffix(&format!(" ({n})")) {
                Some(local) => local.to_string(),
                // Someone renamed it between the commit and this read: the name it was imported
                // under is gone, and the receipt holds no text, so the current name is used.
                None => v.name.clone(),
            },
            id: v.id,
            renamed_to: Some(v.name),
        },
        None => ImportedVariant {
            name: v.name,
            id: v.id,
            renamed_to: None,
        },
    })
}

/// Imports params variants of ready reports; a taken name gets « (2)», « (3)»…
pub fn import(ctx: &mut WriteCtx<'_>, items: Vec<LocalVariant>) -> Result<Vec<VariantImported>> {
    let mut out = Vec::new();
    for (i, it) in items.into_iter().enumerate() {
        if ctx.app().report_meta(&it.report).is_none() || spec_of(ctx.app(), &it.report).is_some() {
            return Err(Error::field(
                format!("items[{i}].report"),
                format!("Невідомий звіт «{}»", it.report),
            ));
        }
        let base = it.name.trim().to_string();
        let mut name = base.clone();
        let mut n: u32 = 1;
        while name_taken(ctx, &it.report, &name, None)? {
            n += 1;
            name = format!("{base} ({n})");
        }
        let v = save(
            ctx,
            Draft {
                id: None,
                version: None,
                kind: VariantKind::Params,
                report: it.report,
                name: name.clone(),
                description: String::new(),
                folder: String::new(),
                section: None,
                spec: json!({"params": it.params, "withInterval": it.with_interval}),
                template: None,
            },
            VariantAction::Import,
        )?;
        out.push(VariantImported {
            id: v.id,
            copy: (n > 1).then_some(n),
        });
    }
    Ok(out)
}

/// The report form fields of a variant (`report.variant.get`): for a `BUILDER` variant, the fields
/// its spec gives ([`super::VariantSpec::form`]); for a params variant, the report's params.
pub fn variant_form(ctx: &dyn crate::InteractiveReads, v: &Variant) -> Vec<FieldMeta> {
    let ctx = crate::platform::api::interactive::platform_reads(ctx);
    let params = || match ctx.app().report_meta(&v.report) {
        Some(m) => m.params.clone(),
        None => Vec::new(),
    };
    match (v.kind, spec_of(ctx.app(), &v.report)) {
        (VariantKind::Builder, Some(spec)) => spec.form(ctx, Some(&v.spec)),
        (VariantKind::Builder, None) | (VariantKind::Params, _) => params(),
    }
}

/// A problem of a stored spec: the path in the spec and the Ukrainian message.
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
#[schemars(rename = "ReportVariantProblem")]
pub struct VariantProblem {
    pub path: String,
    pub message: String,
}

/// Problems of a stored spec against the current metadata (a module was removed, a field renamed):
/// the variant still opens, and `report.run` returns 1001 with the same paths.
pub fn problems(ctx: &dyn crate::InteractiveReads, v: &Variant) -> Result<Vec<VariantProblem>> {
    let ctx = crate::platform::api::interactive::platform_reads(ctx);
    let messages = match (v.kind, spec_of(ctx.app(), &v.report)) {
        (VariantKind::Params, _) => return Ok(Vec::new()),
        (VariantKind::Builder, Some(spec)) => spec.check(ctx, &v.spec)?,
        // The report lost its spec (a module was removed).
        (VariantKind::Builder, None) => vec![not_a_spec_report(ctx, &v.report)?],
    };
    Ok(messages
        .into_iter()
        .map(|m| VariantProblem {
            path: m.field,
            message: m.message,
        })
        .collect())
}

/// Saved `BUILDER` variants placed in menu sections (`meta.sections`): in the section's «Звіти»
/// group, after the ready reports (order 900 + n); the link opens the report with `{variant: id}`.
/// [`super::VariantSpec::visibility`] decides who sees them (a builder variant on the general
/// ledger is hidden from an entrepreneur).
pub fn placements(
    ctx: &dyn crate::InteractiveReads,
) -> Result<Vec<crate::platform::meta::sections::ExtraReport>> {
    let ctx = crate::platform::api::interactive::platform_reads(ctx);
    let mut out = Vec::new();
    let variants = list(
        ctx,
        &ListFilter {
            kind: Some(VariantKind::Builder),
            ..Default::default()
        },
    )?;
    for (n, v) in variants.into_iter().enumerate() {
        let (Some(section), Some(spec)) = (v.section.clone(), spec_of(ctx.app(), &v.report)) else {
            continue;
        };
        let order = u32::try_from(n)
            // saturate: an index above u32 is refused just below (ok_or_else)
            .ok()
            .and_then(|n| n.checked_add(900))
            .ok_or_else(|| Error::internal(format!("порядок варіанта {n} у меню")))?;
        let mut p = crate::meta::Placement::new(&section, "reports", order);
        p.label = Some(v.name.clone());
        p.params_preset = Some(json!({"variant": v.id}));
        p.visible = spec.visibility(ctx.app(), &v.spec);
        out.push((v.report.clone(), v.name.clone(), p));
    }
    Ok(out)
}
