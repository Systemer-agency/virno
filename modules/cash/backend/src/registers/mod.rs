//! The module's registers: the information register of the exports of payment instructions to a
//! client-bank ([`bank_payment_export`]). The money itself moves in the core's `cash` register
//! (`engine::cash`), and the advances in `accountable` (`engine::accountable`).
//!
//! One file per register, with its code and description.

pub mod bank_payment_export;

/// Registers the registers of the module.
pub(crate) fn register(m: &mut engine::ModuleBuilder<'_>) {
    m.register(bank_payment_export::def());
}
