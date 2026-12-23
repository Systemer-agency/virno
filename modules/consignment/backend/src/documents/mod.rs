//! The module's documents: one folder per document with its metadata, checks, posting and print
//! form.

pub mod agent_stock_writeoff;
pub mod codes;
pub mod common;
pub mod consignment_report;
pub mod consignment_return;
pub mod consignment_transfer;
pub(crate) mod derived;
mod lines;
pub mod min_base;
pub mod processing_receipt;
pub mod processing_return;
pub mod processing_transfer;

pub use codes::*;

use engine::ModuleBuilder;

/// Registers the document types with their print forms, in the order of the menu.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    derived::register(m);
    consignment_transfer::register(m);
    consignment_report::register(m);
    consignment_return::register(m);
    processing_transfer::register(m);
    processing_receipt::register(m);
    processing_return::register(m);
    agent_stock_writeoff::register(m);
}
