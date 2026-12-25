//! `audit.entry.list {entity, entityId, cursor?, limit?}` returns one object's records, newest
//! first (parameters, the policy, periods, users, any document or catalog item, and the exports of
//! a report with personal data).

use schemars::JsonSchema;
use serde::Serialize;
use serde_json::Value;

use crate::ctx::ReadCtx;
use crate::error::Result;
use crate::usecase::Query;
use kernel::count::len_i64;

crate::input! {
    #[derive(Debug)]
    pub struct AuditEntityHistoryInput {
        entity: ["trim", "required", "string"],
        entityId: ["trim", "required", "string"],
        cursor: "positive_integer",
        limit: ["positive_integer", {"max_number": 500}],
    }
}

/// A record in one object's history: the record with its operation.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AuditHistoryEntry {
    #[serde(flatten)]
    pub entry: super::AuditEntry,
    /// UTC moment of the operation.
    pub at: String,
    pub user: super::AuditUser,
    pub op_id: i64,
    pub op_title: String,
}

/// A page of one object's history, newest first.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AuditHistoryPage {
    pub items: Vec<AuditHistoryEntry>,
    /// `cursor` of the next page; `None` on the last page.
    pub next_cursor: Option<i64>,
}

pub struct AuditEntryList;

/// `audit.entry.list`: the permissions for the history of object `{entity, entityId}`
/// ([`super::object_history_access`]).
fn entity_access(
    ctx: &ReadCtx<'_>,
    params: &Value,
) -> Result<Vec<crate::platform::access::PermCode>> {
    let text = |k: &str| crate::platform::api::access::check::text_param(params, k);
    match (text("entity")?, text("entityId")?) {
        (Some(entity), Some(id)) => super::object_history_access(ctx, entity, id),
        // No object: the validation of the input answers 1001.
        _ => Ok(Vec::new()),
    }
}

impl Query for AuditEntryList {
    const NAME: &'static str = "audit.entry.list";
    /// The history of one object: `READ` of a document or a catalog item, `audit` for the other
    /// entities, nothing for a norm.
    const ACCESS: crate::usecase::Access = crate::usecase::Access::resolve(entity_access);
    const DESCRIPTION: &'static str = "Історія змін одного об'єкта з журналу, від новіших";
    const PAGING: Option<crate::usecase::Paging> = Some(crate::usecase::Paging::Cursor {
        param: "cursor",
        next: "nextCursor",
        limit_max: Some(500),
    });
    const LABELS: &'static [(&'static str, &'static str)] = super::LABELS;
    type Speed = crate::usecase::Fast;
    type Input = super::OfEntity<AuditEntityHistoryInput>;
    type Output = AuditHistoryPage;

    fn result_schema() -> Option<Value> {
        crate::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(
        &self,
        input: super::OfEntity<AuditEntityHistoryInput>,
        ctx: &dyn crate::InteractiveReads,
    ) -> Result<AuditHistoryPage> {
        let super::OfEntity(input) = input;
        // saturate: an optional parameter: the default size of a page
        let limit = input.limit.unwrap_or(100);
        let mut items: Vec<AuditHistoryEntry> = Vec::new();
        let mut next_cursor = None;
        ctx.journal_entity_history(
            &input.entity,
            &input.entity_id,
            input.cursor,
            limit + 1,
            &mut |r| {
                if len_i64(items.len()) == limit {
                    next_cursor = items.last().map(|e: &AuditHistoryEntry| e.entry.id);
                    return Ok(false);
                }
                let entry = super::entry_of(ctx, r, true)?;
                let user_id: Option<String> = r.get(9)?;
                let user_name: String = r.get(11)?;
                let actor_kind: String = r.get(13)?;
                items.push(AuditHistoryEntry {
                    entry,
                    at: r.get::<_, String>(8)?,
                    user: super::op_user(
                        ctx,
                        // saturate: an entry without a user is of the system (an empty id)
                        user_id.as_deref().unwrap_or_default(),
                        &user_name,
                        &actor_kind,
                    )?,
                    op_id: r.get::<_, i64>(10)?,
                    op_title: r.get::<_, String>(12)?,
                });
                Ok(true)
            },
        )?;
        Ok(AuditHistoryPage { items, next_cursor })
    }
}
