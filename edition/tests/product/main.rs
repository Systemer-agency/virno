//! Tests of the built `ledgerd` of the Community edition: they start its binary
//! (`CARGO_BIN_EXE_ledgerd`), so they live with it and not in `server`, which knows no module and
//! builds no binary. They share one test binary, because each test binary links the whole
//! application.
//!
//! ```text
//! cargo test -p edition-community --test product -- upgrade:: --ignored --nocapture
//! cargo test -p edition-community --test product -- old_bases:: --ignored
//! cargo test -p edition-community --test product -- schema::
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

/// The client of `ledgerd app` in the process, shared with the tests of the server (one file).
#[expect(
    dead_code,
    reason = "shared with the tests of the server; this binary uses a part of it"
)]
#[path = "../../../engine/crates/server/tests/it/app_client.rs"]
mod app_client;
mod fresh_base_norms;
mod helper_reply;
mod old_bases;
mod schema;
mod seed_demo;
mod texts;
mod upgrade;

/// The application of this edition as its binary assembles it (without modules taken off), for
/// the checks in the process next to the binary.
pub fn build_app(db_path: Option<&str>) -> Result<engine::App, server::ServerError> {
    server::build_app_of(&edition_community::EDITION, db_path)
}
