//! The journal of changes.
//!
//! Two levels:
//! * an **operation** (`pri_core_audit_operations`): one row per committed RPC call that changed
//!   the database, with who, when, the method, a Ukrainian title and the redacted params
//!   ([`redact`]);
//! * **changes of objects** (`pri_core_audit_entries`): what exactly changed (a document, a catalog
//!   item, a parameter, a period, a user), with a summary or `{before, after}`.
//!
//! The dispatcher (`App::call_as`) writes the operation, not the modules, so a method cannot
//! «forget» the journal. Domain code adds meaningful object records with [`WriteCtx::audit_entry`];
//! every `notify` of a call without such a record becomes a generic one. One object, one record: a
//! feed change that echoes a record of the operation under another kind ([`EntityKind::repeats`],
//! declared by the registry) gets none, and the records of one object under two kinds (an
//! organization's card and its policy) are one object of the operation ([`EntityKind::identity`]).
//! Rows are append-only (triggers of the base schema of the core), and the operations form a
//! SHA-256 chain ([`chain`]) that `audit.chain.check` re-checks.

pub mod chain;
pub mod diff;
pub mod export;
pub(crate) mod journal;
pub mod kinds;
pub mod redact;

pub use kinds::{AuditEntities, AuditEntity, AuditKind, EntityKind, PartsBound, Whole};

use kernel::Id;
use rusqlite::{OptionalExtension, params};
use serde_json::{Value, json};

use crate::ctx::{ReadCtx, WriteCtx, now_ts};
use crate::error::{Error, Result};

/// A change to one object (a `pri_core_audit_entries` row).
#[derive(Debug, Clone)]
pub struct AuditEntry<'a> {
    /// `CREATE`, `SAVE`, `POST`, `REPOST`, `UNPOST`, `MARK_DELETED`, ….
    pub action: &'a str,
    /// The object's kind: a value from the app's registry ([`crate::App::audit_entities`]), either
    /// the core's [`AuditEntity`] or one that a module declares.
    pub entity: EntityKind,
    pub entity_id: String,
    /// Document type, catalog type, parameter code.
    pub object_type: String,
    /// The object's label at the time of the change.
    pub label: String,
    pub org: Option<Id>,
    /// Version of the object after the change.
    pub version: Option<i64>,
    /// A summary of the change or `{before, after}`.
    pub details: Value,
}

impl AuditEntry<'_> {
    /// The date in the books that the change concerns, kept in the column `on_date` next to the
    /// details (the causes of a re-closing select the changes of a month by a column, not by the
    /// JSON of the details, `closing::causes`). It is the date of a document or a rate
    /// (`details.date`) or the start of an edition of the accounting policy (`details.validFrom`);
    /// `None` if neither is text.
    pub fn on_date(&self) -> Option<&str> {
        on_date_of(&self.details)
    }
}

/// The date in the books taken from the details of a journal entry ([`AuditEntry::on_date`]): one
/// rule shared by the writer and the chain check. `chain::verify` compares the column `on_date`
/// with it, since the column is outside the chain hash and its source `details` is inside.
pub fn on_date_of(details: &Value) -> Option<&str> {
    ["date", "validFrom"]
        .iter()
        .find_map(|k| details.get(*k).and_then(Value::as_str))
}

/// What the dispatcher knows about the operation of the current call.
#[derive(Debug, Clone)]
pub(crate) struct OpScope {
    pub method: String,
    pub kind: AuditKind,
    /// Title given by the use case (`Command::audit_title`).
    pub title: Option<String>,
    /// Redacted params (JSON text).
    pub params: String,
    /// The method's description up to `;`: the title of an operation on several objects.
    pub description: String,
    /// `requestId` of the call: kept in the operation.
    pub request_id: Option<String>,
}

/// The operation of a write context, created lazily by the first record.
#[derive(Debug, Clone, Default)]
pub(crate) struct OpState {
    pub scope: Option<OpScope>,
    pub id: Option<i64>,
    /// `(entity, entity_id)` of the records written for the operation, each once; its objects
    /// are counted by identity ([`OpState::objects`]).
    pub entries: Vec<(EntityKind, String)>,
    /// The first record: `(action, entity, label)` for the title.
    pub first: Option<(String, String, String)>,
    pub org: Option<Id>,
}

