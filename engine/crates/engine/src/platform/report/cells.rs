//! Typed cells for report rows whose columns are not a fixed set (the rows of the ОСВ, of an
//! account card, of journals-orders). A column is a [`ColumnKey<T>`]: its key, the type of its
//! values and what it measures. The report builds both its columns ([`ColumnKey::column`]) and its
//! cells ([`ReportRow::put`]) from the same keys, so a cell of a type other than its column's does
//! not compile. The keys may be constants
//! (`const DEBIT: ColumnKey<Amount> = ColumnKey::flow("debit")`) or built from the report
//! parameters (`ColumnKey::dynamic(format!("cur_{code}"))`: a column per currency, per level of
//! detail, per corresponding account). A cell without a column (`source`, `recorder`: a service
//! value of the row that the client reads) is a key that produces no column. The fixed part of a
//! row may still be a `#[derive(ReportRow)]` structure ([`ReportRow::of`]).

use std::borrow::Cow;
use std::marker::PhantomData;

use crate::platform::typed::{ColumnValue, ReportRowValues};

use super::{Column, ColumnMeasure, ReportRow};

/// A report column with values of `T` ([`ColumnValue`], which gives the column its type).
pub struct ColumnKey<T> {
    key: Cow<'static, str>,
    measure: ColumnMeasure,
    _t: PhantomData<fn() -> T>,
}

impl<T> ColumnKey<T> {
    /// A flow (turnovers, accruals): a zero amount is left blank ([`ReportRow::amount`]).
    pub const fn flow(key: &'static str) -> Self {
        ColumnKey {
            key: Cow::Borrowed(key),
            measure: ColumnMeasure::Flow,
            _t: PhantomData,
        }
    }

    /// A state (a balance, a remainder): the cell is kept when it is zero
    /// ([`ReportRow::state`], [`ColumnMeasure::State`]).
    pub const fn state(key: &'static str) -> Self {
        ColumnKey {
            key: Cow::Borrowed(key),
            measure: ColumnMeasure::State,
            _t: PhantomData,
        }
    }

    /// A flow column whose key comes from the report parameters (a column per currency).
    pub fn dynamic(key: String) -> Self {
        ColumnKey {
            key: Cow::Owned(key),
            measure: ColumnMeasure::Flow,
            _t: PhantomData,
        }
    }

    /// A state column whose key comes from the report parameters.
    pub fn dynamic_state(key: String) -> Self {
        ColumnKey {
            key: Cow::Owned(key),
            measure: ColumnMeasure::State,
            _t: PhantomData,
        }
    }

    /// The key of the column (the key of the cells).
    pub fn key(&self) -> &str {
        &self.key
    }

    pub fn measure(&self) -> ColumnMeasure {
        self.measure
    }
}

impl<T: ColumnValue> ColumnKey<T> {
    /// The column of the key labelled `label`: its type is that of `T`, a state column is
    /// marked so ([`Column::state`]).
    pub fn column(&self, label: &str) -> Column {
        let c = Column::new(&self.key, label, T::COL_TYPE);
        match self.measure {
            ColumnMeasure::State => c.state(),
            ColumnMeasure::Flow => c,
        }
    }
}

impl<T> Clone for ColumnKey<T> {
    fn clone(&self) -> Self {
        ColumnKey {
            key: self.key.clone(),
            measure: self.measure,
            _t: PhantomData,
        }
    }
}

impl<T> std::fmt::Debug for ColumnKey<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "ColumnKey({}, {:?})", self.key, self.measure)
    }
}

impl<T> AsRef<str> for ColumnKey<T> {
    fn as_ref(&self) -> &str {
        &self.key
    }
}

impl ReportRow {
    /// The row of a `#[derive(ReportRow)]` structure: its cells (the fixed columns); the
    /// dynamic ones are added with [`ReportRow::put`].
    pub fn of<R: ReportRowValues>(level: u32, row: &R) -> Self {
        ReportRow {
            level,
            cells: row.cells(),
            ..ReportRow::default()
        }
    }

    /// Sets the cell of the column `col` to a value of its type. A flow column leaves out a blank
    /// value (a zero amount or quantity, [`ColumnValue::blank_in_flow`]); a state column keeps it.
    pub fn put<T: ColumnValue>(mut self, col: &ColumnKey<T>, value: &T) -> Self {
        if col.measure == ColumnMeasure::State || !value.blank_in_flow() {
            self.cells.insert(col.key().to_string(), value.cell());
        }
        self
    }

    /// [`ReportRow::put`] of a value that may be absent (no cell).
    pub fn put_opt<T: ColumnValue>(self, col: &ColumnKey<T>, value: Option<&T>) -> Self {
        match value {
            Some(v) => self.put(col, v),
            None => self,
        }
    }
}

#[cfg(test)]
mod tests {
    use kernel::Amount;
    use serde_json::json;

    use super::*;

    const DEBIT: ColumnKey<Amount> = ColumnKey::flow("debit");
    const BALANCE: ColumnKey<Amount> = ColumnKey::state("balance");

    #[test]
    fn the_columns_and_the_cells_come_from_the_same_keys() {
        assert_eq!(
            DEBIT.column("Дебет"),
            Column::new("debit", "Дебет", "amount")
        );
        assert_eq!(
            BALANCE.column("Сальдо"),
            Column::new("balance", "Сальдо", "amount").state()
        );
        let usd: ColumnKey<Amount> = ColumnKey::dynamic(format!("cur_{}", "USD"));
        let note: ColumnKey<String> = ColumnKey::flow("source");
        let row = ReportRow::new(0)
            .put(&DEBIT, &Amount::ZERO)
            .put(&BALANCE, &Amount::ZERO)
            .put(&usd, &Amount::from_int(5))
            .put(&note, &"primary".to_string())
            .put_opt(&DEBIT, None);
        // A flow leaves a zero blank, a state shows it.
        assert_eq!(
            serde_json::Value::Object(row.cells),
            json!({"balance": "0.00", "cur_USD": "5.00", "source": "primary"})
        );
        assert_eq!(usd.column("USD").col_type, "amount");
    }
}
