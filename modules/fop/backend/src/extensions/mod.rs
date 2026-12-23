//! What the module adds to other modules' documents, chosen by their capabilities: never by another
//! module's code and never on every type (`"*"`).
//!
//! * [`money_receipts`] — the warnings for a FOP when money is received into a bank account or a
//!   cash desk: the group's income limit and an activity outside the register;
//! * [`tax_status`] — the single tax payer's part of the core's «Податковий статус»;
//! * [`tax_card`] — the account on the card of a tax of the module, by the kind of the payment.

pub mod money_receipts;
pub mod tax_card;
pub mod tax_status;