impl OpState {
    /// The operation's object count (`objects`): its records grouped by object identity
    /// ([`EntityKind::identity`]). An organization's card and its policy are one object, just as
    /// «створено» + «проведено» of one document are.
    fn objects(&self) -> usize {
        self.entries
            .iter()
            .map(|(kind, id)| (kind.identity(), id.as_str()))
            .collect::<std::collections::HashSet<_>>()
            .len()
    }
}

/// The hash of the last sealed operation, or 64 zeros.
fn last_hash(conn: &rusqlite::Connection) -> Result<String> {
    Ok(conn
        .query_row(
            "SELECT hash FROM pri_core_audit_operations WHERE hash IS NOT NULL ORDER BY id DESC LIMIT 1",
            [],
            |r| r.get::<_, String>(0),
        )
        .optional()?
        .unwrap_or_else(|| chain::ZERO_HASH.to_string()))
}

impl WriteCtx<'_> {
    /// Sets the operation of the call (the dispatcher, `App::init`).
    pub(crate) fn begin_op(&mut self, scope: OpScope) {
        self.op = OpState {
            scope: Some(scope),
            ..OpState::default()
        };
    }

    /// Sets the operation title given by the use case.
    pub(crate) fn set_op_title(&mut self, title: String) {
        if let Some(s) = self.op.scope.as_mut() {
            s.title = Some(title);
        }
    }

    /// Marks the operation of this call as a step of the long write of method `method`
    /// (`crate::platform::steps`). It is journaled as that method (its group, its description and
    /// the params of the task with its id), not as `job.step`: `params.job` makes the steps of one
    /// task one user action in the journal. The `requestId` stays the call's.
    pub(crate) fn set_op_as(&mut self, method: &str, params: &Value, job: &Id) -> Result<()> {
        let app = self.app();
        let Some(m) = app.rpc_method(method) else {
            return Ok(());
        };
        let mut redacted = crate::audit::redact::redact(
            method,
            params,
            &m.ext().secret_params,
            &app.hooks.audit_files,
        );
        if let Value::Object(o) = &mut redacted {
            o.insert("job".into(), json!(job));
        }
        let kind = m.ext().kind(app, method);
        let description = m
            .info()
            .description
            .split(';')
            .next()
            // saturate: the first part of a split is always there
            .unwrap_or(method)
            .trim()
            .to_string();
        if let Some(s) = self.op.scope.as_mut() {
            s.method = method.to_string();
            s.kind = kind;
            s.params = redacted.to_string();
            s.description = description;
        }
        Ok(())
    }

    /// The id of this call's operation, creating its row on first use.
    pub fn audit_op_id(&mut self) -> Result<i64> {
        if let Some(id) = self.op.id {
            return Ok(id);
        }
        let scope = self.op.scope.clone().unwrap_or_else(|| OpScope {
            method: "internal".into(),
            kind: AuditKind::Other,
            title: None,
            params: "{}".into(),
            description: "Службова операція".into(),
            request_id: None,
        });
        let actor = self.actor().clone();
        let prev = last_hash(self.conn())?;
        crate::platform::write_guard::platform_write(|| {
            self.conn().execute(
            "INSERT INTO pri_core_audit_operations(at, user_id, user_name, session_id, client, method, kind, title,
                                   params, objects, prev_hash, actor_kind, request_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 0, ?10, ?11, ?12)",
            params![
                now_ts(),
                actor.user_id,
                actor.user_name,
                actor.session_id,
                actor.client,
                scope.method,
                scope.kind.code(),
                // saturate: a scope without a title is described by its description
                scope.title.as_deref().unwrap_or(&scope.description),
                scope.params,
                prev,
                actor.kind().code(),
                scope.request_id
            ],
        )
        })?;
        let id = store::last_insert_id(self.conn());
        self.op.id = Some(id);
        Ok(id)
    }

    /// Appends a record of a change of an object to the journal (and the operation of the call).
    pub fn audit_entry(&mut self, e: AuditEntry<'_>) -> Result<()> {
        self.app().declared_entity(e.entity)?;
        value_action(e.action)?;
        let op = self.audit_op_id()?;
        let user = self.actor().user_id;
        crate::platform::write_guard::platform_write(|| {
            self.conn().execute(
            "INSERT INTO pri_core_audit_entries(at, action, entity, entity_id, details, op_id, user_id, org_id,
                                   object_type, label, version, on_date)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            params![
                now_ts(),
                e.action,
                e.entity.code(),
                e.entity_id,
                e.details.to_string(),
                op,
                user,
                e.org,
                e.object_type,
                e.label,
                e.version,
                e.on_date()
            ],
        )
        })?;
        let key = (e.entity, e.entity_id.clone());
        if !self.op.entries.contains(&key) {
            self.op.entries.push(key);
        }
        if self.op.first.is_none() {
            self.op.first = Some((
                e.action.to_string(),
                e.entity.code().to_string(),
                e.label.clone(),
            ));
        }
        if self.op.org.is_none() {
            self.op.org = e.org;
        }
        Ok(())
    }

    /// Appends a record without a label (kept for older call sites): wraps
    /// [`WriteCtx::audit_entry`].
    pub fn audit(
        &mut self,
        action: &str,
        entity: impl Into<EntityKind>,
        entity_id: &str,
        details: Value,
    ) -> Result<()> {
        // saturate: an operation without a type of object has an empty one
        let object_type = details["type"].as_str().unwrap_or_default().to_string();
        self.audit_entry(AuditEntry {
            action,
            entity: entity.into(),
            entity_id: entity_id.to_string(),
            object_type,
            label: String::new(),
            org: None,
            version: None,
            details,
        })
    }

    /// Checks that every change of the call names an object kind from the registry of the app
    /// ([`crate::App::audit_entities`]); a kind from a list that no manifest names is an error of
    /// the call (its module forgot `Manifest::audit_entities`).
    pub(crate) fn check_change_entities(&self) -> Result<()> {
        for c in self.changes() {
            self.app().declared_entity_of(&c.entity)?;
            value_action(&c.action)?;
        }
        Ok(())
    }

    /// Writes generic records for the notifications of the call that do not have their own record,
    /// so a module that writes without `audit_entry` still appears in the journal. A feed-only kind
    /// gets none ([`AuditEntities::journaled`]: the files of an object write their own records on
    /// the object, and interface settings are not data).
    ///
    /// One object, one record: a change that repeats a record of the operation gets none either,
    /// whether it is the same object under another kind (`settings` of the record `setting`) or a
    /// whole of which a part is recorded (`access` of the record `user`). This is
    /// [`EntityKind::repeats`], declared by the registry, not by the writers. A change that echoes
    /// an object nobody recorded becomes the record of that object ([`EntityKind::object`]). Wholes
    /// are judged last, because a generic record of a part is a part too.
    pub(crate) fn audit_notified_changes(&mut self) -> Result<()> {
        let mut changes = Vec::new();
        for c in self.changes() {
            let entity = self.app().declared_entity_of(&c.entity)?;
            if entity.journaled() {
                changes.push((entity, c.id.clone(), c.action.clone()));
            }
        }
        changes.sort_by_key(|(entity, _, _)| entity.is_whole());
        let mut pending: Vec<(EntityKind, String, String)> = Vec::new();
        for (entity, id, action) in changes {
            let object = entity.object();
            let recorded = self
                .op
                .entries
                .iter()
                .map(|(e, i)| (*e, i.as_str()))
                .chain(pending.iter().map(|(e, i, _)| (*e, i.as_str())))
                .any(|(e, i)| (e == object && i == id) || entity.repeats(&id, e, i));
            if !recorded {
                pending.push((object, id, action));
            }
        }
        for (entity, id, action) in pending {
            let (object_type, label, org, version) = self.object_label(entity.code(), &id)?;
            self.audit_entry(AuditEntry {
                action: &action,
                entity,
                entity_id: id,
                object_type,
                label,
                org,
                version,
                details: json!({}),
            })?;
        }
        Ok(())
    }

    /// Seals the operation of the call: its number of objects, title, organization and hash. Does
    /// nothing if the call wrote no operation.
    pub fn finish_audit(&mut self) -> Result<()> {
        let Some(id) = self.op.id else {
            return Ok(());
        };
        let objects = i64::try_from(self.op.objects()).map_err(Error::internal)?;
        let title = self.op_title();
        let org = self.op.org;
        chain::seal(self.conn(), id, objects, &title, org.as_ref())?;
        self.op = OpState::default();
        Ok(())
    }

    fn op_title(&self) -> String {
        let scope = self.op.scope.as_ref();
        if let Some(t) = scope.and_then(|s| s.title.clone()) {
            return t;
        }
        // saturate: an operation outside a use case is a service operation
        let description = scope.map_or("Службова операція".to_string(), |s| {
            s.description.clone()
        });
        // One object of several records is named by its first record.
        match (&self.op.first, self.op.objects()) {
            (Some((action, entity, label)), 1) if !label.is_empty() => {
                format!("{} «{label}»", kinds::action_label(entity, action))
            }
            (_, n) if n > 1 => format!("{description} (об'єктів: {n})"),
            _ => description,
        }
    }
}

