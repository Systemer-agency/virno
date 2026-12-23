//! The port of the materials in products: the purchase cost of the raw materials that a quantity of
//! a product contains, for columns 6–9 of table 2 of Д4. The materials are «використані в пільгових
//! операціях із постачання» in the month the products made of them are supplied exempt, «а не в
//! момент передачі сировини у виробництво» (виноска *** бланка Д4, наказ № 21 у ред. наказу № 400),
//! whether they were bought for the exempt supplies or with the credit and issued later.
//!
//! The planned cost of the products belongs to the production module, which provides the port
//! (`app.provide::<dyn ProductMaterials>(…)`); the VAT module asks
//! `ctx.port::<dyn ProductMaterials>()` without depending on that crate. Without a provider (an
//! application without production) the lookup returns `None`: no product contains materials.

use kernel::{Amount, Date, Id, Qty};

use crate::error::Result;
use crate::posting::PostingReads;

/// The materials of the products of an organization.
#[engine_macros::scoped]
pub trait ProductMaterials: Send + Sync {
    /// The purchase cost of the materials in `qty` of the item `item` of `org` on `on`: the
    /// material cost items of its planned cost (п. 189.1 ПКУ: the salary and the overhead are not
    /// purchases). Zero for an item without a planned cost (goods, or a product without one).
    fn materials_cost(
        &self,
        ctx: &dyn PostingReads,
        org: &Id,
        item: crate::typed::Ref<crate::accounting::kinds::Item>,
        qty: Qty,
        on: Date,
    ) -> Result<Amount>;

    /// Whether a document of the type `doc_type` issues materials into production (an issue of
    /// materials, or an output that writes its materials off). The compensating liabilities of
    /// п. 198.5 ПКУ that it charges on the materials of an exempt product are not yet a use of the
    /// materials in an exempt supply: Д4 takes them in the month the products are supplied.
    fn issues_materials(&self, doc_type: &str) -> bool;
}
