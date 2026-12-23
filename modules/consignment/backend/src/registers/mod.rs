//! The module's register [`consignment.stock_at_agents`]: one file with its record, its declaration
//! as a valued register and its mirror on 283 / 206.

pub mod stock_at_agents;

pub use stock_at_agents::{AgentStockRecord, STOCK_AT_AGENTS};

use engine::ModuleBuilder;
use engine::accounting::invariants::ValuedZeroQtyZeroAmount;
use engine::core_docs::OpeningContributors;
use engine::stock::ValuedRegisters;

use crate::model::CONTRACT_KINDS;

/// Registers the register, its valuation and its mirror; declares the documents of the module
/// that legally move `stock` (the rules of the core).
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    // Declares the valuation of the register, with its rule «quantity 0 ⇒ amount 0», before the
    // register and its mirror, so the rules keep that order.
    let valued = stock_at_agents::valued();
    m.contribute::<ValuedRegisters>(valued);
    if let Some(decl) = valued.zero_rule {
        m.rule(ValuedZeroQtyZeroAmount { valued, decl });
    }
    m.register(stock_at_agents::def())
        .mirror(stock_at_agents::mirror());
    // Adds the «Запаси в комісіонерів і переробників» tab to «Введення залишків», derived from the
    // mirror: it has the same rows as 283 / 206 in «Залишки по рахунках».
    m.contribute::<OpeningContributors>(engine::core_docs::MirrorOpening {
        register: STOCK_AT_AGENTS,
        table: stock_at_agents::OPENING_TAB,
        label: stock_at_agents::LABEL,
        contract_kinds: CONTRACT_KINDS,
    });
    // The documents that move the stock of the core and its settlements declare it on their handles
    // (`crate::documents`).
}
