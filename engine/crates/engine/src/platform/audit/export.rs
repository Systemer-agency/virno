//! The journal of personal data exports.
//!
//! Типовий порядок обробки персональних даних (наказ Уповноваженого Верховної Ради України з прав
//! людини від 08.01.2014 № 1/02-14, https://zakon.rada.gov.ua/laws/show/v1_02715-14), п. 3.11: the
//! owner keeps a record of «будь-яку передачу (копіювання) персональних даних суб'єкта» and of the
//! employee who made it; an automated system records it by itself, and the record is kept «упродовж
//! одного року з моменту закінчення року, в якому було здійснено зазначені операції». The server's
//! log files are removed after 14 days and are not in the backups of a database, so the record is
//! an operation in the database's journal of changes (append-only, in the hash chain, in every
//! backup).
//!
//! A read use case that gives a file declares what it exports ([`Export`], `Receipt::File`). After
//! the read succeeds, the dispatcher resolves the object from the params of the call ([`resolve`])
//! and, when the object or the print form belongs to a module that declares personal data
//! (`Manifest::personal_data`), writes one operation of the group `personal_export` in its own
//! service transaction, outside the dry run of the read (`App::record_export`). The record names
//! who, when, the document or the report, the form, the period and the format, but never the data
//! of the file (Закон № 2297-VI ч. 3 ст. 6).

use kernel::Id;
use rusqlite::Connection;
use serde_json::{Map, Value, json};

use crate::app::App;
use crate::ctx::ReadCtx;
use crate::error::{Error, Result};

/// The group of journal operations that record personal data exports.
pub const KIND: crate::audit::AuditKind = crate::audit::AuditKind::PersonalExport;

/// The action of an export record.
pub const ACTION: &str = "EXPORT";

/// The format of an exported file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportFormat {
    Pdf,
    Xlsx,
}

impl ExportFormat {
    /// `PDF`, `XLSX`.
    pub fn code(self) -> &'static str {
        match self {
            ExportFormat::Pdf => "PDF",
            ExportFormat::Xlsx => "XLSX",
        }
    }
}

/// What the params of an exporting method refer to (each takes the param `form`, the print form).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Exported {
    /// A document: `id`.
    Document,
    /// A report: `code`, its params `params` (the organization and the period).
    Report,
    /// A catalog item: `id`.
    CatalogItem,
}

/// What a read use case returns as a file (`Receipt::File`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Export {
    pub what: Exported,
    pub format: ExportFormat,
}

impl Export {
    /// A document printed to a file of `format` (`print.document`).
    pub const fn document(format: ExportFormat) -> Self {
        Export {
            what: Exported::Document,
            format,
        }
    }

    /// A report run and saved to a file of `format` (`print.report`, `print.reportXlsx`).
    pub const fn report(format: ExportFormat) -> Self {
        Export {
            what: Exported::Report,
            format,
        }
    }

    /// An item of a catalog printed to a file of `format` (`print.catalogItem`).
    pub const fn catalog_item(format: ExportFormat) -> Self {
        Export {
            what: Exported::CatalogItem,
            format,
        }
    }
}

/// One export of personal data as the journal records it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ExportRecord {
    /// `document`, `report`, `catalog`.
    pub entity: crate::audit::EntityKind,
    pub entity_id: String,
    /// The document type, the report code, the catalog type.
    pub object_type: String,
    /// The label of the object: «Нарахування зарплати … від …», «Розрахункова відомість».
    pub label: String,
    pub org: Option<Id>,
    /// The title of the operation: «Вивантажено XLSX: Розрахункова відомість, 01.10.2026–31.10.2026».
    pub title: String,
    /// `{format, form?, period?}`: no value of the file.
    pub details: Value,
}

/// Whether the module `module` declares personal data (`Manifest::personal_data`).
pub(crate) fn personal_module(app: &App, module: &str) -> bool {
    !module.is_empty()
        && app
            .manifests
            .iter()
            .any(|m| m.code == module && m.personal_data.is_some())
}

