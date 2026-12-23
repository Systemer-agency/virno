//! Reports of the module; a report with a print form is a folder with `print/`.

pub mod closing_journal;
pub mod profit_tax_declaration;
pub mod vat_declaration;

use engine::ModuleBuilder;

/// Registers the reports in their order, each with its print form.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.report(closing_journal::ClosingJournalReport);
    profit_tax_declaration::register(m);
    vat_declaration::register(m);
}
