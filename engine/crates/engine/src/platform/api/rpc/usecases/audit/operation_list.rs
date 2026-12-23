//! `audit.operation.list {from?, to?, users?, kinds?, entity?, objectType?, entityId?, org?,
//! actorKind?, search?, cursor?, limit?}` — journal operations, newest first, paged by a cursor:
//! pass `nextCursor` (an id) to get the next page.

use schemars::JsonSchema;
use serde::Serialize;
use serde_json::Value;

use crate::ctx::ReadCtx;
use crate::error::Result;
use crate::usecase::Query;
use kernel::count::len_i64;

use crate::audit::kinds::AuditKind;
use crate::ctx::ActorKind;

crate::input! {
    #[derive(Debug)]
    pub struct AuditListInput {
        from: "date",
        to: "date",
        users: {"list_of": "uuid"},
        kinds: {"list_of": {"one_of": AuditKind}},
        entity: ["trim", "string"],
        objectType: ["trim", "string"],
        entityId: ["trim", "string"],
        org: "uuid",
        actorKind: {"one_of": ActorKind},
        search: ["trim", "string", {"max_length": 100}],
        cursor: "positive_integer",
        limit: ["positive_integer", {"max_number": 500}],
    }
}

/// A page of journal operations, newest first.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AuditOperationPage {
    pub items: Vec<super::AuditOperation>,
    /// The `cursor` of the next page; `None` if this is the last one.
    pub next_cursor: Option<i64>,
}

pub struct AuditOperationList;

/// Access to `audit.operation.list`: the operations of one object (`entity` with `entityId`) need
/// the same rights as its history ([`super::object_history_access`]); any other selection is the
/// journal of the whole database and needs `special:audit`.
fn scope_access(
    ctx: &ReadCtx<'_>,
    params: &Value,
) -> Result<Vec<crate::platform::access::PermCode>> {
    let text = |k: &str| {
        params
            .get(k)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
    };
    match (text("entity"), text("entityId")) {
        (Some(entity), Some(id)) => super::object_history_access(ctx, entity, id),
        _ => Ok(vec![crate::platform::access::PermCode::special(
            crate::platform::access::AUDIT.code(),
        )]),
    }
}

impl Query for AuditOperationList {
    const NAME: &'static str = "audit.operation.list";
    /// The operations of one object need what its history needs; the whole journal needs `audit`.
    const ACCESS: crate::usecase::Access = crate::usecase::Access::resolve(scope_access);
    const DESCRIPTION: &'static str = "Журнал змін: операції з фільтрами, від новіших";
    const PAGING: Option<crate::usecase::Paging> = Some(crate::usecase::Paging::Cursor {
        param: "cursor",
        next: "nextCursor",
        limit_max: Some(500),
    });
    const LABELS: &'static [(&'static str, &'static str)] = super::LABELS;
    const HINTS: &'static [(&'static str, &'static str)] = &[(
        "search",
        "Текст у назві операції чи об'єкта; регістр і вид апострофа (ʼ, ’, ') не важать, «%» і «_» — буквально",
    )];
    type Speed = crate::usecase::Fast;
    type Input = super::OfEntity<AuditListInput>;
    type Output = AuditOperationPage;

    fn result_schema() -> Option<Value> {
        crate::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(
        &self,
        input: super::OfEntity<AuditListInput>,
        ctx: &dyn crate::InteractiveReads,
    ) -> Result<AuditOperationPage> {
        let super::OfEntity(input) = input;
        // saturate: an optional parameter: the default size of a page
        let limit = input.limit.unwrap_or(100);
        let mut items = Vec::new();
        let mut next_cursor = None;
        ctx.journal_operations(&input, input.cursor, limit + 1, &mut |r| {
            if len_i64(items.len()) == limit {
                next_cursor = items.last().map(|op: &super::AuditOperation| op.id);
                return Ok(false);
            }
            items.push(super::op_of(ctx, r, Some(20))?);
            Ok(true)
        })?;
        Ok(AuditOperationPage { items, next_cursor })
    }
}
