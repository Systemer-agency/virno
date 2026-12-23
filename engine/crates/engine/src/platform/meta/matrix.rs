//! The shape `MATRIX` of a table part: the rows are the cells of a matrix `rowsBy` × `colsBy` (the
//! timesheet: employees × days, the cell is the П-5 code with its hours). Besides the fields of the
//! cells, the metadata declares what the grid shows around them (the columns of a row beside its
//! name, the totals of a row, the attributes of a column such as the norm of a day, the bold value,
//! the tone of a value), and the document type supplies their values with the document
//! ([`MatrixInfo`], `DocumentType::matrix_info`). The grid is the client's generic grid, and the
//! figures come from the server (no client accounting).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::FieldMeta;
use crate::error::{Error, Result};
use crate::platform::meta::fields::Row;

// A table whose rows are the cells of a matrix.
/// Matrix of a table.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct MatrixShape {
    // The row field whose values are the rows of the matrix (`employee`).
    /// Rows field.
    pub rows_by: String,
    // The row field whose values are the columns (`date`).
    /// Columns field.
    pub cols_by: String,
    // The field shown in the cell (`code`).
    /// Cell field.
    pub value: String,
    // Other fields of the cell, shown or edited with the value (`hours`).
    /// Other cell fields.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub details: Vec<String>,
    // The header field whose value spans the columns: a month (`period`) → its days; if absent, the
    // columns are the values present in the rows.
    /// Header field of the columns.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cols_from: Option<String>,
    // A cell may hold several rows (several codes of one day); otherwise at most one.
    /// Several rows per cell.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub multiple: bool,
    // The attributes of a row shown as fixed columns beside its name («Таб. №» of the employee);
    // their values are the document's `matrixInfo.<table>.rowInfo`.
    /// Columns of a row.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub row_columns: Vec<FieldMeta>,
    // The totals of a row the server computes (worked days, hours, absences), shown after the
    // columns; their values are `matrixInfo.<table>.rowInfo` of the document.
    /// Totals of a row.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub row_totals: Vec<FieldMeta>,
    // The attributes of a column (the norm of the day, a working day, a holiday); their values are
    // `matrixInfo.<table>.colInfo` of the document.
    /// Attributes of a column.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub col_attributes: Vec<FieldMeta>,
    // A boolean field of the cell; if `true`, the value is shown in bold (a mark changed by hand).
    /// Bold value flag.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub emphasis: Option<String>,
    // The tone of a value of `value` (`{"В": "INFO"}`: an absence); a value without one has no
    // special tone.
    /// Tones of values.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub value_tones: BTreeMap<String, ValueTone>,
    // The table part of the same form whose rows are the rows of the matrix by the same field
    // `rows_by` («Працівники» of the timesheet): deleting a row of the matrix in the client (Del on
    // whole rows) also deletes its row there, in one change.
    /// Table of the rows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rows_table: Option<String>,
}

// The tone the client shows a value with, one of the design system tones (the client's
// `StatusTone`): SUCCESS (done, in balance), WARNING (needs attention, does not block), ERROR
// (failed, blocks), INFO (a neutral mark worth noticing, such as an absence in the timesheet),
// NEUTRAL (no meaning of its own).
/// Tone of a value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ValueTone {
    Success,
    Warning,
    Error,
    Info,
    Neutral,
}

impl MatrixShape {
    /// `rowsBy` × `colsBy` → `value`.
    pub fn new(rows_by: &str, cols_by: &str, value: &str) -> Self {
        MatrixShape {
            rows_by: rows_by.to_string(),
            cols_by: cols_by.to_string(),
            value: value.to_string(),
            details: Vec::new(),
            cols_from: None,
            multiple: false,
            row_columns: Vec::new(),
            row_totals: Vec::new(),
            col_attributes: Vec::new(),
            emphasis: None,
            value_tones: BTreeMap::new(),
            rows_table: None,
        }
    }

    /// Other fields of the cell (see [`MatrixShape::details`]).
    pub fn details(mut self, fields: &[&str]) -> Self {
        self.details = fields.iter().map(|f| f.to_string()).collect();
        self
    }

