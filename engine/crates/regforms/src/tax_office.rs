//! The taxpayer's tax office (`C_REG`, `C_RAJ`, `C_STI_ORIG`, `HSTI` of a DPS form), read from a
//! card of the `tax_office` catalog in the database. The cards come with the `engine.tax_offices`
//! set of the reference data pack (the `SPR_STI` register, додаток 2 до наказу № 729). The program
//! has no separate copy of the register.

use serde::Serialize;

/// A tax office.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "RegformTaxOffice")]
pub struct TaxOffice {
    /// `C_STI`: 4 digits without the leading zero for regions 1–9 (`2650`, `101`).
    pub c_sti: u32,
    pub c_reg: u32,
    pub c_raj: u32,
    /// `NAME_STI` → `HSTI`.
    pub name: String,
    /// `NAME_RAJ`: the district served.
    pub district: String,
    /// `NAME_REG`.
    pub region: String,
}
