//! `audit.*`: the change journal for the client. Read-only: no method changes or deletes a record
//! (the tables are append-only).

mod chain_check;
mod entry_list;
mod kind_list;
mod operation_get;
pub(crate) mod operation_list;

pub use chain_check::{AuditChainCheck, AuditVerifyInput};
pub use entry_list::{
    AuditEntityHistoryInput, AuditEntryList, AuditHistoryEntry, AuditHistoryPage,
};
pub use kind_list::{AuditKindList, AuditKindsOutput};
pub use operation_get::{AuditGetInput, AuditOperationGet};
pub use operation_list::{AuditListInput, AuditOperationList, AuditOperationPage};

use kernel::Id;
use schemars::JsonSchema;
use serde::Serialize;
use serde_json::Value;

use crate::app::CoreBuilder;
use crate::audit::kinds as audit_kinds;
use crate::ctx::ReadCtx;
use crate::error::Result;
use kernel::count::len_i64;

/// What reading one object's journal requires (`Resolve`): for the history of a document or catalog
/// item, `READ` of its type (for an unknown id, the whole journal, `audit`); for an organization
/// (its lock date, policy, setup), reading its card (the type stored under the id: an
/// organization's history has that of its card); for a norm, nothing, since everyone may read the
/// norm and its card shows its history; for any other entity (the rates, a period, a user, the
/// database, a report variant, the policy, the engine), the journal of the whole database,
/// `special:audit`.
pub(crate) fn object_history_access(
    ctx: &ReadCtx<'_>,
    entity: &str,
    id: &str,
) -> Result<Vec<crate::platform::access::PermCode>> {
    use crate::audit::AuditEntity;
    use crate::platform::access::PermCode;
    let audit = || vec![PermCode::special(crate::platform::access::AUDIT.code())];
    Ok(match AuditEntity::parse(entity) {
        Some(AuditEntity::Document | AuditEntity::Catalog | AuditEntity::Organization) => {
            match crate::platform::api::access::check::read_of(ctx, id)? {
                Some(p) => vec![p],
                None => audit(),
            }
        }
        Some(AuditEntity::Norm) => Vec::new(),
        _ => audit(),
    })
}

/// A journal input whose `entity` is an object kind from the app registry
/// ([`crate::App::audit_entities`], `audit.kind.list` → `entities`): the core's and those the
/// modules declare, so the filter accepts every kind the journal records. A kind not in the
/// registry is a field error (1001), reported with the other errors of the input.
#[derive(Debug)]
pub struct OfEntity<T>(pub T);

impl<T: crate::usecase::Validate> crate::usecase::Validate for OfEntity<T> {
    fn validate(data: Value, ctx: &crate::usecase::InputCtx<'_>) -> Result<Self> {
        let wrong = entity_error(&data, ctx);
        match (T::validate(data, ctx), wrong) {
            (Ok(v), None) => Ok(OfEntity(v)),
            (Ok(_), Some(e)) => Err(crate::Error::Validation { messages: vec![e] }),
            (Err(crate::Error::Validation { mut messages }), Some(e)) => {
                if !messages.iter().any(|m| m.field == e.field) {
                    messages.push(e);
                }
                Err(crate::Error::Validation { messages })
            }
            (Err(e), _) => Err(e),
        }
    }

    fn schema() -> Value {
        T::schema()
    }

    fn objects() -> &'static [crate::usecase::ObjectParam] {
        T::objects()
    }
}

/// The object kinds a journal filter accepts: the journaled kinds of the registry.
pub(crate) fn filter_entities(
    app: &crate::App,
) -> impl Iterator<Item = crate::audit::EntityKind> + '_ {
    app.audit_entities().filter(|e| e.journaled())
}

