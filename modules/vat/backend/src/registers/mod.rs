//! The register of the module and its bookkeeping rules ([`ledger`]).

pub mod actual_share;
pub mod ledger;
pub mod vat_invoices;

pub use vat_invoices::REGISTER;

use engine::ModuleBuilder;

pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.register(vat_invoices::register_def());
    m.register(actual_share::register_def());
    ledger::register(m);
    // Documents whose rows the law dates by an event other than the document date declare this on
    // their handles (`crate::invoices::documents::DATED_BY_EVENT`).
}
