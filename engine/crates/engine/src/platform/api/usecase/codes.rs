//! Params whose values are model codes (`doc.new {type}`, `doc.list {types}`,
//! `catalog.list {type}`, `report.run {code}`). An unknown code is a validation error of the field
//! (1001) that names the nearest codes and the method that lists them (`x-valuesFrom`), not a bare
//! «not found».

use serde_json::json;

use crate::app::App;
use crate::error::{Error, FieldError, Result};
use crate::platform::api::openrpc::discovery::suggestions;

/// The kind of a model code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CodeKind {
    DocumentType,
    CatalogType,
    Report,
}

impl CodeKind {
    /// The method that lists the codes (`x-valuesFrom`).
    pub fn source(self) -> &'static str {
        match self {
            CodeKind::DocumentType => "meta.documentTypes",
            CodeKind::CatalogType => "meta.catalogTypes",
            CodeKind::Report => "meta.reports",
        }
    }

    fn what(self) -> &'static str {
        match self {
            CodeKind::DocumentType => "Невідомий тип документа",
            CodeKind::CatalogType => "Невідомий тип довідника",
            CodeKind::Report => "Невідомий звіт",
        }
    }

    fn codes(self, app: &App) -> Vec<&str> {
        match self {
            CodeKind::DocumentType => app.document_metas().map(|m| m.code.as_str()).collect(),
            CodeKind::CatalogType => app.catalog_metas().map(|m| m.code.as_str()).collect(),
            CodeKind::Report => app.report_metas().map(|m| m.code.as_str()).collect(),
        }
    }
}

/// The message of an unknown `code` in `field`, or `None` when the code is known.
pub fn unknown(app: &App, kind: CodeKind, field: &str, code: &str) -> Option<FieldError> {
    let codes = kind.codes(app);
    if codes.contains(&code) {
        return None;
    }
    let near = suggestions(code, codes.into_iter());
    let hint = if near.is_empty() {
        String::new()
    } else {
        format!(". Схожі: {}", near.join(", "))
    };
    let mut e = FieldError::new(
        field,
        format!(
            "{} «{code}»{hint}. Перелік кодів — {}",
            kind.what(),
            kind.source()
        ),
    );
    e.code = Some("UNKNOWN_CODE".into());
    e.params = Some(json!({"suggestions": near, "valuesFrom": kind.source()}));
    Some(e)
}

/// 1001 when `code` (the value of the param `field`) is not a code of the model.
pub fn check(app: &App, kind: CodeKind, field: &str, code: &str) -> Result<()> {
    match unknown(app, kind, field, code) {
        Some(e) => Err(Error::Validation { messages: vec![e] }),
        None => Ok(()),
    }
}

/// [`check`] for a list of codes: reports all unknown codes together (`types[1]`).
pub fn check_all<'a>(
    app: &App,
    kind: CodeKind,
    field: &str,
    codes: impl IntoIterator<Item = &'a str>,
) -> Result<()> {
    let messages: Vec<FieldError> = codes
        .into_iter()
        .enumerate()
        .filter_map(|(i, c)| unknown(app, kind, &format!("{field}[{i}]"), c))
        .collect();
    Error::check(messages)
}