    /// The header field that spans the columns (see [`MatrixShape::cols_from`]).
    pub fn cols_from(mut self, field: &str) -> Self {
        self.cols_from = Some(field.to_string());
        self
    }

    /// A cell may hold several rows (see [`MatrixShape::multiple`]).
    pub fn multiple(mut self) -> Self {
        self.multiple = true;
        self
    }

    /// The fixed columns of a row (see [`MatrixShape::row_columns`]).
    pub fn row_columns(mut self, fields: Vec<FieldMeta>) -> Self {
        self.row_columns = fields;
        self
    }

    /// The totals of a row (see [`MatrixShape::row_totals`]).
    pub fn row_totals(mut self, fields: Vec<FieldMeta>) -> Self {
        self.row_totals = fields;
        self
    }

    /// The attributes of a column (see [`MatrixShape::col_attributes`]).
    pub fn col_attributes(mut self, fields: Vec<FieldMeta>) -> Self {
        self.col_attributes = fields;
        self
    }

    /// The boolean field of the cell that makes the value bold (see [`MatrixShape::emphasis`]).
    pub fn emphasis(mut self, field: &str) -> Self {
        self.emphasis = Some(field.to_string());
        self
    }

    /// The tones of the values (see [`MatrixShape::value_tones`]).
    pub fn value_tones<'a>(
        mut self,
        tones: impl IntoIterator<Item = (&'a str, ValueTone)>,
    ) -> Self {
        self.value_tones = tones.into_iter().map(|(v, t)| (v.to_string(), t)).collect();
        self
    }

    /// The table part whose rows are the rows of the matrix (see [`MatrixShape::rows_table`]).
    pub fn rows_table(mut self, table: &str) -> Self {
        self.rows_table = Some(table.to_string());
        self
    }

    /// The fields of the table the shape names: `rowsBy`, `colsBy`, `value`, `details`,
    /// `emphasis`.
    pub fn fields(&self) -> impl Iterator<Item = &str> {
        [
            self.rows_by.as_str(),
            self.cols_by.as_str(),
            self.value.as_str(),
        ]
        .into_iter()
        .chain(self.details.iter().map(String::as_str))
        .chain(self.emphasis.as_deref())
    }

    /// Whether the document supplies figures of the rows or the columns ([`MatrixInfo`]).
    pub fn has_info(&self) -> bool {
        !(self.row_columns.is_empty()
            && self.row_totals.is_empty()
            && self.col_attributes.is_empty())
    }

    /// Checks the figures that a type gives against the declaration: every row carries its key
    /// (`rowsBy`) and only the declared `rowColumns` and `rowTotals`, and every column its key
    /// (`colsBy`) and only the declared `colAttributes`. A key that the metadata does not describe
    /// is a defect of the module, not a valid answer.
    pub fn check(&self, table: &str, info: &MatrixInfo) -> Result<()> {
        let rows: Vec<&str> = self
            .row_columns
            .iter()
            .chain(&self.row_totals)
            .map(|f| f.name.as_str())
            .collect();
        let cols: Vec<&str> = self
            .col_attributes
            .iter()
            .map(|f| f.name.as_str())
            .collect();
        let check = |what: &str, key: &str, declared: &[&str], items: &[Row]| -> Result<()> {
            for item in items {
                if !item.contains_key(key) {
                    return Err(Error::internal(format!(
                        "таблиця {table}: {what} без ключа `{key}`"
                    )));
                }
                // `<key>$`: the key reference's presentation (the name of the employee), like
                // `<ref>$` in document rows
                let shown = format!("{key}$");
                if let Some(k) = item
                    .keys()
                    .find(|k| k.as_str() != key && **k != shown && !declared.contains(&k.as_str()))
                {
                    return Err(Error::internal(format!(
                        "таблиця {table}: {what} має неоголошене в метаданих поле `{k}`"
                    )));
                }
            }
            Ok(())
        };
        check("rowInfo", &self.rows_by, &rows, &info.row_info)?;
        check("colInfo", &self.cols_by, &cols, &info.col_info)
    }
}

