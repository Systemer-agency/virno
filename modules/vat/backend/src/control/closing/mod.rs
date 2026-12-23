//! The closing step of the module.

pub mod vat_control;

use engine::ModuleBuilder;

pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.closing_step(vat_control::VatControlStep);
}
