//! The ports the module provides. Shops at sale prices (`engine::stock::RetailPricing`): through
//! this port trade receives goods straight into a shop and inventory rejects its documents for a
//! shop, without depending on this crate. The group of a Z-report's daily tax invoice
//! (`engine::vat::daily_invoice`): the VAT module uses it to issue its tax invoices of type 11.

mod retail_pricing;

use engine::prelude::*;

use crate::documents::retail_sales_report::RetailSalesReport;

pub use retail_pricing::Shops;

/// Provides the ports of the module (a purchase received into a shop through the port moves the
/// registers of the shop: the extension `crate::extensions::purchase`).
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.contribute::<dyn engine::stock::RetailPricing>(Shops);
    // The module's option `retail.taxInvoiceGrouping` (п. 201.4 ПКУ) decides which Z-reports of a
    // day share a tax invoice of type 11; the VAT module does not read it itself.
    let group: engine::vat::DailyGroup = crate::model::policy::daily_invoice_group;
    m.contribute::<engine::vat::DailyInvoiceGroups>(
        engine::app::ByDocType::of::<RetailSalesReport>(group),
    );
}
