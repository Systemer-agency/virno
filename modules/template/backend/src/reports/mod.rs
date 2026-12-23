//! The module's reports, one per file; a report with its own print form is a folder with the form
//! in `print/`. A report without its own form prints with the generic form `generic_report` of the
//! crate `print`.
//!
//! | code | report |
//! |---|---|
//! | `template.statement` | Відомість цінностей на відповідальному зберіганні |

pub mod template_statement;

pub use template_statement::{TEMPLATE_STATEMENT, TemplateStatement};

use engine::ModuleBuilder;

/// Registers the reports. The statement is closed: its placement in the module's section only shows
/// it there, and access comes from a brick that names it, that is, «Звіти ГК» and the module's
/// brick (`crate::model::access`).
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.report(TemplateStatement).restricted();
}
