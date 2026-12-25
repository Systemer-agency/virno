//! The ports the module provides: the usage of an asset (`engine::ports::AssetUsage`), so that the
//! objects other modules link to the card of an asset (the objects of local taxes) know whether it
//! is in use without depending on this crate; the tax figures of the assets
//! (`engine::ports::AssetTaxes`) for the profit tax and the deferred tax of the closing module; the
//! disposal of an asset in use by a document of another module (`engine::ports::AssetDisposals`:
//! the return of a finance lease object); and the compensating VAT liabilities in the initial cost
//! (`engine::ports::AssetTaxCost`).

mod asset_disposals;
mod asset_tax_cost;
mod asset_taxes;
mod asset_usage;

use engine::ModuleBuilder;

pub use asset_disposals::DisposalsPort;
pub use asset_tax_cost::TaxCostPort;
pub use asset_taxes::TaxesPort;
pub use asset_usage::UsagePort;

/// Provides the module's ports.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.contribute::<dyn engine::ports::AssetUsage>(UsagePort);
    m.contribute::<dyn engine::ports::AssetTaxes>(TaxesPort);
    m.contribute::<dyn engine::ports::AssetDisposals>(DisposalsPort);
    m.contribute::<dyn engine::ports::AssetTaxCost>(TaxCostPort);
}
