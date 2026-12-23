//! Compile-fail tests of the module boundaries of typed references. This module depends only on the
//! engine, so its structures cannot name the type marker of another module (here «Списання з
//! банківського рахунку» of `mod-cash`, which really exists), and a reference to that type is a
//! capability (`CapRef`). `App::build` rejects a marker that the module declares itself for another
//! module's type (`engine/tests/it/typed_guarantees.rs`). The guarantees of the macros are in
//! `engine/tests/typed_ui`.
//!
//! ```text
//! cargo test -p mod-localtax --test typed_ui
//! TRYBUILD=overwrite cargo test -p mod-localtax --test typed_ui
//! ```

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

#[test]
fn a_module_does_not_reach_the_types_of_another_module() {
    let t = trybuild::TestCases::new();
    t.compile_fail("tests/typed_ui/*.rs");
}

/// The expected messages do not quote the standard library sources: the compiler shows them only
/// where `rust-src` is installed, so with such a line the gate and an agent would disagree. A
/// guarantee checked in a `const` stops the evaluation in this workspace's code
/// (`engine::norms::keys::kind_is`), not through `assert!`.
#[test]
fn the_expected_messages_do_not_depend_on_rust_src() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/typed_ui");
    for entry in std::fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|e| e == "stderr") {
            let text = std::fs::read_to_string(&path).unwrap();
            assert!(
                !text.contains("$RUST/"),
                "{} quotes the sources of the standard library",
                path.display()
            );
        }
    }
}
