//! The register of the module that the supplier's tax invoice moves (`Cap::TaxInvoice(Supplier)`):
//! the compensating liabilities of п. 199.1 ПКУ of a purchase of assets join their tax cost through
//! the port of the module (`engine::ports::AssetTaxCost`, [`crate::ports::TaxCostPort`]). The module
//! of the register grants it to every type with the capability
//! (`engine.movement_register_granted`), as [`super::disposal_docs`] does for a disposal.

use engine::caps::refs;
use engine::extension::{Extension, RegisterKey};
use engine::typed::{ByCap, NoFields, NoTables};

use crate::registers::TaxRecord;

/// The grant of the tax register to the documents with `Cap::TaxInvoice(Side::Supplier)`.
pub struct AcquisitionTaxRegisters;

impl Extension for AcquisitionTaxRegisters {
    type On = ByCap<refs::SupplierTaxInvoice>;
    type Fields = NoFields;
    type Tables = NoTables;
    const MOVES: &'static [RegisterKey] = &[RegisterKey::of::<TaxRecord>()];
}
