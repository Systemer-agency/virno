//! Integration tests of the print forms, one module per area, in one binary: each separate test
//! binary links the crate and all its dependencies again (link time and disk).
//!
//! ```text
//! cargo nextest run -p print --test it -E 'test(/^render::/)'   # the tests of one module
//! cargo test -p print --test it -- render::                     # the same without nextest
//! ```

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

mod generic_forms;
mod guide_example;
mod policy_order;
mod registers;
mod render;
mod templates;
mod words_ratchet;
mod xlsx;
