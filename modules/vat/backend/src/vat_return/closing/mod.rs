//! What the VAT return adds to the closing of a month of the core.

pub mod snapshot;

use engine::ModuleBuilder;

pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    snapshot::register(m);
}
