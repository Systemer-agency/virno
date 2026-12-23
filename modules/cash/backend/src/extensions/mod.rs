//! What the module adds to core cards that it does not own: one file per target, holding both its
//! fields and its behaviour.
//!
//! * [`bank_account`]: the template of the CSV file of payment instructions for the client-bank, on
//!   the card of a bank account.

pub mod bank_account;

/// Registers the extensions.
pub(crate) fn register(m: &mut engine::ModuleBuilder<'_>) {
    m.extend::<bank_account::ExportOnBankAccount>();
}
