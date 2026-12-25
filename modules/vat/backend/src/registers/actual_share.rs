//! Information register `vat.actual_share`: the actual share of the taxable supplies of a calendar
//! year (п. 199.4 ПКУ), in force from the date of the posted «Річний перерахунок частки ПДВ», whose
//! posting writes the record (`vat_return::documents::share_recalc`).
//!
//! The recalculation changes the liabilities charged on the purchases of the year, so whatever reads
//! what is left of their credit depends on it (the VAT of a payable written off,
//! `vat_return::queries::declaration::write_off`). The calculators that read it declare the register
//! ([`engine::Reads::info`]): posting or unposting a recalculation replays them, whichever document
//! was entered first.

use engine::DimFormat;
use engine::typed::{InfoRecordValue, RegisterRecord};
use kernel::VatCreditCoef;

/// The actual share of one year.
#[derive(RegisterRecord, Debug, Clone, PartialEq, Eq)]
#[register(
    code = "vat.actual_share",
    label = "Фактична частка оподатковуваних операцій року",
    info, overlap = exclusive, class = closing_input,
    org_scoped
)]
pub struct ActualShareRecord {
    #[dim(label = "Рік", ctor = code(DimFormat::Text))]
    pub year: String,
    #[value(label = "Частка, %", ctor = decimal)]
    pub share: Option<VatCreditCoef>,
}

/// The code of the register.
pub const ACTUAL_SHARE: &str = <ActualShareRecord as InfoRecordValue>::CODE;

/// The definition of the register.
pub fn register_def() -> engine::info_meta::InfoRegisterDef {
    ActualShareRecord::info_def()
}
