//! The ports the module provides, so that other modules do not depend on this crate or name its
//! documents and methods: the VAT return of a month (`engine::ports::VatReturn`), for the closing
//! module to show the declaration; the issued tax invoices with their state in ЄРПН
//! (`engine::ports::IssuedTaxInvoices`), for the journal of the Z-reports of retail; the supplier's
//! tax invoices of a purchase (`engine::ports::PurchaseTaxInvoices`), for a return to the supplier;
//! the roles of the VAT entries of the tax documents (`engine::ports::VatPostingRoles`); and
//! whether a tax invoice of type 14 may be drawn up on a document
//! (`engine::ports::ReverseChargeStatus`).

mod reverse_charge;
mod tax_invoices;
mod vat_return;
mod vat_roles;

use engine::ModuleBuilder;

pub use reverse_charge::ReverseChargeRefusal;
pub use tax_invoices::{SupplierTaxInvoices, TaxInvoices};
pub use vat_return::Declarations;
pub use vat_roles::TaxDocumentRoles;

/// Provides the module's ports.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.contribute::<dyn engine::ports::VatReturn>(Declarations);
    m.contribute::<dyn engine::ports::IssuedTaxInvoices>(TaxInvoices);
    m.contribute::<dyn engine::ports::PurchaseTaxInvoices>(SupplierTaxInvoices);
    // Provides the roles of the VAT entries of the tax documents.
    m.contribute::<dyn engine::ports::VatPostingRoles>(TaxDocumentRoles);
    // Provides the refusal of the tax invoice of type 14 for the warning of a purchase.
    m.contribute::<dyn engine::ports::ReverseChargeStatus>(ReverseChargeRefusal);
}
