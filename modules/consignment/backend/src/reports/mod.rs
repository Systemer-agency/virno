//! The report of the module: [`consignment.agent_stock_balance`].

pub mod agent_stock_balance;

use engine::ModuleBuilder;

/// Registers the report.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.report(agent_stock_balance::AgentStockBalance);
}
