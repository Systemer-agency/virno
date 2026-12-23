//! The step `vat.setup` of the wizard «Нове підприємство», the sample of the print forms and the
//! seeders of the module.

pub mod demo;
pub mod samples;
pub mod samples_share;
pub mod seed;
pub mod wizard;

use engine::ModuleBuilder;

pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    // п. 200¹.3 ПКУ: the opening ΣНакл of the wizard «Нове підприємство»
    m.setup_step(wizard::VatSetup);
    samples::register(m);
    samples_share::register(m);
    seed::register(m);
    demo::register(m);
}
