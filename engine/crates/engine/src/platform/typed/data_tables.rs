//! Access to the table parts in a catalog item's data (`data.<table>`: `CatalogTypeMeta::table`,
//! `CatalogExtension::tables`) by table identifier ([`TableId`]), the way a document reads its
//! table parts (`doc.table(…)`): `item.table(HISTORY_TABLE)?`,
//! `item.data.set_table(HISTORY_TABLE, &rows)` instead of `data.get("estimateHistory")` and a
//! manually built `Value::Array`.
//!
//! A card's data stores a table as a JSON array of objects. Reading follows the rules for saving a
//! card (`ReadCtx::validate_catalog_item`): a missing or `null` table has no rows. A value that is
//! not an array, or a row that is not an object, is an error in the strict reading, with the same
//! message as on save («Зміни параметрів амортизації, рядок 2: очікується набір полів»), and is
//! left out of a draft, which records that problem. A row's errors are bound to
//! `<table>[i].<field>` with the row label, as in a document.

use serde_json::Value;

use crate::catalog::CatalogItem;
use crate::error::{FieldError, Result};
use crate::fields::Row;

use super::set::{Drafted, FieldSet, TableId};

/// The stored rows of the table `name` that are objects, with their indexes; the malformed
/// shapes as the problems of the save.
fn stored_rows<'a>(
    data: &'a Row,
    name: &str,
    label: &str,
    errors: &mut Vec<FieldError>,
) -> Vec<(usize, &'a Row)> {
    match data.get(name) {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(rows)) => rows
            .iter()
            .enumerate()
            .filter_map(|(i, row)| match row {
                Value::Object(r) => Some((i, r)),
                Value::Null
                | Value::Bool(_)
                | Value::Number(_)
                | Value::String(_)
                | Value::Array(_) => {
                    errors.push(FieldError::new(
                        format!("{name}[{i}]"),
                        format!("{label}, рядок {}: очікується набір полів", i + 1),
                    ));
                    None
                }
            })
            .collect(),
        Some(_) => {
            errors.push(FieldError::new(
                name,
                format!("«{label}»: очікується список рядків"),
            ));
            Vec::new()
        }
    }
}

/// Typed access to the table parts kept in the data of a catalog item (a [`Row`]).
pub trait DataTables {
    /// The table's rows as structures, read strictly; all errors of all rows are reported together
    /// (`<table>[i].<field>`, «<Таблиця>, рядок N: …»).
    fn table<T: FieldSet>(&self, table: TableId<T, impl Sized>) -> Result<Vec<T>>;

    /// The table's rows as drafts: every field may be blank, and a malformed one is left blank with
    /// a problem. A row that is not an object is left out, also with a problem.
    fn table_draft<T: FieldSet>(&self, table: TableId<T, impl Sized>) -> Drafted<Vec<T::Draft>>;

    /// The table's stored rows that are objects, in order, for a caller that reads them row by row
    /// itself (a row the module skips when it is malformed).
    fn table_rows<T: ?Sized>(&self, table: TableId<T, impl Sized>) -> Vec<&Row>;

    /// Writes the rows over the stored ones by index, as `Document::set_table` does: keys of other
    /// modules stay, new rows are appended and surplus rows are dropped.
    fn set_table<T: FieldSet>(&mut self, table: TableId<T, impl Sized>, rows: &[T]);

    /// Replaces the table with the rows as given (rows the module built itself, `null` values
    /// included).
    fn set_table_rows<T: ?Sized>(&mut self, table: TableId<T, impl Sized>, rows: Vec<Row>);

    /// Removes the table.
    fn unset_table<T: ?Sized>(&mut self, table: TableId<T, impl Sized>);

    /// Keeps the table exactly as in `stored`, or removes it if there is no stored data or `stored`
    /// has no such table. For a table the server keeps and the client cannot rewrite.
    fn keep_table_of<T: ?Sized>(&mut self, stored: Option<&Row>, table: TableId<T, impl Sized>);
}

impl DataTables for Row {
    fn table<T: FieldSet>(&self, table: TableId<T, impl Sized>) -> Result<Vec<T>> {
        let (name, label) = (table.name(), table.label());
        let mut errors = Vec::new();
        let rows = stored_rows(self, name, label, &mut errors);
        let mut out = Vec::with_capacity(rows.len());
        let mut ok = true;
        for (i, row) in rows {
            let mut row_errors = Vec::new();
            match T::read_from(row, &mut row_errors) {
                Some(r) if row_errors.is_empty() => out.push(r),
                _ => ok = false,
            }
            errors.extend(super::__private::in_row(name, label, i, row_errors));
        }
        super::__private::finish(ok.then_some(out), errors)
    }

    fn table_draft<T: FieldSet>(&self, table: TableId<T, impl Sized>) -> Drafted<Vec<T::Draft>> {
        let (name, label) = (table.name(), table.label());
        let mut problems = Vec::new();
        let rows = stored_rows(self, name, label, &mut problems);
        let value = rows
            .into_iter()
            .map(|(i, row)| {
                let mut row_problems = Vec::new();
                let d = T::read_draft_from(row, &mut row_problems);
                problems.extend(super::__private::in_row(name, label, i, row_problems));
                d
            })
            .collect();
        Drafted { value, problems }
    }

    fn table_rows<T: ?Sized>(&self, table: TableId<T, impl Sized>) -> Vec<&Row> {
        self.get(table.name())
            .and_then(Value::as_array)
            .map(|rows| rows.iter().filter_map(Value::as_object).collect())
            // saturate: an item without the table has no rows
            .unwrap_or_default()
    }

