//! The template's integration tests, in one binary. The module runs alone on the core
//! (`engine::testing::TestApp` with the crates `print` and `mod-template`, no other module), with
//! numbers computed by hand. The module's accounting scenarios run on the full application plus the
//! module.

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

mod based_on;
mod calculator;
mod checklist;
mod closing;
mod extension;
mod norms;
mod points;
mod posting;
mod print_form;
mod report_and_method;
mod rules;
mod settings;
mod support;
mod validation;
