//! Tables of a trace: the months of an average, the price indices of an indexation.

use std::borrow::Cow;

use rust_decimal::Decimal;

use super::{Unit, Value};
use crate::{Amount, Date, Period, Qty};

/// A column of a [`TraceTable`]: its key and the unit of its cells.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Column {
    pub(crate) key: Cow<'static, str>,
    pub(crate) unit: Unit,
}

impl Column {
    pub fn key(&self) -> &str {
        &self.key
    }

    pub fn unit(&self) -> Unit {
        self.unit
    }
}

/// A cell in a row: the canonical text of a value in the column's unit, or nothing. It is made from
/// kernel values: `period.into()`, `amount.into()`, `28.into()`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Cell(pub(crate) Option<String>);

impl Cell {
    /// A cell without a value (`null` in JSON).
    pub const EMPTY: Cell = Cell(None);

    /// A cell with a text: a name or a code in a `TEXT` column.
    pub fn text(text: impl Into<String>) -> Cell {
        Cell(Some(text.into()))
    }
}

macro_rules! cell_from_display {
    ($($t:ty),*) => {$(
        impl From<$t> for Cell {
            fn from(v: $t) -> Cell {
                Cell(Some(v.to_string()))
            }
        }
    )*};
}

cell_from_display!(
    Amount, Qty, Period, Decimal, i32, i64, u32, u64, usize, &Value, Value
);

impl From<Date> for Cell {
    fn from(date: Date) -> Cell {
        Cell(Some(Value::date(date).to_string()))
    }
}

impl From<&str> for Cell {
    fn from(text: &str) -> Cell {
        Cell::text(text)
    }
}

impl From<String> for Cell {
    fn from(text: String) -> Cell {
        Cell(Some(text))
    }
}

impl<T: Into<Cell>> From<Option<T>> for Cell {
    fn from(v: Option<T>) -> Cell {
        // saturate: an absent value is an empty cell
        v.map_or(Cell::EMPTY, Into::into)
    }
}

/// A number written for a column of `unit` the way the unit writes it (`20000` in a `MONEY`
/// column is `20000.00`); anything else is left as it is and reported by
/// [`super::Trace::verify`].
fn canonical(unit: Unit, text: String) -> String {
    if matches!(unit, Unit::Date | Unit::Period | Unit::Text) {
        return text;
    }
    match Decimal::from_str_exact(&text).map(|d| Value::of(unit, d)) {
        Ok(value) if value.unit() == unit => value.to_string(),
        _ => text,
    }
}

/// A table of a trace. The table and column names belong to the rule registry; the trace keeps the
/// codes, the units and the cells. In JSON it is `{"code": "months", "columns": [{"key": "period",
/// "unit": "PERIOD"}, …], "rows": [["2025-02", "28", …], …], "totals": {"days": "365"}}`; `totals`
/// is left out when empty and `truncated` when false.
///
/// ```
/// use kernel::trace::{TraceTable, Unit};
/// use kernel::{Amount, Period};
///
/// let month = Period::new(2026, 1).unwrap();
/// let earned: Amount = "20000".parse().unwrap();
/// let table = TraceTable::new("months")
///     .column("period", Unit::Period)
///     .column("days", Unit::Days)
///     .column("counted", Unit::Money)
///     .row([month.into(), 31.into(), earned.into()]);
/// assert_eq!(table.column_sum("days"), Some(31.into()));
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TraceTable {
    pub(crate) code: Cow<'static, str>,
    pub(crate) columns: Vec<Column>,
    pub(crate) rows: Vec<Vec<Option<String>>>,
    /// The totals of columns as `(index of the column, text)`, in the order of the columns.
    pub(crate) totals: Vec<(usize, String)>,
    pub(crate) truncated: bool,
}

impl TraceTable {
    pub fn new(code: &'static str) -> Self {
        TraceTable {
            code: Cow::Borrowed(code),
            columns: Vec::new(),
            rows: Vec::new(),
            totals: Vec::new(),
            truncated: false,
        }
    }

