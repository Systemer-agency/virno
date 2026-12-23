//! Integration tests of the cash module, built as one binary, because each separate test binary
//! would link the module and the engine again. One module per area; `common` holds the fixtures.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::as_conversions,
    clippy::wildcard_enum_match_arm,
    clippy::string_slice,
    clippy::let_underscore_must_use,
    reason = "test code (X1-c): a failed step stops the test with its message; the rules guard \
              the production code"
)]

mod common;

mod bank;
mod behaviour;
mod cash_desk;
mod currency;
mod fx_invariants;
mod invariants;
mod late_reference_data;
mod print_advance_report;
mod print_cash_book;
mod print_cash_orders;
mod print_currency_application;
mod print_payment_instruction;
mod reports;
mod statement;
