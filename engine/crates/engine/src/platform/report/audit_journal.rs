//! `audit_journal`: the change journal as a report, for the generic print form (PDF) and the CSV
//! export, with the filters of `audit.operation.list`. The client screen works with
//! `audit.operation.list`; this report is for archiving and checks. It shows the labels and
//! summaries of the records, never the values of the fields (individuals' personal data stays in
//! the version history).

use serde_json::{Value, json};

use super::{Column, Drill, Report, ReportResult, ReportRow, params_object};
use crate::ctx::ReadCtx;
use crate::error::{Error, Result};
use crate::meta::{FieldMeta, ReportMeta};
use crate::rpc::usecases::audit::{AuditListInput, AuditOperationList};

/// At most this many operations in one report.
pub const MAX_ROWS: i64 = 20_000;

pub struct AuditJournal;

/// `(id, at, user_name, title, org_id, client, objects)` of an operation.
type OpLine = (i64, String, String, String, Option<String>, String, i64);

/// «змінено 2 поля; Товари: додано 1 рядок, змінено 2 рядки» of a summary.
fn summary_text(ctx: &ReadCtx<'_>, entity: &str, object_type: &str, s: &Value) -> String {
    let mut parts = Vec::new();
    if let Some(n) = s["fields"].as_i64().filter(|n| *n > 0) {
        parts.push(format!(
            "змінено {}",
            kernel::words::counted(n, ["поле", "поля", "полів"])
        ));
    }
    if let Some(t) = s["tables"].as_object() {
        let tables = match crate::audit::AuditEntity::parse(entity) {
            Some(crate::audit::AuditEntity::Document) => ctx
                .app()
                .document_meta(object_type)
                .map(|m| m.tables.clone()),
            Some(crate::audit::AuditEntity::Catalog) => ctx
                .app()
                .catalog_meta(object_type)
                .map(|m| m.tables.clone()),
            _ => None,
        }
        // saturate: an operation without an object has no name of it
        .unwrap_or_default();
        for (name, c) in t {
            let label = tables
                .iter()
                .find(|x| x.name == *name)
                // saturate: a field that the metadata does not describe keeps its own name
                .map_or(name.clone(), |x| x.label.clone());
            let mut d = Vec::new();
            for (k, done) in [
                ("added", "додано"),
                ("removed", "вилучено"),
                ("changed", "змінено"),
            ] {
                if let Some(n) = c[k].as_i64().filter(|n| *n > 0) {
                    let rows = kernel::words::counted(n, ["рядок", "рядки", "рядків"]);
                    d.push(format!("{done} {rows}"));
                }
            }
            if !d.is_empty() {
                parts.push(format!("{label}: {}", d.join(", ")));
            }
        }
    }
    if parts.is_empty() && (s.get("before").is_some() || s.get("after").is_some()) {
        parts.push("змінено значення (до/після — у журналі змін програми)".into());
    }
    parts.join("; ")
}

