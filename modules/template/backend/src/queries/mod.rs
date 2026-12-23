//! Reads shared by several parts of the module. The report and the use case show the same balances,
//! so those are read here, once. Also here are the module's norms on a date ([`terms`]) and the
//! storage term reminders driven by the module's settings ([`reminders`]).

pub mod balances;
pub mod reminders;
pub mod terms;

pub use balances::{Balance, BalanceRow, balances};
pub use reminders::{Reminder, Reminders, reminders};
pub use terms::{Terms, TermsClass, terms};
