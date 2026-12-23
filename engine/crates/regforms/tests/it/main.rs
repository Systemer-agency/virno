//! Integration tests of the regulated reports (XML), one module per area, in one binary: each
//! separate test binary links the crate and all its dependencies again (link time and disk).
//!
//! ```text
//! cargo nextest run -p regforms --test it -E 'test(/^rpc::/)'   # the tests of one module
//! cargo test -p regforms --test it -- rpc::                     # the same without nextest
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

mod builder_samples;
mod form_deadlines_and_links;
mod forms;
mod props;
mod rpc;
mod stat_samples;
mod xsd_samples;