/// The record of the export `export` of a call with `params` if what it exported (the object or the
/// print form) carries personal data; `None` otherwise.
pub(crate) fn resolve(
    app: &App,
    conn: &Connection,
    export: &Export,
    params: &Value,
) -> Result<Option<ExportRecord>> {
    let ctx = ReadCtx::new(app, conn);
    let form = params
        .get("form")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|f| !f.is_empty())
        .and_then(|code| app.print_form_metas().find(|f| f.code == code));
    let form_personal = form.is_some_and(|f| personal_module(app, &f.module));
    // The params were checked by the method that has just run: an id is an id.
    let id = || -> Result<Option<Id>> {
        params
            .get("id")
            .and_then(Value::as_str)
            .map(|s| Id::parse(s.trim()).map_err(Error::internal))
            .transpose()
    };
    let found = match export.what {
        Exported::Document => match id()? {
            Some(id) => ctx.document_opt(&id)?.map(|doc| {
                let personal = app
                    .document_meta(&doc.doc_type)
                    .is_some_and(|m| personal_module(app, m.module()));
                (
                    personal,
                    Found {
                        entity: crate::audit::AuditEntity::Document.into(),
                        entity_id: id.to_string(),
                        label: ctx.document_label(&doc),
                        object_type: doc.doc_type,
                        org: Some(doc.org),
                        period: None,
                    },
                )
            }),
            None => None,
        },
        Exported::Report => {
            let Some(code) = params.get("code").and_then(Value::as_str) else {
                return Ok(None);
            };
            let (org, period) = match params.get("params") {
                Some(p) => (org_of(p), period_of(p)),
                None => (None, None),
            };
            app.report_meta(code).map(|meta| {
                (
                    personal_module(app, meta.module()),
                    Found {
                        entity: crate::audit::AuditEntity::Report.into(),
                        entity_id: code.to_string(),
                        label: meta.label.clone(),
                        object_type: code.to_string(),
                        org,
                        period,
                    },
                )
            })
        }
        Exported::CatalogItem => match id()? {
            Some(id) => ctx.catalog_item_opt(&id)?.map(|item| {
                let personal = app
                    .catalog_meta(&item.catalog_type)
                    .is_some_and(|m| personal_module(app, m.module()));
                (
                    personal,
                    Found {
                        entity: crate::audit::AuditEntity::Catalog.into(),
                        entity_id: id.to_string(),
                        label: ctx.catalog_label(&item),
                        object_type: item.catalog_type.clone(),
                        org: item.org,
                        period: None,
                    },
                )
            }),
            None => None,
        },
    };
    let Some((object_personal, found)) = found else {
        return Ok(None);
    };
    if !object_personal && !form_personal {
        return Ok(None);
    }
    let format = export.format.code();
    let mut details = Map::new();
    details.insert("format".into(), json!(format));
    if let Some(f) = form {
        details.insert("form".into(), json!(f.code));
    }
    let mut title = format!("Вивантажено {format}: {}", found.label);
    if let Some(period) = &found.period {
        title.push_str(&format!(", {period}"));
        details.insert("period".into(), json!(period));
    }
    if let Some(f) = form {
        title.push_str(&format!(" (форма «{}»)", f.label));
    }
    Ok(Some(ExportRecord {
        entity: found.entity,
        entity_id: found.entity_id,
        object_type: found.object_type,
        label: found.label,
        org: found.org,
        title,
        details: Value::Object(details),
    }))
}

/// The object of an export before the personal data check.
struct Found {
    entity: crate::audit::EntityKind,
    entity_id: String,
    object_type: String,
    label: String,
    org: Option<Id>,
    period: Option<String>,
}

/// The organization in a report's params (`org`, `organization`).
fn org_of(params: &Value) -> Option<Id> {
    ["org", "organization"]
        .into_iter()
        .filter_map(|k| params.get(k).and_then(Value::as_str))
        // saturate(own_value): the params the server recorded with the operation, checked when it
        // ran; a text that is no id names no organization of the record
        .find_map(|s| Id::parse(s.trim()).ok())
}

/// The period in a report's params, in words: «01.10.2026–31.10.2026», «на 31.10.2026», «рік 2026,
/// квартал 3»; `None` if the params name no period.
fn period_of(params: &Value) -> Option<String> {
    let text = |key: &str| -> Option<String> {
        match params.get(key)? {
            Value::String(s) if !s.trim().is_empty() => Some(date_ua(s.trim())),
            Value::Number(n) => Some(n.to_string()),
            Value::String(_)
            | Value::Null
            | Value::Bool(_)
            | Value::Array(_)
            | Value::Object(_) => None,
        }
    };
    match (text("from"), text("to"), text("date")) {
        (Some(from), Some(to), _) => return Some(format!("{from}–{to}")),
        (_, Some(to), _) => return Some(format!("на {to}")),
        (_, _, Some(date)) => return Some(format!("на {date}")),
        _ => {}
    }
    let parts: Vec<String> = [
        ("period", "період"),
        ("year", "рік"),
        ("quarter", "квартал"),
        ("month", "місяць"),
    ]
    .into_iter()
    .filter_map(|(key, word)| text(key).map(|v| format!("{word} {v}")))
    .collect();
    (!parts.is_empty()).then(|| parts.join(", "))
}

/// `2026-10-31` → `31.10.2026`; any other text as it is.
fn date_ua(text: &str) -> String {
    chrono::NaiveDate::parse_from_str(text, "%Y-%m-%d")
        .map_or_else(|_| text.to_string(), kernel::format_date_ua)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_period_of_a_report_in_words() {
        assert_eq!(
            period_of(&json!({"from": "2026-10-01", "to": "2026-10-31"})).as_deref(),
            Some("01.10.2026–31.10.2026")
        );
        assert_eq!(
            period_of(&json!({"date": "2026-10-31"})).as_deref(),
            Some("на 31.10.2026")
        );
        assert_eq!(
            period_of(&json!({"year": 2026, "quarter": 3})).as_deref(),
            Some("рік 2026, квартал 3")
        );
        assert_eq!(
            period_of(&json!({"period": "2026-10"})).as_deref(),
            Some("період 2026-10")
        );
        assert_eq!(period_of(&json!({"employee": "x"})), None);
    }
}
