//! Integration tests of the VAT module: one test binary.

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
mod compensated_goods;
mod control;
mod declaration;
mod documents;
mod erpn;
mod first_event;
mod golden_atv;
mod golden_xml;
mod incoming_adjustment;
mod invariants;
mod outputs;
mod print_forms;
mod retail;
mod rules;
mod stored_damage;
