//! The XLSX template of the canonical sheets (`migration.template.get`): one sheet per kind with
//! the first header of every field of `dict/columns.yaml`, which is exactly what the recognition
//! reads. Each header has a note saying whether the column is required, the format of its values
//! and the note of the field: the same text as the «Структура файлів» section of the help page
//! (`help.rs`).

use base64::Engine as _;
use engine::prelude::*;
use rust_xlsxwriter::{Format, Note, Workbook};

use crate::dict::dict;

/// MIME type of the workbook.
pub const CONTENT_TYPE: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet";

/// A file for the client to save.
#[derive(Debug, Clone, serde::Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "MigrationTemplateFile")]
pub struct TemplateFile {
    pub file_name: String,
    pub content_type: String,
    #[schemars(with = "engine::usecase::refs::File")]
    pub base64: String,
}

/// Returns the template with the given kinds (all of them if empty) as
/// `{fileName, contentType, base64}`.
pub fn workbook(kinds: &[String]) -> Result<TemplateFile> {
    let d = dict();
    let mut wb = Workbook::new();
    let bold = Format::new().set_bold();
    let err = |e: rust_xlsxwriter::XlsxError| Error::internal(format!("XLSX: {e}"));
    for (kind, def) in &d.kinds {
        if !kinds.is_empty() && !kinds.contains(kind) {
            continue;
        }
        let ws = wb.add_worksheet();
        ws.set_name(def.label.chars().take(31).collect::<String>())
            .map_err(err)?;
        for (col, (field_code, field)) in def.fields.iter().enumerate() {
            let col = u16::try_from(col).map_err(|e| Error::internal(e.to_string()))?;
            let header = field
                .headers
                .first()
                .cloned()
                .unwrap_or_else(|| field.label.clone());
            ws.write_string_with_format(0, col, header, &bold)
                .map_err(err)?;
            let hint = crate::help::field_hint(def, field_code);
            if !hint.is_empty() {
                let note = Note::new(hint)
                    .add_author_prefix(false)
                    .set_width(360)
                    .set_height(140);
                ws.insert_note(0, col, &note).map_err(err)?;
            }
            ws.set_column_width(col, 24u16).map_err(err)?;
        }
        ws.set_freeze_panes(1, 0).map_err(err)?;
    }
    let bytes = wb.save_to_buffer().map_err(err)?;
    Ok(TemplateFile {
        file_name: "Перенесення з BAS — шаблон.xlsx".into(),
        content_type: CONTENT_TYPE.into(),
        base64: base64::engine::general_purpose::STANDARD.encode(bytes),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_template_is_recognized_by_the_reader() {
        let v = workbook(&["counterparties".to_string(), "balances".to_string()]).unwrap();
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(&v.base64)
            .unwrap();
        let wb = crate::read::read_file("t.xlsx", &bytes).unwrap();
        assert_eq!(wb.sheets.len(), 2);
        let s = crate::sheet::recognize(0, "t.xlsx", 0, &wb.sheets[0], None);
        assert_eq!(
            s.kind,
            Some(crate::sheet::fields::SheetKind::Counterparties)
        );
        let s = crate::sheet::recognize(0, "t.xlsx", 1, &wb.sheets[1], None);
        assert_eq!(s.kind, Some(crate::sheet::fields::SheetKind::Balances));
    }

    /// Every header has a note saying what it takes, and the notes do not disturb the reading of
    /// the file.
    #[test]
    fn the_headers_have_notes() {
        let v = workbook(&["balances".to_string()]).unwrap();
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(&v.base64)
            .unwrap();
        let mut zip =
            engine::platform::zip::read_zip(&bytes, engine::platform::zip::Limits::XLSX).unwrap();
        let xml = String::from_utf8(zip.part("xl/comments1.xml").unwrap().unwrap()).unwrap();
        assert!(
            xml.contains("Обов&apos;язкова") || xml.contains("Обов'язкова"),
            "{xml}"
        );
        assert!(xml.contains("кількісних рахунків"), "{xml}");
        let d = dict();
        let hint = crate::help::field_hint(&d.kinds["employees"], "hireDate");
        assert!(
            hint.starts_with("Необов'язкова. Формат: дата — ДД.ММ.РРРР"),
            "{hint}"
        );
    }
}
