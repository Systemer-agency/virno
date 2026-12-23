//! The module's rules declared on core templates, besides the rules of its register
//! (`crate::registers`): [`rate_present`], that is `localtax.rate_present` (Т11), requires the
//! council rate for every month in which an object is taxed (the step `localtax.local_taxes` calls
//! it).

pub mod notices;
pub mod rate_present;

use engine::ModuleBuilder;

/// Registers the rules of the module.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.notices::<notices::LocaltaxNotice>();
    m.rule(rate_present::RATE_PRESENT);
}
