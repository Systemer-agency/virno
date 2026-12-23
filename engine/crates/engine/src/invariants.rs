//! `engine::invariants`: the platform's framework for the rules of the books, and the rules of the
//! accounting core's shared registers.

pub use crate::accounting::invariants::{
    BANK_ACCOUNTS, CASH_DESK_ACCOUNTS, CUSTOMER_ACCOUNTS, LEDGER_NORM,
    OPENING_ACCOUNT_ONLY_OPENING_DOCS, SUPPLIER_ACCOUNTS, StockZeroQtyZeroAmount,
    cash_matches_ledger, core_invariants, is_stock_account, settlements_match_ledger,
    stock_matches_ledger,
};
pub use crate::platform::integrity::*;
