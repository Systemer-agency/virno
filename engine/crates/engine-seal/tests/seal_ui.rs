//! Holes in integrity that visibility closes. Every file of `seal_ui/` must fail with the error in
//! its `.stderr`: without the test features of `engine` a module has no way to write it. The holes:
//! - the guard of the core tables and the open period; the transformation of the ledger write path
//!   and the recalculation rules of every document; the production calendar as a slot a module
//!   overwrites;
//! - a «read» hook of the closing with a write context, a write through the module's own tables of
//!   `PostingReads::own_tables`, and a write from the invariants of a document or a factory «на
//!   підставі»; `call_read`, the string call of another module's method;
//! - for the calculators: a row of another source, a costing request or the write context itself
//!   through a calculator's `DerivedTx`;
//! - the boundary of the module API: a `ModuleBuilder` has no `Deref` to `AppBuilder`, a module
//!   cannot make a builder or an identity of another module, the arity of a point is sealed, and
//!   the generic verbs say what is missing (`#[diagnostic::on_unimplemented]`);
//! - a hook of the closing gives all of its point: no input of the fingerprint without its `order`,
//!   no check of the year without `check`;
//! - a norm of the legislation is read by its form: a norm «не діє» without a version only as
//!   `Option`, a switch only as «чи діє», a choice only over an enumeration of its variants, and
//!   never by its code as a string;
//! - the owner and the place of an object come from the verb: the metadata of a module have no
//!   `module` to write, no `.section(..)` or placements, and no `system()`;
//! - a posting reads no setting of the program;
//! - the targets of a module's permissions are the constants of the core: no brick or role of the
//!   core from a string, no `*` or «every section» in a role of a module;
//! - the access of a method is checked by what the module declares: no `Access::Resolve` of a
//!   module, no view of the permissions in the reads of posting;
//! - the handler of a method opens only with the proof of a checked call: no handler from the
//!   registry, no key of a call built or asked for outside the access module, no copy or default of
//!   a key or a proof, no mark of a checked call made by module code;
//! - types put the steps of a call in order: no commit without its own transaction's `Sealed` proof
//!   (not of another transaction alive at the same time, not a service write), no seal of a dry
//!   run, no stored answer of a `requestId` before the proof of access, and no proof of the static
//!   part of the access or mark of a checked call with another actor made by module code.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failed step stops the test with its message; the rules guard \
              the production code"
)]

#[test]
fn a_module_cannot_get_around_the_integrity_of_the_books() {
    let t = trybuild::TestCases::new();
    t.compile_fail("tests/seal_ui/*.rs");
}

/// The expected messages do not quote the sources of the standard library: they are shown only
/// where `rust-src` is installed (as `engine/tests/typed_ui.rs`).
#[test]
fn the_expected_messages_do_not_depend_on_rust_src() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/seal_ui");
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