/// The error of `entity` of `data` when it names no kind of objects of the journal.
fn entity_error(data: &Value, ctx: &crate::usecase::InputCtx<'_>) -> Option<crate::FieldError> {
    let code = data.get("entity")?.as_str()?.trim();
    let app = ctx.app();
    if code.is_empty() || filter_entities(app).any(|e| e.code() == code) {
        return None;
    }
    let allowed: Vec<(String, Option<String>)> = filter_entities(app)
        .map(|e| (e.code().to_string(), Some(e.label().to_string())))
        .collect();
    // saturate: the field has a label of the journal (`LABELS`)
    let what = ctx.label("entity").unwrap_or_else(|| "entity".into());
    Some(
        crate::FieldError::new(
            "entity",
            rpc_kit::shape::not_allowed_message(&what, &Value::String(code.into()), &allowed),
        )
        .with_code("NOT_ALLOWED_VALUE"),
    )
}

pub(crate) const LABELS: &[(&str, &str)] = &[
    ("from", "Початок періоду"),
    ("to", "Кінець періоду"),
    ("users", "Користувачі"),
    ("kinds", "Що змінювали"),
    ("entity", "Вид об'єкта"),
    ("objectType", "Тип об'єкта"),
    ("entityId", "Об'єкт"),
    ("org", "Організація"),
    ("search", "Пошук"),
    ("cursor", "Курсор"),
    ("limit", "Кількість"),
    ("id", "Операція"),
    ("fromId", "Перша операція"),
    ("actorKind", "Хто виконав"),
];

/// The journal methods that come before `audit.stats.get` (which belongs to the accounting layer,
/// as it reads the norm for the retention period), in `rpc.discover` order.
pub(crate) fn register(app: &mut CoreBuilder<'_>) {
    app.usecase(AuditOperationList)
        .usecase(AuditOperationGet)
        .usecase(AuditEntryList)
        .usecase(AuditChainCheck);
}

/// The methods of the journal after `audit.stats.get`.
pub(crate) fn register_after_stats(app: &mut CoreBuilder<'_>) {
    app.usecase(AuditKindList);
}

/// The label of an object's type: a document type, a catalog type or a parameter.
pub(crate) fn object_type_label(
    ctx: &dyn crate::InteractiveReads,
    entity: &str,
    object_type: &str,
) -> String {
    use crate::audit::AuditEntity;
    let app = ctx.app();
    match AuditEntity::parse(entity) {
        Some(AuditEntity::Document) => app.document_meta(object_type).map(|m| m.label.clone()),
        Some(AuditEntity::Catalog) => app.catalog_meta(object_type).map(|m| m.label.clone()),
        Some(AuditEntity::Report) => app.report_meta(object_type).map(|m| m.label.clone()),
        Some(AuditEntity::Norm) => app.norm_def(object_type).map(|d| d.label.to_string()),
        Some(AuditEntity::Setting) => app.setting_def(object_type).map(|d| d.label.to_string()),
        _ => None,
    }
    // saturate: an object of a kind without a name shows none
    .unwrap_or_default()
}

/// The object's current label, if it differs from the label at the time of the change.
fn current_label(
    ctx: &dyn crate::InteractiveReads,
    entity: &str,
    id: &str,
    label: &str,
) -> Result<Option<String>> {
    let versioned = matches!(
        crate::audit::AuditEntity::parse(entity),
        Some(crate::audit::AuditEntity::Document | crate::audit::AuditEntity::Catalog)
    );
    if !versioned || label.is_empty() {
        return Ok(None);
    }
    let (_, now, _, _) = ctx.object_label(entity, id)?;
    Ok((!now.is_empty() && now != label).then_some(now))
}

/// One record of the journal: what happened to one object in an operation.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AuditEntry {
    pub id: i64,
    /// `CREATE`, `UPDATE`, `POST`, `UNPOST`, `MARK_DELETED`, … (`audit.kind.list` → `actions`).
    pub action: String,
    pub action_label: String,
    /// `document`, `catalog`, `param`, … (`audit.kind.list` → `entities`).
    pub entity: String,
    /// The name of the object's kind from the app registry (`audit.kind.list` → `entities`):
    /// «Документ», «Фінансова звітність». A kind from an older build shows its code.
    pub entity_label: String,
    pub entity_id: String,
    /// The object's type: a document or catalog type, or a parameter code.
    pub object_type: String,
    pub object_type_label: String,
    /// The object's label at the time of the change.
    pub label: String,
    /// The object version that the change created (documents and catalog items).
    pub version: Option<i64>,
    /// A summary of the change: `summary` of the details, or `{before, after}`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub summary: Option<Value>,
    /// The current label, if it differs from `label`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub current_label: Option<String>,
    /// All the details of the record (only in `audit.operation.get` and `audit.entry.list`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub details: Option<Value>,
}

