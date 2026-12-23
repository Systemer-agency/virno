//! The rules of the stock service that hold for every valued register: the core registers them once
//! for `stock` and for the registers that modules declare ([`super::ValuedRegister`]).
//!
//! * [`batch`] — `engine.batch_nonnegative`: a batch never goes below zero and has no cost without
//!   quantity (НП(С)БО 9 п. 16, 20; МР № 2 п. 5.3);
//! * [`requests`] — `engine.costing_requests_valued`: the provider values every costing request of
//!   a document for its whole quantity (НП(С)БО 9 п. 16).
//!
//! «Quantity 0 ⇒ amount 0» per place and item is checked by `engine.stock_zero_qty_zero_amount` for
//! `stock` and by the rule of [`super::ValuedRegister::zero_rule`] for a module register. «The cost
//! written off = a full recalculation» is `inventory.costing.incremental_equals_full`, which the
//! core derives from the provider's calculator (`Calculator::verify`).

pub mod batch;
pub mod requests;

pub use batch::{BATCH_NONNEGATIVE, BatchNonnegative};
pub use requests::{COSTING_REQUESTS_VALUED, CostingRequestsValued};

use crate::platform::integrity::Invariant;

/// The rules of the stock service, in the order of the catalogue (the core registers them with
/// its own rules, `crate::accounting::invariants::core_invariants`).
pub fn rules() -> Vec<Box<dyn Invariant>> {
    vec![Box::new(BatchNonnegative), Box::new(CostingRequestsValued)]
}
