//! The module's reports, with drill-down to the documents and the account cards. A report with a
//! print form is a folder with the form in `print/`:
//!
//! | code | report |
//! |---|---|
//! | `cash.book` | Касова книга (print form `cash.book_sheet`, КО-4) |
//! | `cash.bank_statement` | Виписка банку |
//! | `cash.settlements_limit` | Розрахунки готівкою з контрагентами (гранична сума) |
//! | `cash.accountable_unreported` | Підзвітні суми без звіту (рядки показника робочого місця) |

pub mod accountable_unreported;
pub mod bank_statement;
mod book;
pub mod cash_book;
pub mod cash_settlements_limit;

pub use accountable_unreported::{ACCOUNTABLE_UNREPORTED, AccountableUnreportedReport};
pub use bank_statement::BankStatementReport;
pub use book::{BankStatementParams, CashBookParams};
pub use cash_book::CashBook;
pub use cash_settlements_limit::{CASH_SETTLEMENTS_REPORT, CashSettlementsReport};

use engine::ModuleBuilder;

/// Registers the reports (their print forms: [`crate::print::register`]).
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.report(CashBook);
    m.report(BankStatementReport);
    m.report(CashSettlementsReport).place("cash", 30);
    m.report(AccountableUnreportedReport).place("cash", 40);
}
