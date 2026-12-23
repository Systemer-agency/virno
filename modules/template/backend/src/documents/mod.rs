//! The module's documents, one folder per document type with everything about it: metadata,
//! recalculation, checks, posting and print forms (`print/`).
//!
//! * [`template.operation`] «Операція відповідального зберігання»: the custodian accepts an owner's
//!   values (Дт 023) or gives them back (Кт 023); its print form is the acceptance act.

pub mod template_operation;

use engine::ModuleBuilder;

/// Registers the document types with their print forms, in the order of the section page.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    template_operation::register(m);
}
