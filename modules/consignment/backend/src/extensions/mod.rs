//! What the module adds to core cards that it does not own: one file per target, with its fields
//! and behaviour together.
//!
//! * [`contract`]: the fee of a commission agent and the term of the agent's report on the contract
//!   card.

pub mod contract;

use engine::ModuleBuilder;

/// Registers the extensions.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.extend::<contract::AgentOnContract>();
}
