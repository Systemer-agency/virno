//! Report totals are columns of its row: a total of a column the row does not have, or of another
//! type, does not compile.
use engine::kernel::{Amount, Qty};
use engine::typed::{ReportRow, ReportTotals};

#[derive(ReportRow)]
struct Row {
    #[column(label = "Сума")]
    amount: Amount,
    #[column(label = "Кількість")]
    qty: Qty,
}

#[derive(ReportTotals)]
#[totals(of = Row)]
struct Totals {
    amount: Amount,
    qty: Amount,
    vat: Amount,
}

fn main() {}
