//! Turnover register `fop.expense` «Витрати платника податку (облік доходів і витрат)»: paid
//! expenses, written by the calculator `fop.income` from the register `cash`.

use engine::kinds::{Counterparty, Employee, Tax};
use engine::prelude::*;
use engine::typed::{FieldEnum, Ref, RegisterRecord};

/// Turnover register «Витрати (облік доходів і витрат)»: paid expenses for VAT payers of the 3rd
/// group (п. 296.1 абз. 2 ПКУ, наказ Мінфіну № 405) and entrepreneurs on the general system
/// (п. 177.4 ПКУ). A record of a tax payment keeps the tax (`tax`), because the form № 405 puts the
/// withheld ПДФО and military levy into the employees' pay and ЄСВ into its own column.
pub const EXPENSE: &str = ExpenseRecord::CODE;

/// Expense kinds of `fop.expense`.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ExpenseKind {
    #[value(code = "GOODS", label = "Оплата постачальникам")]
    Goods,
    #[value(code = "SALARY", label = "Заробітна плата")]
    Salary,
    #[value(code = "TAXES", label = "Податки і внески за працівників")]
    Taxes,
    #[value(code = "FEES", label = "Банківські послуги")]
    Fees,
    #[value(code = "OTHER", label = "Інші витрати")]
    Other,
}

/// A paid expense.
#[derive(RegisterRecord, Debug, Clone, PartialEq)]
#[register(
    code = "fop.expense",
    label = "Витрати платника податку (облік доходів і витрат)",
    turnover
)]
pub struct ExpenseRecord {
    #[dim(label = "Вид витрат")]
    pub kind: ExpenseKind,
    #[dim(label = "Контрагент")]
    pub counterparty: Option<Ref<Counterparty>>,
    /// The employee paid (wages): the payee of the book that is no counterparty.
    #[dim(label = "Працівник")]
    pub employee: Option<Ref<Employee>>,
    #[dim(label = "Податок")]
    pub tax: Option<Ref<Tax>>,
    #[resource(label = "Сума без ПДВ, грн")]
    pub amount: Amount,
    #[resource(label = "Сплачено, грн")]
    pub gross: Amount,
    #[resource(label = "ПДВ, грн")]
    pub vat: Amount,
}

pub fn def() -> RegisterDef {
    ExpenseRecord::register_def()
}