    /// Adds a column; a key that is already there is ignored.
    pub fn column(mut self, key: &'static str, unit: Unit) -> Self {
        if self.index(key).is_none() {
            self.columns.push(Column {
                key: Cow::Borrowed(key),
                unit,
            });
        }
        self
    }

    /// Adds a row, a cell per column: missing cells are empty, extra ones are dropped.
    pub fn row(mut self, cells: impl IntoIterator<Item = Cell>) -> Self {
        self.push_row(cells);
        self
    }

    /// [`TraceTable::row`] for a loop.
    pub fn push_row(&mut self, cells: impl IntoIterator<Item = Cell>) {
        let mut row: Vec<Option<String>> = cells
            .into_iter()
            .zip(&self.columns)
            .map(|(cell, column)| cell.0.map(|text| canonical(column.unit, text)))
            .collect();
        row.resize(self.columns.len(), None);
        self.rows.push(row);
    }

    /// Sets a column total, shown under the table; a missing column is ignored.
    pub fn total(mut self, column: &str, value: impl Into<Cell>) -> Self {
        if let (Some(i), Cell(Some(text))) = (self.index(column), value.into()) {
            self.set_total(i, canonical(self.columns[i].unit, text));
        }
        self
    }

    pub(crate) fn set_total(&mut self, column: usize, text: String) {
        match self.totals.binary_search_by_key(&column, |(i, _)| *i) {
            Ok(at) => self.totals[at].1 = text,
            Err(at) => self.totals.insert(at, (column, text)),
        }
    }

    pub fn code(&self) -> &str {
        &self.code
    }

    pub fn columns(&self) -> &[Column] {
        &self.columns
    }

    /// The rows: for each column, a canonical text or nothing.
    pub fn rows(&self) -> &[Vec<Option<String>>] {
        &self.rows
    }

    /// The totals as `(key of the column, text)`, in the order of the columns.
    pub fn totals(&self) -> impl Iterator<Item = (&str, &str)> {
        self.totals
            .iter()
            .filter_map(|(i, text)| Some((self.columns.get(*i)?.key(), text.as_str())))
    }

    /// A column's total, if the table has one.
    pub fn total_of(&self, column: &str) -> Option<&str> {
        let i = self.index(column)?;
        self.totals
            .iter()
            .find(|(c, _)| *c == i)
            .map(|(_, text)| text.as_str())
    }

    /// Whether rows were cut off by [`TraceTable::truncate`]: the totals still describe all of
    /// them.
    pub fn is_truncated(&self) -> bool {
        self.truncated
    }

    pub(crate) fn index(&self, column: &str) -> Option<usize> {
        self.columns.iter().position(|c| c.key == column)
    }

    /// The sum of a column's cells, skipping empty ones; zero if there are no rows. `None` if there
    /// is no such column, its unit cannot be added up (`DATE`, `PERIOD`, `TEXT`), a cell is not a
    /// number, or the sum overflows.
    pub fn column_sum(&self, column: &str) -> Option<Decimal> {
        let i = self.index(column)?;
        if matches!(self.columns[i].unit, Unit::Date | Unit::Period | Unit::Text) {
            return None;
        }
        self.rows
            .iter()
            .filter_map(|row| row.get(i)?.as_deref())
            .try_fold(Decimal::ZERO, |sum, text| {
                sum.checked_add(Decimal::from_str_exact(text).ok()?)
            })
    }

    /// Keeps the first `max_rows` rows and marks the table as truncated; returns `false` if it had
    /// no more rows than that. The totals do not change.
    pub fn truncate(&mut self, max_rows: usize) -> bool {
        if self.rows.len() <= max_rows {
            return false;
        }
        self.rows.truncate(max_rows);
        self.truncated = true;
        true
    }
}

/// A table registered in a [`super::Calc`] ([`super::Calc::table`]): the handle that
/// [`super::Calc::column_sum`] takes. It belongs to the calculation that returned it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TableRef {
    pub(crate) slot: Option<usize>,
}
