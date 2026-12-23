//! The table that a module's report returns. The host converts it to a core report result, so it
//! looks like any other report on screen, in print and in XLSX.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// What a column holds, which determines how the program shows and sums it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ColumnKind {
    String,
    Text,
    Amount,
    Qty,
    Price,
    Rate,
    Date,
    Int,
}

/// A column of the table.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct ReportColumn {
    /// The key under which the cells of a row hold this column (camelCase).
    pub key: String,
    pub label: String,
    pub kind: ColumnKind,
}

/// How a row looks.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum RowStyle {
    #[default]
    Normal,
    /// A group: its cells sum the rows under it.
    Group,
    /// A subtotal.
    Total,
}

/// A row: its level of nesting, its cells by the keys of the columns, its look.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct ReportLine {
    #[serde(default)]
    pub level: u32,
    pub cells: Map<String, Value>,
    #[serde(default)]
    pub style: RowStyle,
}

/// A report's table.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct ReportTable {
    pub title: String,
    #[serde(default)]
    pub subtitle: String,
    pub columns: Vec<ReportColumn>,
    pub rows: Vec<ReportLine>,
    /// The cells of the «Разом» line.
    #[serde(default)]
    pub totals: Map<String, Value>,
    /// Messages shown above the table.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notices: Vec<String>,
}
