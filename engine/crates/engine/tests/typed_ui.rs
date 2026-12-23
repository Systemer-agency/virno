//! The guarantees of the domain model as code that does not compile: without these tests, «a
//! compile error» would only be a promise. Every file of `typed_ui/` must fail with the error in
//! its `.stderr`.
//!
//! ```text
//! cargo test -p engine --test typed_ui                       # check
//! TRYBUILD=overwrite cargo test -p engine --test typed_ui    # accept new messages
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

#[test]
fn the_guarantees_of_the_types_do_not_compile_when_broken() {
    let t = trybuild::TestCases::new();
    t.compile_fail("tests/typed_ui/*.rs");
}

/// The expected messages do not quote the sources of the standard library: the compiler shows them
/// only where `rust-src` is installed, so such a line would make two checkouts disagree. A
/// guarantee checked in a `const` stops the evaluation in this workspace's code
/// (`engine::norms::keys::kind_is`), not by `assert!`.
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
