//! Ports of the core: [`retail_pricing`] adapts `engine::stock::RetailPricing` (provider
//! `mod-retail`, optional in the manifest) to the trade documents; [`import_vat`] provides
//! `engine::ports::ImportVat` (the VAT paid at customs) to the VAT module; [`vat_roles`]
//! contributes `engine::ports::VatPostingRoles` (the compensating liabilities of an assigned
//! advance).

pub mod assigned_advances;
pub mod import_vat;
pub mod retail_pricing;
pub mod vat_roles;

/// Provides the module's ports.
pub fn register(m: &mut engine::ModuleBuilder<'_>) {
    assigned_advances::register(m);
    import_vat::register(m);
    vat_roles::register(m);
}
