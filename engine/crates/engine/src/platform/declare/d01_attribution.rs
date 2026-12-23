//! D01: every object is attributed to the module that registers it. Without the check a module
//! could declare a document, a catalog or a report on behalf of another module, because `build`
//! would take the `module` of the metadata as given.
//!
//! Registrations of documents, catalogs, reports, print forms, processors and catalog extensions
//! call [`object`] with the `module` in their metadata: if it is empty, the builder fills in the
//! registering module; another module is a finding. The `module` field of a document type, a
//! catalog type, a report and a processor is `pub(crate)`, so module code cannot write it (a
//! compiler guarantee, `engine-seal` `metadata_module_written.rs`). For these, the check only tests
//! the core and the constructors of the test features (`DocumentTypeMeta::new`); for a print form
//! and a catalog extension it is the actual guard. The policy is not checked here:
//! `PolicyOption.module` is the key of the section, not a module (D03 checks the sections).

use super::{Check, Mode, push};
use crate::app::AppBuilder;

/// An object on behalf of another module is an error of `build`.
pub(crate) const MODE: Mode = Mode::Error;

/// `kind` is the Ukrainian name of the kind (`документ`), `key` the kind as used in the key of the
/// finding (`document`), and `declared` the module the metadata name.
pub(crate) fn object(b: &mut AppBuilder, kind: &str, key: &str, code: &str, declared: &str) {
    if b.current_module.is_empty() || declared.is_empty() || declared == b.current_module {
        return;
    }
    push(
        b,
        Check::D01,
        MODE,
        format!("{key}:{code}"),
        format!("{kind} «{code}» оголошено від імені модуля «{declared}»"),
    );
}
