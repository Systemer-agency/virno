//! The ports the module provides: the explanation of the 643 debit on contracts with a commission
//! agent (`engine::ports::VatLiabilityExplainer`), so that the VAT control of the books does not
//! report the VAT of goods still at the agent.

mod vat_liability;

use engine::prelude::*;

pub use vat_liability::GoodsAtAgents;

/// Provides the module's ports.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.contribute::<dyn engine::ports::VatLiabilityExplainer>(GoodsAtAgents);
}
