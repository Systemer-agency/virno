//! The reads of the journal of changes for its methods (`audit.*`) and the report «Журнал змін».
//! The journal's SQL lives here, in the platform, and a use case only maps the rows it gets (no raw
//! SQL in a use case). Each read goes through a journal index (`id`, `op_id`, `entity, entity_id`)
//! and stops at its limit.

use rusqlite::Row;

use crate::codes::CodeEnum;
use crate::ctx::ReadCtx;
use crate::error::Result;
use crate::platform::sql::Sql;
use crate::rpc::usecases::audit::AuditListInput;

/// The columns of `pri_core_audit_entries` read by `entry_of` of the use cases (`audit::entry_of`).
pub(crate) const ENTRY_COLS: &str = "l.id, l.action, l.entity, l.entity_id, l.object_type, l.label, l.version, l.details, l.at, l.user_id, l.op_id";

/// The columns of `pri_core_audit_operations` read by `op_of` of the use cases (`audit::op_of`).
pub(crate) const OP_COLS: &str = "o.id, o.at, o.user_id, o.user_name, o.kind, o.method, o.title, o.org_id, o.client, o.objects, o.params, o.session_id, o.actor_kind, o.request_id";

/// `WHERE` of the operations and its params for the filters of `audit.operation.list` / `audit_journal`.
pub(crate) fn op_filter(input: &AuditListInput) -> (Sql, Vec<rusqlite::types::Value>) {
    use rusqlite::types::Value as V;
    let mut conds: Vec<String> = Vec::new();
    let mut p: Vec<V> = Vec::new();
    if let Some(from) = &input.from {
        p.push(V::Text(crate::rpc::usecases::audit::local_day_start(
            **from,
        )));
        conds.push(format!("o.at >= ?{}", p.len()));
    }
    if let Some(to) = &input.to {
        // saturate: the last day of the calendar has no next day, so its own day bounds it
        let next = to.succ_opt().unwrap_or(**to);
        p.push(V::Text(crate::rpc::usecases::audit::local_day_start(next)));
        conds.push(format!("o.at < ?{}", p.len()));
    }
    if let Some(users) = input.users.as_ref().filter(|u| !u.is_empty()) {
        let mut marks = Vec::new();
        for u in users.iter().flatten() {
            p.push(V::Text(u.to_string()));
            marks.push(format!("?{}", p.len()));
        }
        conds.push(format!("o.user_id IN ({})", marks.join(", ")));
    }
    if let Some(kind) = &input.actor_kind {
        p.push(V::Text(kind.get().sql().to_string()));
        conds.push(format!("o.actor_kind = ?{}", p.len()));
    }
    if let Some(kinds) = input.kinds.as_ref().filter(|k| !k.is_empty()) {
        let mut marks = Vec::new();
        for k in kinds.iter().flatten() {
            p.push(V::Text(k.get().code().to_string()));
            marks.push(format!("?{}", p.len()));
        }
        conds.push(format!("o.kind IN ({})", marks.join(", ")));
    }
    let mut entry_conds = Vec::new();
    if let Some(e) = input.entity.as_ref().filter(|e| !e.is_empty()) {
        p.push(V::Text(e.clone()));
        entry_conds.push(format!("l.entity = ?{}", p.len()));
    }
    if let Some(t) = input.object_type.as_ref().filter(|t| !t.is_empty()) {
        p.push(V::Text(t.clone()));
        entry_conds.push(format!("l.object_type = ?{}", p.len()));
    }
    if let Some(id) = input.entity_id.as_ref().filter(|t| !t.is_empty()) {
        p.push(V::Text(id.to_lowercase()));
        entry_conds.push(format!("lower(l.entity_id) = ?{}", p.len()));
    }
    if !entry_conds.is_empty() {
        conds.push(format!(
            "EXISTS (SELECT 1 FROM pri_core_audit_entries l WHERE l.op_id = o.id AND {})",
            entry_conds.join(" AND ")
        ));
    }
    if let Some(org) = &input.org {
        p.push(V::Text(org.to_string()));
        let n = p.len();
        conds.push(format!(
            "(o.org_id = ?{n} OR EXISTS (SELECT 1 FROM pri_core_audit_entries l WHERE l.op_id = o.id AND l.org_id = ?{n}))"
        ));
    }
    if let Some(s) = input.search.as_ref().filter(|s| !s.is_empty()) {
        p.push(V::Text(kernel::search::like_contains(s)));
        let n = p.len();
        conds.push(format!(
            "(usearch(o.title) LIKE ?{n} ESCAPE '\\' OR EXISTS (SELECT 1 FROM pri_core_audit_entries l
               WHERE l.op_id = o.id AND usearch(l.label) LIKE ?{n} ESCAPE '\\'))"
        ));
    }
    let sql = if conds.is_empty() {
        Sql::lit("1 = 1")
    } else {
        crate::sql!("{}", conds.join(" AND "))
    };
    (sql, p)
}

