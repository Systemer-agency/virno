//! Documents of the area: `vat.tax_invoice` (ПН), `vat.tax_adjustment` (РК), `vat.incoming_tax_invoice`
//! (реєстрація вхідної ПН) and `vat.incoming_tax_adjustment` (реєстрація вхідного РК). Every document
//! is one folder with its print forms; [`common`] holds what several of them share, [`incoming`]
//! the registered tax credit of a contract against the first event of purchases, [`rows`] the
//! table of goods and services.

pub mod based_on;
pub mod common;
pub mod derived;
pub mod generator;
pub mod incoming;
pub mod incoming_tax_adjustment;
pub mod incoming_tax_invoice;
pub mod numbering;
pub mod rows;
pub mod tax_adjustment;
pub mod tax_invoice;
pub mod unit_codes;

pub use common::{
    ADJUSTMENT_REASONS, adjustments_of, contract_currency, contract_key, currency_of_contract,
    deal_key, invoice_basis, open_amount, register_sums, vat_tax,
};
pub use incoming::registered_incoming;
pub use incoming_tax_adjustment::{
    ADJUSTMENT_KINDS_IN, IncomingDeadline, IncomingTaxAdjustment, incoming_deadline,
};
pub use incoming_tax_invoice::IncomingTaxInvoice;
pub use tax_adjustment::{
    ADJUSTMENT_KINDS, TaxAdjustment, adjusts_reverse_charge, decrease_entry, decrease_registered_on,
};
pub use tax_invoice::{
    CONSOLIDATED_KINDS, FIRST_EVENT_BASIS, TaxInvoice, is_reverse_charge, reverse_charge_cover,
    reverse_charge_refusal,
};

use engine::ModuleBuilder;
use engine::typed::Kind;

pub const TAX_INVOICE: &str = <TaxInvoice as Kind>::CODE;
pub const TAX_ADJUSTMENT: &str = <TaxAdjustment as Kind>::CODE;
pub const INCOMING: &str = <IncomingTaxInvoice as Kind>::CODE;
pub const INCOMING_ADJUSTMENT: &str = <IncomingTaxAdjustment as Kind>::CODE;

/// The rule for the movements that the law dates by another event than the date of the document:
/// the registration in ЄРПН (a decreasing adjustment, пп. 192.1.1 ПКУ, the last paragraph; the
/// credit of a tax invoice of type 14, п. 198.2, 198.6, 208.2) and the first event of the purchases
/// (the credit of a registered incoming tax invoice, п. 198.2). Such a date is never earlier than
/// the document (`engine.movement_date_in_operation_period`): the tax invoice, the adjustment and
/// the incoming tax invoice are its legal operations (on their handles).
pub(crate) const DATED_BY_EVENT: &str =
    engine::accounting::invariants::MOVEMENT_DATE_IN_OPERATION_PERIOD;

/// Registers the documents, each followed by its print forms (the forms keep their order:
/// `vat.tax_invoice`, `vat.adjustment`).
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    derived::register(m);
    tax_invoice::register(m);
    tax_adjustment::register(m);
    incoming_tax_invoice::register(m);
    incoming_tax_adjustment::register(m);
}
