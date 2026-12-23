//! The catalogue of the `closing` module's notices (the frame is `engine::notice`): notices of the
//! closing steps ([`steps`]), of the documents, the policy and the extensions ([`documents`]) and
//! of the tax form packages ([`forms`]). One accounting question has one code wherever it is shown:
//! the profit tax regime that conflicts with the policy is the same notice on the step, on
//! `policy.set` and in the return package.

pub mod declaration;
pub mod documents;
pub mod forms;
pub mod steps;

pub use declaration::ClosingDeclarationNotice;
pub use documents::ClosingDocNotice;
pub use forms::ClosingFormNotice;
pub use steps::ClosingNotice;

use engine::prelude::*;

/// Registers the catalogues.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.notices::<ClosingNotice>();
    m.notices::<ClosingDocNotice>();
    m.notices::<ClosingFormNotice>();
    m.notices::<ClosingDeclarationNotice>();
}
