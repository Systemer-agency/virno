//! Integration tests of the inventory module: one test binary.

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
mod costing_average;
mod costing_batches;
mod costing_fifo;
mod documents;
mod incremental_proptest;
mod print_forms;
mod reports;
mod returns_proptest;
mod rpc;
mod rules;
mod stored_damage;
mod transfers;
mod volume;