/// The author of an operation: the name at the moment of the operation and the current one when
/// it changed.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AuditUser {
    pub id: String,
    pub name: String,
    /// `PERSON`, `AGENT` (the user acted through an AI agent — a call with the user's agent
    /// token; the journal shows the name with «через ШІ-агента») or `SYSTEM`.
    #[schemars(extend("enum" = <crate::ctx::ActorKind as crate::codes::CodeEnum>::CODES))]
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub current_name: Option<String>,
}

/// The organization of an operation.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AuditOrg {
    pub id: String,
    pub name: String,
}

/// An operation in the journal: one call that changed the database, with its records.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AuditOperation {
    pub id: i64,
    /// UTC moment, RFC 3339 with milliseconds.
    pub at: String,
    pub user: AuditUser,
    /// The group of the operation (`audit.kind.list` → `kinds`).
    pub kind: String,
    pub kind_label: String,
    /// The JSON-RPC method of the call.
    pub method: String,
    pub title: String,
    pub org: Option<AuditOrg>,
    /// The client of the call (`web`, `linux`, `agent`, …). Never returned to an agent token,
    /// stored or delegated: the server removes it from the answer (its table «method → feature»).
    #[serde(skip_serializing_if = "for_a_person")]
    pub client: String,
    /// The number of objects the operation changed.
    pub objects: i64,
    /// The records. `audit.operation.list` returns at most 20; `moreEntries` counts the rest.
    pub entries: Vec<AuditEntry>,
    pub more_entries: i64,
    /// The params of the call, passwords and files redacted (only in `audit.operation.get`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub params: Option<Value>,
    /// The session of the call (only in `audit.operation.get`); `agent-token:<id>` for a call
    /// with an agent token.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session_id: Option<Option<String>>,
    /// `requestId` the caller gave the call.
    pub request_id: Option<String>,
}

/// Never skips the field: a person always gets it, and the server removes it from an agent's answer
/// after the call. This attribute is what makes the field optional in the result description
/// (`rpc.discover`), which is correct for both kinds of caller.
fn for_a_person<T>(_: &T) -> bool {
    false
}

/// One journal record for the client.
pub(crate) fn entry_of(
    ctx: &dyn crate::InteractiveReads,
    r: &rusqlite::Row<'_>,
    full: bool,
) -> Result<AuditEntry> {
    let action: String = r.get(1)?;
    let entity: String = r.get(2)?;
    let entity_id: String = r.get(3)?;
    let object_type: String = r.get(4)?;
    let label: String = r.get(5)?;
    // saturate: the journal writes its details as JSON itself; a row without them shows null
    let details: Value = serde_json::from_str(&r.get::<_, String>(7)?).unwrap_or(Value::Null);
    let summary = details.get("summary").cloned().or_else(|| {
        (details.get("before").is_some() || details.get("after").is_some()).then(|| details.clone())
    });
    let current_label = current_label(ctx, &entity, &entity_id, &label)?;
    Ok(AuditEntry {
        id: r.get::<_, i64>(0)?,
        action_label: audit_kinds::action_label(&entity, &action),
        action,
        object_type_label: object_type_label(ctx, &entity, &object_type),
        entity_label: ctx
            .app()
            .audit_entity(&entity)
            // saturate: a kind no module of this build declares is named by its code
            .map_or_else(|| entity.clone(), |e| e.label().to_string()),
        entity,
        entity_id,
        object_type,
        label,
        version: r.get::<_, Option<i64>>(6)?,
        summary,
        current_label,
        details: full.then_some(details),
    })
}