impl ReadCtx<'_> {
    /// `(object_type, label, org, version)` of an object of a notification.
    pub fn object_label(
        &self,
        entity: &str,
        id: &str,
    ) -> Result<(String, String, Option<Id>, Option<i64>)> {
        let Ok(id) = Id::parse(id) else {
            return Ok((String::new(), String::new(), None, None));
        };
        match AuditEntity::parse(entity) {
            Some(AuditEntity::Document) => Ok(match self.document_opt(&id)? {
                Some(d) => {
                    let label = self.document_label(&d);
                    (d.doc_type.clone(), label, Some(d.org), Some(d.version))
                }
                None => (String::new(), String::new(), None, None),
            }),
            Some(AuditEntity::Catalog) => Ok(match self.catalog_item_opt(&id)? {
                Some(item) => {
                    let label = self.catalog_label(&item);
                    let org = if item.catalog_type == "organization" {
                        Some(item.id)
                    } else {
                        item.org
                    };
                    (item.catalog_type.clone(), label, org, Some(item.version))
                }
                None => (String::new(), String::new(), None, None),
            }),
            Some(AuditEntity::Period | AuditEntity::Policy | AuditEntity::Organization) => Ok((
                String::new(),
                self.catalog_item_opt(&id)?
                    .map(|o| o.name)
                    // saturate: an object that is gone has no name in the journal
                    .unwrap_or_default(),
                Some(id),
                None,
            )),
            _ => Ok((String::new(), String::new(), None, None)),
        }
    }

    /// «{назва виду} {номер} від {ДД.ММ.РРРР}».
    pub fn document_label(&self, doc: &crate::document::Document) -> String {
        let label = self
            .app()
            .document_meta(&doc.doc_type)
            // saturate: a type without metadata is named by its code
            .map_or(doc.doc_type.clone(), |m| m.label.clone());
        format!(
            "{label} {} від {}",
            doc.number,
            kernel::format_date_ua(doc.date)
        )
    }

    /// «{назва довідника}: {найменування}».
    pub fn catalog_label(&self, item: &crate::catalog::CatalogItem) -> String {
        let label = self
            .app()
            .catalog_meta(&item.catalog_type)
            // saturate: a catalog without metadata is named by its code
            .map_or(item.catalog_type.clone(), |m| m.label.clone());
        format!("{label}: {}", item.name)
    }
}

