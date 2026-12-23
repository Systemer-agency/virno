//! The `consignment` module's own rules: the catalogue of its notices ([`notices`]). The rules of
//! the books for its documents are core invariants declared on the document handles (`documents`).

pub mod notices;

use engine::prelude::*;

/// Registers the catalogue of the notices.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.notices::<notices::ConsignmentNotice>();
}