    fn set_table<T: FieldSet>(&mut self, table: TableId<T, impl Sized>, rows: &[T]) {
        let entry = self
            .entry(table.name())
            .or_insert_with(|| Value::Array(Vec::new()));
        if !entry.is_array() {
            *entry = Value::Array(Vec::new());
        }
        let Value::Array(stored) = entry else {
            return;
        };
        stored.truncate(rows.len());
        for (i, r) in rows.iter().enumerate() {
            if i == stored.len() {
                stored.push(Value::Object(Row::new()));
            }
            if !stored[i].is_object() {
                stored[i] = Value::Object(Row::new());
            }
            if let Value::Object(row) = &mut stored[i] {
                r.write(row);
            }
        }
    }

    fn set_table_rows<T: ?Sized>(&mut self, table: TableId<T, impl Sized>, rows: Vec<Row>) {
        self.insert(
            table.name().to_string(),
            Value::Array(rows.into_iter().map(Value::Object).collect()),
        );
    }

    fn unset_table<T: ?Sized>(&mut self, table: TableId<T, impl Sized>) {
        self.remove(table.name());
    }

    fn keep_table_of<T: ?Sized>(&mut self, stored: Option<&Row>, table: TableId<T, impl Sized>) {
        match stored.and_then(|s| s.get(table.name())) {
            Some(v) => {
                self.insert(table.name().to_string(), v.clone());
            }
            None => {
                self.remove(table.name());
            }
        }
    }
}

impl CatalogItem {
    /// The rows of a table part in the item's data as structures, read strictly
    /// ([`DataTables::table`]): `item.table(HISTORY_TABLE)?`.
    pub fn table<T: FieldSet>(&self, table: TableId<T, impl Sized>) -> Result<Vec<T>> {
        self.data.table(table)
    }

    /// The rows of a table part in the item's data as drafts ([`DataTables::table_draft`]).
    pub fn table_draft<T: FieldSet>(
        &self,
        table: TableId<T, impl Sized>,
    ) -> Drafted<Vec<T::Draft>> {
        self.data.table_draft(table)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::typed::DocFields;
    use serde_json::json;

    #[derive(DocFields, Debug, Clone, PartialEq)]
    struct Line {
        #[field(label = "Строк, міс.")]
        months: Option<i64>,
        #[field(label = "Назва")]
        name: String,
    }

    const LINES: TableId<Line> = TableId::new("lines", || "Рядки");

    fn data(v: Value) -> Row {
        v.as_object().cloned().unwrap()
    }

    #[test]
    fn a_table_of_the_data_reads_as_structures() {
        let d = data(json!({"lines": [{"months": "36", "name": "А"}, {"name": "Б", "other": 1}]}));
        let rows = d.table(LINES).unwrap();
        assert_eq!(
            rows,
            vec![
                Line {
                    months: Some(36),
                    name: "А".into()
                },
                Line {
                    months: None,
                    name: "Б".into()
                },
            ]
        );
        assert!(data(json!({})).table(LINES).unwrap().is_empty());
        assert!(
            data(json!({"lines": null}))
                .table(LINES)
                .unwrap()
                .is_empty()
        );
        assert_eq!(d.table_rows(LINES).len(), 2);
    }

    #[test]
    fn the_errors_of_a_row_name_the_row() {
        let d = data(json!({"lines": [{"name": "А"}, {"months": "x"}, 5]}));
        let Err(crate::error::Error::Validation { messages }) = d.table(LINES) else {
            panic!("an error expected");
        };
        let fields: Vec<&str> = messages.iter().map(|m| m.field.as_str()).collect();
        assert_eq!(fields, ["lines[2]", "lines[1].months", "lines[1].name"]);
        assert_eq!(
            messages[0].message,
            "Рядки, рядок 3: очікується набір полів"
        );
        let draft = d.table_draft(LINES);
        assert_eq!(draft.value.len(), 2);
        assert_eq!(draft.value[1].months, None);
        assert!(!draft.problems.is_empty());
        let Err(crate::error::Error::Validation { messages }) =
            data(json!({"lines": {"a": 1}})).table(LINES)
        else {
            panic!("an error expected");
        };
        assert_eq!(messages[0].message, "«Рядки»: очікується список рядків");
    }

    #[test]
    fn a_table_of_the_data_is_written_over_the_stored_rows() {
        let mut d = data(json!({"lines": [{"name": "А", "other": 1}, {"name": "Б"}], "x": 1}));
        d.set_table(
            LINES,
            &[Line {
                months: Some(12),
                name: "В".into(),
            }],
        );
        assert_eq!(
            Value::Object(d.clone()),
            json!({"x": 1, "lines": [{"name": "В", "other": 1, "months": 12}]})
        );
        let stored = data(json!({"lines": [{"name": "Г", "months": null}]}));
        d.keep_table_of(Some(&stored), LINES);
        assert_eq!(d["lines"], json!([{"name": "Г", "months": null}]));
        d.keep_table_of(None, LINES);
        assert!(!d.contains_key("lines"));
        let mut row = Row::new();
        row.insert("months".into(), Value::Null);
        d.set_table_rows(LINES, vec![row]);
        assert_eq!(d["lines"], json!([{"months": null}]));
        d.unset_table(LINES);
        assert!(!d.contains_key("lines"));
    }
}