impl Report for AuditJournal {
    fn meta(&self) -> ReportMeta {
        ReportMeta::of("audit_journal", "Журнал змін")
            .param(FieldMeta::date("from", "Початок періоду"))
            .param(FieldMeta::date("to", "Кінець періоду"))
            .param(FieldMeta::reference("org", "Організація", "organization"))
            .param(FieldMeta::string("search", "Пошук за номером чи назвою"))
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let mut p = params_object(params)?;
        p.retain(|k, v| {
            !v.is_null() && !(v.is_string() && v.as_str() == Some("")) && k != "cursor"
        });
        p.insert("limit".into(), json!(500));
        let crate::rpc::usecases::audit::OfEntity::<AuditListInput>(input) =
            crate::usecase::validate_read_input::<AuditOperationList>(ctx.app(), Value::Object(p))?;
        let (sql, mut args) = crate::platform::audit::journal::op_filter(&input);
        args.push(rusqlite::types::Value::Integer(MAX_ROWS + 1));
        let mut stmt = ctx.conn().prepare_cached(&format!(
            "SELECT o.id, o.at, o.user_name, o.title, o.org_id, o.client, o.objects
             FROM pri_core_audit_operations o WHERE {} ORDER BY o.id DESC LIMIT ?{}",
            sql.sql_text(),
            args.len()
        ))?;
        let ops: Vec<OpLine> = stmt
            .query_map(rusqlite::params_from_iter(args), |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                    r.get(6)?,
                ))
            })?
            .collect::<rusqlite::Result<_>>()?;
        let subtitle = match (&input.from, &input.to) {
            (Some(f), Some(t)) => super::period_subtitle(**f, **t),
            (Some(f), None) => format!("з {}", kernel::format_date_ua(**f)),
            (None, Some(t)) => format!("до {}", kernel::format_date_ua(**t)),
            (None, None) => "За весь час".into(),
        };
        let mut result = ReportResult::new(
            "Журнал змін",
            subtitle,
            vec![
                Column::new("at", "Час", "string"),
                Column::new("user", "Користувач", "string"),
                Column::new("action", "Дія", "string"),
                Column::new("object", "Об'єкт", "string"),
                Column::new("org", "Організація", "string"),
                Column::new("details", "Деталі", "text"),
            ],
        );
        // A count beyond `i64` is beyond the limit too
        // saturate: a count beyond i64 is beyond the limit too.
        if i64::try_from(ops.len()).map_or(true, |n| n > MAX_ROWS) {
            return Err(Error::business(format!(
                "У журналі за цими відборами понад {MAX_ROWS} операцій: звузьте період або додайте відбір"
            )));
        }
        let mut entries_stmt = ctx.conn().prepare_cached(
            "SELECT entity, entity_id, object_type, label, details FROM pri_core_audit_entries
             WHERE op_id = ?1 ORDER BY id LIMIT 21",
        )?;
        for (id, at, user, title, org, client, objects) in ops {
            let entries: Vec<(String, String, String, String, String)> = entries_stmt
                .query_map([id], |r| {
                    Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
                })?
                .collect::<rusqlite::Result<_>>()?;
            let object = match entries.first() {
                Some((_, _, _, label, _)) if objects > 1 => format!("{label} і ще {}", objects - 1),
                Some((_, _, _, label, _)) => label.clone(),
                None => String::new(),
            };
            let details = entries
                .iter()
                .filter_map(|(e, _, t, _, d)| {
                    let d: Value = serde_json::from_str(d).ok()?;
                    // saturate: details without a summary are the summary themselves
                    let s = d.get("summary").cloned().unwrap_or(d);
                    Some(summary_text(ctx, e, t, &s)).filter(|x| !x.is_empty())
                })
                .collect::<Vec<_>>()
                .join("; ");
            // saturate(own_value): the organization the server recorded with the operation; an
            // operation without one has no name
            let org_name = match org.as_deref().and_then(|o| kernel::Id::parse(o).ok()) {
                Some(o) => ctx
                    .catalog_item_opt(&o)?
                    .map(|i| i.name)
                    // saturate: an organization that is gone has no name
                    .unwrap_or_default(),
                None => String::new(),
            };
            let user = if client.is_empty() || client == "local" {
                user
            } else {
                format!("{user} ({client})")
            };
            let mut row = ReportRow::new(0)
                .cell("at", crate::audit::diff::datetime_text(&at))
                .cell("user", user)
                .cell("action", title)
                .cell("object", object)
                .cell("org", org_name)
                .cell("details", details);
            if let Some((_, eid, _, _, _)) = entries.iter().find(|(e, ..)| e == "DOCUMENT")
                && let Ok(doc) = kernel::Id::parse(eid)
                && ctx.document_opt(&doc)?.is_some()
            {
                row.drill
                    .insert("object".into(), Drill::Document { id: doc });
            }
            result.rows.push(row);
        }
        Ok(result)
    }
}
