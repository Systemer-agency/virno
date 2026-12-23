//! What the module adds to objects it does not own: one file per target, holding both its fields
//! and its behaviour. A change here changes the behaviour of an object of the core or of another
//! module, so this is where the module couples to others, and the file path alone shows it.
//!
//! * [`counterparty`]: the safekeeping contract on the card of a core counterparty.

pub mod counterparty;

use engine::ModuleBuilder;

/// Registers the extensions.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.extend::<counterparty::TemplateContract>();
}
