//! The RPC methods of the statement import, one file per method.

mod bank_statement_import;
mod bank_statement_preview;

pub use bank_statement_import::BankStatementImport;
pub use bank_statement_preview::{BankStatementPreview, StatementInput};

use engine::ModuleBuilder;

/// Labels of the params of the statement methods.
pub(crate) const STATEMENT_LABELS: &[(&str, &str)] = &[
    ("content", "Файл виписки"),
    ("format", "Формат виписки"),
    ("post", "Провести створені документи"),
];

/// Registers the methods (before the other methods of the module, as they always were).
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.usecase(BankStatementPreview).usecase(BankStatementImport);
}
