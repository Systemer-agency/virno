//! Reads shared by several parts of the module: the balance of our inventories at an agent
//! ([`agent_stock`]) and the transfers of a contract still at the agent ([`transfers`], the basis
//! for the VAT of a price difference and the default price of a return).

pub mod agent_stock;
pub mod transfers;