/// The figures of a matrix of a document (`matrixInfo.<table>` of `doc.get`, `doc.recalculate`,
/// form commands): each row of the matrix (`rowsBy`: the employee) with its `rowColumns` and
/// `rowTotals`, and each column (`colsBy`: the day) with its `colAttributes`, in the order the grid
/// shows them. The values are written according to the typed fields, like the fields of the
/// document.
#[derive(Debug, Clone, Default, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct MatrixInfo {
    pub row_info: Vec<Row>,
    pub col_info: Vec<Row>,
}

/// The `matrixInfo` of the document: the figures of its `MATRIX` tables whose metadata declares any
/// ([`MatrixShape::has_info`]), supplied by the type
/// ([`crate::document::DocumentType::matrix_info`]) and checked against the declaration. `None` if
/// there is no such table or no figures.
pub fn document_info(
    ctx: &dyn crate::posting::BoundedReads,
    meta: &crate::meta::DocumentTypeMeta,
    ty: &dyn crate::document::DocumentType,
    doc: &crate::document::Document,
) -> Result<Option<Value>> {
    let mut out = serde_json::Map::new();
    for t in &meta.tables {
        let super::TableShape::Matrix(shape) = &t.shape else {
            continue;
        };
        if !shape.has_info() {
            continue;
        }
        if let Some(info) = ty.matrix_info(ctx, doc, &t.name)? {
            shape.check(&t.name, &info)?;
            out.insert(t.name.clone(), serde_json::to_value(info)?);
        }
    }
    Ok((!out.is_empty()).then_some(Value::Object(out)))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn shape() -> MatrixShape {
        MatrixShape::new("employee", "date", "code")
            .details(&["hours"])
            .emphasis("manual")
            .row_columns(vec![FieldMeta::string("tabNumber", "Таб. №")])
            .row_totals(vec![FieldMeta::decimal(
                "workedHours",
                "Відпрацьовано годин",
            )])
            .col_attributes(vec![FieldMeta::boolean("holiday", "Святковий день")])
            .value_tones([("В", ValueTone::Info)])
            .rows_table("rows")
    }

    #[test]
    fn the_options_of_a_matrix_are_in_its_metadata() {
        let v = serde_json::to_value(shape()).unwrap();
        assert_eq!(v["emphasis"], "manual");
        assert_eq!(v["rowColumns"][0]["name"], "tabNumber");
        assert_eq!(v["rowColumns"][0]["label"], "Таб. №");
        assert_eq!(v["rowTotals"][0]["name"], "workedHours");
        assert_eq!(v["colAttributes"][0]["name"], "holiday");
        assert_eq!(v["valueTones"], json!({"В": "INFO"}));
        assert_eq!(v["rowsTable"], "rows");
        // A matrix without the options keeps its old form.
        let bare = serde_json::to_value(MatrixShape::new("e", "d", "c")).unwrap();
        assert_eq!(bare, json!({"rowsBy": "e", "colsBy": "d", "value": "c"}));
        assert!(!MatrixShape::new("e", "d", "c").has_info());
        assert!(shape().fields().any(|f| f == "manual"));
    }

    fn row(v: Value) -> Row {
        v.as_object().cloned().unwrap()
    }

    #[test]
    fn the_figures_are_checked_against_the_declaration() {
        let ok = MatrixInfo {
            row_info: vec![row(
                json!({"employee": "e1", "employee$": "Лисенко", "tabNumber": "7", "workedHours": "8"}),
            )],
            col_info: vec![row(json!({"date": "2026-11-02", "holiday": false}))],
        };
        shape().check("cells", &ok).unwrap();
        let unknown = MatrixInfo {
            row_info: vec![row(json!({"employee": "e1", "nightHours": "2"}))],
            col_info: Vec::new(),
        };
        let e = shape().check("cells", &unknown).unwrap_err().to_string();
        assert!(e.contains("`nightHours`"), "{e}");
        let keyless = MatrixInfo {
            row_info: Vec::new(),
            col_info: vec![row(json!({"holiday": true}))],
        };
        let e = shape().check("cells", &keyless).unwrap_err().to_string();
        assert!(e.contains("без ключа `date`"), "{e}");
    }
}
