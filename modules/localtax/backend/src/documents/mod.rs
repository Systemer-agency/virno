//! Quarterly calculations entered by the accountant, one folder per document type with its print
//! form:
//!
//! * «Розрахунок екологічного податку» [`localtax.eco_tax_calc`] — emissions of a stationary source
//!   for a quarter;
//! * «Розрахунок рентної плати за воду» [`localtax.water_rent_calc`] — the volume taken from a
//!   water source for a quarter.

pub mod common;
pub mod eco_tax_calc;
pub mod water_rent_calc;

pub use eco_tax_calc::ECO_DOC;
pub use water_rent_calc::WATER_DOC;

use engine::ModuleBuilder;

/// The document types of the module (the print samples, `setup::samples`).
pub const TYPES: &[&str] = &[ECO_DOC, WATER_DOC];

pub fn register(m: &mut ModuleBuilder<'_>) {
    eco_tax_calc::register(m);
    water_rent_calc::register(m);
}
