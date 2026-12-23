//! The trade module's read models behind its use cases (`usecases/`), one per file: the debt offset
//! suggestion, the quantities left to return and the operations under the currency supervision of
//! their limit term ([`fx_supervision`]), the settlement debts by contract with their due dates
//! ([`settlement_debts`]: the report «Стан розрахунків з контрагентами» and the overdue debt
//! signals) and the invoices to customers without payment ([`unpaid_invoices`]: the report and the
//! signal). The settlement balances belong to the core (`engine::settlements::balance`).

pub mod debt_offset_suggest;
pub mod fx_supervision;
pub mod returnable;
pub mod settlement_debts;
pub mod unpaid_invoices;
