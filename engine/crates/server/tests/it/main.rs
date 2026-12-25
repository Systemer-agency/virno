//! Server integration tests (HTTP, channels, databases, print, help pages, bug reports), one module
//! per area, in one binary, because each separate test binary would link the crate and all its
//! dependencies again, costing link time and disk.
//!
//! ```text
//! cargo nextest run -p server --test it -E 'test(/^http::/)'   # the tests of one module
//! cargo test -p server --test it -- http::                     # the same without nextest
//! ```
//!
//! `api_docs`, `ownership` (they regenerate committed files) and `scenarios` (a multi-module binary
//! of its own) stay separate binaries. The tests that start the built `ledgerd` are next to its
//! binary, in the edition crate (`edition-community/tests/`: `app_process`, `product`).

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

/// The application these tests run on: the open build, that is, the engine platform and the
/// Community edition (`edition_community::EDITION`; the engine itself knows no modules).
pub fn app_builder() -> engine::AppBuilder {
    server::app_builder_of(&edition_community::EDITION)
}

/// [`app_builder`] assembled with the checks of the server; `db_path` is reported by
/// `system.info.get`.
pub fn build_app(db_path: Option<&str>) -> Result<engine::App, server::ServerError> {
    server::build_app_of(&edition_community::EDITION, db_path)
}

mod absent_module;
mod access_leaf;
mod agent_modules;
mod agents;
mod app_client;
mod artifacts;
mod auth;
mod body_without_session;
mod bug_report;
mod bug_tokens;
mod call_bench;
mod catalog;
mod channels;
mod compression;
mod declarations;
mod delegated;
mod dispatch_names;
mod dry_run_reading;
mod dry_run_review;
mod dry_run_second_look;
mod envelope;
mod envelope_once;
mod escalation;
mod feed;
mod first_password;
mod foreign_file;
mod help_api;
mod help_pages;
mod http;
mod infobase;
mod infobase_volume;
mod local_token;
mod login_by_name;
mod login_refusals;
mod not_a_request;
mod object_ids;
mod offsite;
mod password_sessions;
mod print;
mod profile;
mod raw_params;
mod read_reserve;
mod secrets;
mod section_areas;
mod server_actions;
mod server_admin;
mod shared_dir;
mod signing_keys;
mod sqlite_pool;
mod stateless;
mod stateless_auth;
mod steps_batch;
mod steps_resume;
mod trial_again;
mod trial_queue;
mod trial_reclose;
mod update_check;
mod upgrade_start;
mod viewer_rights;
mod without_session;