/// What a read of the journal calls for each row: `false` stops the read.
pub(crate) type EachRow<'f> = &'f mut dyn FnMut(&Row<'_>) -> Result<bool>;

fn each_row(mut rows: rusqlite::Rows<'_>, each: EachRow<'_>) -> Result<()> {
    while let Some(r) = rows.next()? {
        if !each(r)? {
            break;
        }
    }
    Ok(())
}

impl ReadCtx<'_> {
    /// The records of an operation in order, at most `limit` (`-1` for all), with the
    /// [`ENTRY_COLS`] columns.
    pub(crate) fn journal_op_entries(&self, op: i64, limit: i64, each: EachRow<'_>) -> Result<()> {
        let mut stmt = self.conn().prepare_cached(&format!(
            "SELECT {ENTRY_COLS} FROM pri_core_audit_entries l WHERE l.op_id = ?1 ORDER BY l.id LIMIT ?2"
        ))?;
        each_row(stmt.query(rusqlite::params![op, limit])?, each)
    }

    /// How many records an operation has.
    pub(crate) fn journal_op_entry_count(&self, op: i64) -> Result<i64> {
        Ok(self
            .conn()
            .prepare_cached("SELECT COUNT(*) FROM pri_core_audit_entries WHERE op_id = ?1")?
            .query_row([op], |r| r.get(0))?)
    }

    /// An object's history, newest first, below `cursor`, at most `limit` rows: the [`ENTRY_COLS`]
    /// columns, then `user_name`, `title` and `actor_kind` of the operation. It includes the
    /// records of every kind of the same object ([`crate::audit::EntityKind::identity`]): the
    /// history of an organization's card (`catalog` X) shows its policy and lock date
    /// (`organization` X), and vice versa.
    pub(crate) fn journal_entity_history(
        &self,
        entity: &str,
        entity_id: &str,
        cursor: Option<i64>,
        limit: i64,
        each: EachRow<'_>,
    ) -> Result<()> {
        let kinds: Vec<&str> = match self.app().audit_entity(entity) {
            Some(kind) => self
                .app()
                .audit_entities()
                .filter(|k| k.identity() == kind.identity())
                .map(|k| k.code())
                .collect(),
            // A kind outside the registry (the input rejects it) gets only its own records.
            None => vec![entity],
        };
        let mut stmt = self.conn().prepare_cached(&format!(
            "SELECT {ENTRY_COLS}, o.user_name, o.title, o.actor_kind FROM pri_core_audit_entries l JOIN pri_core_audit_operations o ON o.id = l.op_id
             WHERE l.entity IN {} AND lower(l.entity_id) = ?2 AND (?3 IS NULL OR l.id < ?3)
             ORDER BY l.id DESC LIMIT ?4",
            crate::platform::sql::json_list(1)
        ))?;
        each_row(
            stmt.query(rusqlite::params![
                serde_json::to_string(&kinds).map_err(crate::Error::internal)?,
                entity_id.to_lowercase(),
                cursor,
                limit
            ])?,
            each,
        )
    }

    /// One operation by id, with the [`OP_COLS`] columns (no row if there is none).
    pub(crate) fn journal_operation(&self, id: i64, each: EachRow<'_>) -> Result<()> {
        let mut stmt = self.conn().prepare_cached(&format!(
            "SELECT {OP_COLS} FROM pri_core_audit_operations o WHERE o.id = ?1"
        ))?;
        each_row(stmt.query([id])?, each)
    }

    /// The operations matching the filters of `audit.operation.list`, newest first, below `cursor`,
    /// at most `limit` rows, with the [`OP_COLS`] columns.
    pub(crate) fn journal_operations(
        &self,
        input: &AuditListInput,
        cursor: Option<i64>,
        limit: i64,
        each: EachRow<'_>,
    ) -> Result<()> {
        let (mut sql, mut p) = op_filter(input);
        if let Some(c) = cursor {
            p.push(rusqlite::types::Value::Integer(c));
            sql = crate::sql!("{} AND o.id < ?{}", sql.sql_text(), p.len());
        }
        p.push(rusqlite::types::Value::Integer(limit));
        let mut stmt = self.conn().prepare_cached(&format!(
            "SELECT {OP_COLS} FROM pri_core_audit_operations o WHERE {} ORDER BY o.id DESC LIMIT ?{}",
            sql.sql_text(),
            p.len()
        ))?;
        each_row(stmt.query(rusqlite::params_from_iter(p))?, each)
    }
}

/// The size of the journal and of the version histories (`audit.stats.get`).
#[derive(Debug, Clone)]
pub(crate) struct JournalVolume {
    pub ops: i64,
    pub entries: i64,
    pub doc_versions: i64,
    pub catalog_versions: i64,
    pub oldest_at: Option<String>,
    pub db_bytes: i64,
}

impl ReadCtx<'_> {
    /// The size of the journal, the version histories and the database file: counts of whole tables
    /// (a computation, `audit.stats.get`).
    pub(crate) fn journal_volume(&self) -> Result<JournalVolume> {
        let count =
            |sql: &str| -> Result<i64> { Ok(self.conn().query_row(sql, [], |r| r.get(0))?) };
        Ok(JournalVolume {
            ops: count("SELECT COUNT(*) FROM pri_core_audit_operations")?,
            entries: count("SELECT COUNT(*) FROM pri_core_audit_entries")?,
            doc_versions: count("SELECT COUNT(*) FROM pri_core_document_versions")?,
            catalog_versions: count("SELECT COUNT(*) FROM pri_core_catalog_versions")?,
            oldest_at: self
                .conn()
                .prepare_cached("SELECT MIN(at) FROM pri_core_audit_operations")?
                .query_row([], |r| r.get(0))?,
            db_bytes: store::database_bytes(self.conn())?,
        })
    }

    /// Checks the journal's chain from `from_id`, at most `limit` records
    /// ([`crate::platform::audit::chain::verify`]).
    pub(crate) fn journal_chain_verify(
        &self,
        from_id: Option<i64>,
        limit: i64,
    ) -> Result<crate::platform::audit::chain::Verify> {
        crate::platform::audit::chain::verify(self.conn(), from_id, limit)
    }
}
