//! `xtask`: the architecture lint of the backend (ce/engine/xtask/README.md). It contains the
//! ratcheted checks, the static rules, the metrics, the plan of checks for a change (`affected`)
//! and the table of reads outside a crate. The crate is standalone: it reads `cargo metadata` and
//! the sources and never builds the application. It is a library as well as the command
//! `cargo xtask`, so that other tools in the repository can use the same checks.
#![allow(
    clippy::wildcard_enum_match_arm,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::as_conversions,
    clippy::string_slice,
    clippy::panic,
    clippy::let_underscore_must_use,
    reason = "a developer tool, not the product: it reads the sources and stops with a message, `_ =>` matches the open enums of the lexer and `serde_json`"
)]

pub mod affected;
// Picks the Flutter client tests that a change reaches, by the graph of the Dart imports.
pub mod checks;
pub mod client_affected;
pub mod lexer;
// Measures the compiler rules.
pub mod lint_census;
pub mod metrics;
// Tools for the author of a module: the manifests, the editions, a new module.
pub mod modules;
// Tracks the backend tests that depend on files outside their crate (`affected` reads the table).
pub mod outside_reads;
pub mod ratchet;
// The static rules: zero tolerance in the gate, no allowlists.
pub mod rules;
pub mod sweep;
/// The naming rule for tables. It is the very file of `store`, so the source checks read the same
/// rule that the declarations compile against.
#[path = "../../crates/store/src/table.rs"]
pub mod table;
// The compressed copies of the web client, a step of `make build-web`.
pub mod web_compress;
pub mod workspace;
