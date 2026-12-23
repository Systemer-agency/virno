//! The compiler's guarantee: an over-ledger module depends on `module-sdk` alone, so code in it
//! that posts does not compile. Every file in `extension_ui/` must fail with the error in its
//! `.stderr`:
//!
//! * `registrar_has_no_ledger_verbs`: the registrar has no `closing_step`, `document`, `policy`,
//!   `rule` or `calculator`;
//! * `engine_is_out_of_reach`: the module cannot name `engine::…`, because the crate is not a
//!   dependency;
//! * `no_regulated_analytic_type`: an analytic type declaration has no «Регламентований»;
//! * `sdk_major_mismatch`: a module that needs `sdk = "2.x"` does not compile (`sdk_requirement!`);
//! * `report_gets_no_commands`: a report gets a `ReadHost`, so a command does not compile in it.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failed step stops the test with its message; the rules guard \
              the production code"
)]

#[test]
fn a_module_over_the_books_cannot_write_the_books() {
    let t = trybuild::TestCases::new();
    t.compile_fail("tests/extension_ui/*.rs");
}

/// The expected messages do not quote the sources of the standard library: they are shown only
/// where `rust-src` is installed (as `engine-seal/tests/seal_ui.rs`).
#[test]
fn the_expected_messages_do_not_depend_on_rust_src() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/extension_ui");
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
