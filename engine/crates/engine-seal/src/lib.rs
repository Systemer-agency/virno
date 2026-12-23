//! Proves that the engine's public surface is closed: each call a module could use to bypass the
//! integrity of the books must fail to compile. The same applies to a notice declared without its
//! spec and to a notice catalogue built without `engine::notices!` (`notices_*.rs`). The cases are
//! `tests/seal_ui/*.rs`, each with the expected error in its `.stderr` (`tests/seal_ui.rs`); add
//! new checks there.
//!
//! This is a separate crate because `engine` has a dev-dependency on itself with the `test-stubs`
//! feature, so its own doctests and trybuild cases see the test-only API. This crate depends on
//! `engine` without that feature, and trybuild compiles the cases in a separate project with this
//! crate's dependencies, that is, against the engine as `ledgerd` links it.
//!
//! ```text
//! cargo test -p engine-seal                          # check
//! TRYBUILD=overwrite cargo test -p engine-seal       # accept new messages (review them)
//! ```
