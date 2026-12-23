//! The columns of the base reports as typed keys (`engine::report::ColumnKey`). A report builds its
//! columns (`KEY.column(label)`) and its cells (`row.put(&KEY, &value)`) from the same key, so a
//! cell of another type than its column, or a cell under a misspelt key, does not compile. A flow
//! key leaves a zero blank; a state key keeps it. The columns that a report makes from its data (a
//! column per corresponding account, per currency) are `ColumnKey::dynamic`. The keys without a
//! column (`source`, `recorder`, `subconto`) are the service cells of a row that the client reads.

use chrono::NaiveDate;
use kernel::{Amount, Qty};

use crate::report::{ColumnKey, ReportRow};

/// A text column.
pub type Text = ColumnKey<String>;
/// An amount column.
pub type Sum = ColumnKey<Amount>;

pub static ACCOUNT: Text = ColumnKey::flow("account");
pub static NAME: Text = ColumnKey::flow("name");
pub static SUBCONTO: Text = ColumnKey::flow("subconto");
pub static VALUE: Text = ColumnKey::flow("value");
pub static CORR: Text = ColumnKey::flow("corr");
pub static CURRENCY: Text = ColumnKey::flow("currency");
pub static DOCUMENT: Text = ColumnKey::flow("document");
pub static CONTENT: Text = ColumnKey::flow("content");
pub static SOURCE: Text = ColumnKey::flow("source");
pub static RECORDER: Text = ColumnKey::flow("recorder");
pub static KIND: Text = ColumnKey::flow("kind");
pub static DR: Text = ColumnKey::flow("dr");
pub static DR_SUB: Text = ColumnKey::flow("drSub");
pub static CR: Text = ColumnKey::flow("cr");
pub static CR_SUB: Text = ColumnKey::flow("crSub");
/// The function account an expense by element (class 8) belongs to (`GlEntry::origin`).
pub static ORIGIN: Text = ColumnKey::flow("origin");
/// The code of a row of a journal-order (an account, a subconto, a document).
pub static ROW: Text = ColumnKey::flow("row");
pub static ROW_NAME: Text = ColumnKey::flow("rowName");
pub static DATE: ColumnKey<NaiveDate> = ColumnKey::flow("date");
pub static PERIOD: ColumnKey<NaiveDate> = ColumnKey::flow("period");
pub static LINE_NO: ColumnKey<i64> = ColumnKey::flow("lineNo");
pub static QTY: ColumnKey<Qty> = ColumnKey::flow("qty");

pub static AMOUNT: Sum = ColumnKey::flow("amount");
pub static TOTAL: Sum = ColumnKey::flow("total");
pub static DEBIT: Sum = ColumnKey::flow("debit");
pub static CREDIT: Sum = ColumnKey::flow("credit");
pub static CUR_DEBIT: Sum = ColumnKey::flow("curDebit");
pub static CUR_CREDIT: Sum = ColumnKey::flow("curCredit");
pub static TURN_DR: Sum = ColumnKey::flow("turnDr");
pub static TURN_CR: Sum = ColumnKey::flow("turnCr");
pub static DR_TOTAL: Sum = ColumnKey::flow("drTotal");
pub static CR_TOTAL: Sum = ColumnKey::flow("crTotal");
pub static IN_TOTAL: Sum = ColumnKey::flow("inTotal");
/// «Разом витрат за місяць» of a register of Наказ № 356 by the debit of the inflow.
pub static MONTH_TOTAL: Sum = ColumnKey::flow("monthTotal");

pub static OPEN_DR: Sum = ColumnKey::state("openDr");
pub static OPEN_CR: Sum = ColumnKey::state("openCr");
pub static CLOSE_DR: Sum = ColumnKey::state("closeDr");
pub static CLOSE_CR: Sum = ColumnKey::state("closeCr");
pub static BAL_DR: Sum = ColumnKey::state("balDr");
pub static BAL_CR: Sum = ColumnKey::state("balCr");
pub static CUR_BAL_DR: Sum = ColumnKey::state("curBalDr");
pub static CUR_BAL_CR: Sum = ColumnKey::state("curBalCr");
/// The balances and turnovers in a currency of the ОСВ with «Валютна сума».
pub static OPEN_CUR_DR: Sum = ColumnKey::state("openCurDr");
pub static OPEN_CUR_CR: Sum = ColumnKey::state("openCurCr");
pub static TURN_CUR_DR: Sum = ColumnKey::flow("turnCurDr");
pub static TURN_CUR_CR: Sum = ColumnKey::flow("turnCurCr");
pub static CLOSE_CUR_DR: Sum = ColumnKey::state("closeCurDr");
pub static CLOSE_CUR_CR: Sum = ColumnKey::state("closeCurCr");

/// A column of a turnover made from the data (`dr_<рахунок>`, `cr_<рахунок>`, `in_<рахунок>`,
/// the totals of a side): an amount, a flow.
pub fn turnover(key: impl Into<String>) -> Sum {
    ColumnKey::dynamic(key.into())
}

/// The typed cells of a row by their column keys, with the same JSON as `ReportRow::cell` /
/// `amount` / `qty` (a text is its string; an amount of a flow column is blank when zero).
pub trait Cells: Sized {
    /// A text cell.
    fn text(self, col: &Text, value: impl ToString) -> Self;
    /// An amount cell (a zero of a flow column is blank).
    fn sum(self, col: &Sum, value: Amount) -> Self;
    /// A quantity cell (a zero is blank).
    fn quantity(self, col: &ColumnKey<Qty>, value: Qty) -> Self;
    /// A date cell.
    fn day(self, col: &ColumnKey<NaiveDate>, value: NaiveDate) -> Self;
    /// A number cell.
    fn int(self, col: &ColumnKey<i64>, value: impl Into<i64>) -> Self;
    /// A Dt/Kt pair of state columns (`ReportRow::balance`: «0,00» on the debit side when both
    /// are zero).
    fn pair(self, dr: &Sum, cr: &Sum, dr_value: Amount, cr_value: Amount) -> Self;
    /// [`Cells::pair`] of a net balance (Dt − Kt).
    fn net_pair(self, dr: &Sum, cr: &Sum, net: Amount) -> Self;
    /// The amount of a cell (zero when blank).
    fn sum_of(&self, col: &Sum) -> Amount;
}

impl Cells for ReportRow {
    fn text(self, col: &Text, value: impl ToString) -> Self {
        self.put(col, &value.to_string())
    }
    fn sum(self, col: &Sum, value: Amount) -> Self {
        self.put(col, &value)
    }
    fn quantity(self, col: &ColumnKey<Qty>, value: Qty) -> Self {
        self.put(col, &value)
    }
    fn day(self, col: &ColumnKey<NaiveDate>, value: NaiveDate) -> Self {
        self.put(col, &value)
    }
    fn int(self, col: &ColumnKey<i64>, value: impl Into<i64>) -> Self {
        self.put(col, &value.into())
    }
    fn pair(self, dr: &Sum, cr: &Sum, dr_value: Amount, cr_value: Amount) -> Self {
        self.balance(dr.key(), cr.key(), dr_value, cr_value)
    }
    fn net_pair(self, dr: &Sum, cr: &Sum, net: Amount) -> Self {
        self.net_balance(dr.key(), cr.key(), net)
    }
    fn sum_of(&self, col: &Sum) -> Amount {
        self.amount_of(col.key())
    }
}