/// The author of an operation; `kind` is the actor kind of the call.
pub(crate) fn op_user(
    ctx: &dyn crate::InteractiveReads,
    user_id: &str,
    user_name: &str,
    kind: &str,
) -> Result<AuditUser> {
    let mut current_name = None;
    if let Ok(id) = Id::parse(user_id) {
        let now = ctx.user_name(Some(&id))?;
        if now != user_name {
            current_name = Some(now);
        }
    }
    Ok(AuditUser {
        id: user_id.to_string(),
        name: user_name.to_string(),
        kind: kind.to_string(),
        current_name,
    })
}

/// The organization of an operation.
pub(crate) fn op_org(
    ctx: &dyn crate::InteractiveReads,
    org: Option<String>,
) -> Result<Option<AuditOrg>> {
    let Some(org) = org else {
        return Ok(None);
    };
    let name = match Id::parse(&org) {
        Ok(id) => ctx
            .catalog_item_opt(&id)?
            .map(|o| o.name)
            // saturate: an object that is not an id, or a catalog item that is gone, has no name in the journal
            .unwrap_or_default(),
        // saturate: an object that is not an id, or a catalog item that is gone, has no name in the journal
        Err(_) => String::new(),
    };
    Ok(Some(AuditOrg { id: org, name }))
}

/// An operation with up to `max_entries` of its records (all with `max_entries = None`).
pub(crate) fn op_of(
    ctx: &dyn crate::InteractiveReads,
    r: &rusqlite::Row<'_>,
    max_entries: Option<usize>,
) -> Result<AuditOperation> {
    let id: i64 = r.get(0)?;
    let kind: String = r.get(4)?;
    let objects: i64 = r.get(9)?;
    // saturate: without an entry limit, take all of them (-1 for SQLite LIMIT)
    let limit = max_entries.map_or(-1, len_i64);
    let mut entries = Vec::new();
    ctx.journal_op_entries(id, limit, &mut |e| {
        entries.push(entry_of(ctx, e, max_entries.is_none())?);
        Ok(true)
    })?;
    let total = ctx.journal_op_entry_count(id)?;
    let full = max_entries.is_none();
    Ok(AuditOperation {
        id,
        at: r.get::<_, String>(1)?,
        user: op_user(
            ctx,
            &r.get::<_, String>(2)?,
            &r.get::<_, String>(3)?,
            &r.get::<_, String>(12)?,
        )?,
        kind_label: audit_kinds::kind_label(&kind).to_string(),
        kind,
        method: r.get::<_, String>(5)?,
        title: r.get::<_, String>(6)?,
        org: op_org(ctx, r.get(7)?)?,
        client: r.get::<_, String>(8)?,
        objects,
        more_entries: (total - len_i64(entries.len())).max(0),
        entries,
        params: if full {
            // saturate: the journal writes its params as JSON itself; a row without them shows null
            Some(serde_json::from_str(&r.get::<_, String>(10)?).unwrap_or(Value::Null))
        } else {
            None
        },
        session_id: if full {
            Some(r.get::<_, Option<String>>(11)?)
        } else {
            None
        },
        request_id: r.get::<_, Option<String>>(13)?,
    })
}

/// The UTC moment (`at` of the journal) of the Kyiv midnight starting the business day `date`.
pub(crate) fn local_day_start(date: chrono::NaiveDate) -> String {
    crate::Stamp::at(kernel::business_time::day_start(date)).to_string()
}

#[cfg(test)]
mod tests {
    use super::local_day_start;
    use chrono::NaiveDate;

    #[test]
    fn a_journal_day_starts_at_kyiv_midnight() {
        let d = |y, m, day| NaiveDate::from_ymd_opt(y, m, day).unwrap();
        // Winter is UTC+2, summer UTC+3, regardless of the machine's time zone.
        assert_eq!(local_day_start(d(2026, 1, 1)), "2025-12-31T22:00:00.000Z");
        assert_eq!(local_day_start(d(2026, 7, 15)), "2026-07-14T21:00:00.000Z");
        assert_eq!(local_day_start(d(2026, 3, 30)), "2026-03-29T21:00:00.000Z");
        assert_eq!(local_day_start(d(2026, 10, 26)), "2026-10-25T22:00:00.000Z");
    }
}
