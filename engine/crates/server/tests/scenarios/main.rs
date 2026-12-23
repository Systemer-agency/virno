//! Cross-module integration scenarios with every module registered, through the RPC
//! dispatcher. Expected numbers are computed by hand in the comments.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::as_conversions,
    clippy::wildcard_enum_match_arm,
    clippy::string_slice,
    clippy::let_underscore_must_use,
    reason = "test code: a failed step stops the test with its message; the rules guard \
              the production code"
)]

mod assets;
mod common;
mod contract;
mod payroll;
mod trade_inventory;
mod vat_cycle;
mod year;
