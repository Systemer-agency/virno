//! Documents of the module: the transfer, the write-off, the free transfer and the free receipt,
//! the surplus, the inventory count, the regrading offset and the write-down of inventories to net
//! realisable value. Each document type has its own folder with everything about it: the structure
//! and the metadata, the recalculation, the checks, the posting, its fill commands and its print
//! forms (`print/`); [`common`] holds what several documents share. Each type has its marker
//! (`StockTransfer`, …), and its header and rows are structures.
//!
//! The print forms carry the mandatory details of a primary document (Art. 9 of Law 996-XIV) and
//! follow the rules of the inventory count of «Положення про інвентаризацію активів та зобов'язань»
//! (наказ Мінфіну від 02.09.2014 № 879); the helpers that several forms share are in
//! `print/common.rs`.

pub(crate) mod common;
pub mod derived;
pub mod free_receipt;
pub mod free_transfer;
pub mod inventory_count;
pub mod inventory_writedown;
pub mod regrading_offset;
pub mod stock_surplus;
pub mod stock_transfer;
pub mod stock_writeoff;

pub use free_receipt::{FreeReceipt, FreeReceiptType};
pub use free_transfer::{FreeTransfer, FreeTransferType};
pub(crate) use inventory_count::count_lines;
pub use inventory_count::{FILL_COUNT, InventoryCount, InventoryCountType, fill_count};
pub use inventory_writedown::{
    FILL_WRITEDOWN, InventoryWritedown, InventoryWritedownType, RESTORATION_ACCOUNT, RowEstimate,
    WRITEDOWN_ACCOUNT, fill_writedown, row_effects,
};
pub use regrading_offset::{RegradingOffset, RegradingOffsetType};
pub use stock_surplus::{StockSurplus, StockSurplusType};
pub use stock_transfer::{StockTransfer, StockTransferType};
pub(crate) use stock_writeoff::reason_label;
pub use stock_writeoff::{
    RECOVERY_INCOME_ITEM, StockWriteoff, StockWriteoffType, WRITEOFF_ACCOUNTS,
};

use engine::ModuleBuilder;
use engine::typed::Kind;

/// Registers the document types with their print forms, in the order of the section page.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    derived::register(m);
    stock_transfer::register(m);
    stock_writeoff::register(m);
    free_receipt::register(m);
    free_transfer::register(m);
    stock_surplus::register(m);
    inventory_count::register(m);
    regrading_offset::register(m);
    inventory_writedown::register(m);
}

/// The document types of the module that move the stock of the core: every document of the module
/// except the inventory count. They move the accounts of class 2 per warehouse and item (МР № 2
/// п. 5.3). The inventory count itself moves nothing: its write-off and surplus do. Each type
/// declares it on its handle (`engine::stock::MovesStock::moves_stock`, the legal operations of the
/// mirror of the stock).
pub(crate) const MOVING_TYPES: &[&str] = &[
    StockTransfer::CODE,
    StockWriteoff::CODE,
    FreeTransfer::CODE,
    StockSurplus::CODE,
    FreeReceipt::CODE,
    RegradingOffset::CODE,
    InventoryWritedown::CODE,
];
