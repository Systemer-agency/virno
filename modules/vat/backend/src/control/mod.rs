//! VAT control ratios and the closing step `vat.control` (order 50):
//!
//! * issued tax invoices = first event, per contract and period;
//! * decreasing adjustments = decreases of the first event (returns, refunds);
//! * balance of 643 = VAT of advances received and not yet closed by shipments + VAT of decreasing
//!   adjustments drawn up but not yet registered by the buyer («ПЗ не підтверджені»), plus VAT of
//!   tax invoices of type 14 (services of a nonresident) not yet registered in ЄРПН: their
//!   liability is accrued (Dt 643 Ct 641, п. 208.2 ПКУ) and the credit that closes 643 comes only
//!   with the registration (п. 198.2, 198.6 ПКУ);
//! * every issued document is posted and registered in time; a registered document is not unposted;
//! * tax credit at risk: first event of purchases from VAT payers without registered incoming tax
//!   invoices (imports and purchases from non-payers give no ПН and are not checked);
//! * expected supplier adjustments: after a return to the supplier or a refund the registered tax
//!   credit exceeds the first event of purchases, so an incoming adjustment is due;
//! * Z-reports of the retail module not included in a tax invoice of type 11 of their day (п. 201.4
//!   ПКУ);
//! * events of the minimum base (п. 188.1) and of the conditional supply (п. 198.5) without their
//!   tax invoices of types 15 and 13;
//! * purchases of services from nonresidents without a tax invoice of type 14 (п. 208.2 ПКУ);
//! * incoming decreasing adjustments that we registered after their term (п. 192.1 абз. 5,
//!   п. 201.10 ПКУ).

pub mod closing;
pub mod queries;
pub mod reports;
pub mod rules;

use engine::ModuleBuilder;

/// Registers the closing step `vat.control` and the reports of the controls (`vat.control`,
/// `vat.first_event`).
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    closing::register(m);
    reports::register(m);
    rules::register(m);
}