/// Checks that the action of a journal record or a feed change is a list value (`UPPER_SNAKE_CASE`,
/// [`crate::codes::is_value_code`]). The journal is append-only, so a record written with any other
/// code would keep it for good.
fn value_action(action: &str) -> Result<()> {
    if crate::codes::is_value_code(action) {
        return Ok(());
    }
    Err(crate::Error::internal(format!(
        "дія «{action}» журналу змін — не код UPPER_SNAKE_CASE"
    )))
}

/// The author of the last set of the period lock of an organization: `(name, at)`;
/// `None` when it was «Система» (CLI, YAML, seeders) or unknown.
pub fn lock_author(ctx: &ReadCtx<'_>, org: &Id) -> Result<Option<(String, String)>> {
    let row: Option<(Option<Id>, String)> = ctx
        .conn()
        .prepare_cached(
            "SELECT user_id, at FROM pri_core_audit_entries
             WHERE action = 'SET_LOCK' AND entity = 'ORGANIZATION' AND entity_id = ?1
             ORDER BY id DESC LIMIT 1",
        )?
        .query_row([org.to_string()], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()?;
    match row {
        Some((Some(user), at)) if user != crate::users::SYSTEM_USER => {
            Ok(Some((ctx.user_name(Some(&user))?, at)))
        }
        _ => Ok(None),
    }
}
