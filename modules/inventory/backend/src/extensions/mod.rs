//! What the module adds to objects it does not own, one file per target.
//!
//! * [`item`]: the regrading offset group on the card of a core item (Положення № 879, розд. IV
//!   п. 5).

pub mod item;

use engine::ModuleBuilder;

/// Registers the extensions.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.extend::<item::RegradingOfItem>();
}
