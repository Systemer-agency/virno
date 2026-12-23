//! The JSON-RPC methods of printing (`print.*`) as use cases.

mod catalog_item;
mod document;
mod form_list;
mod report;
mod report_xlsx;

pub use catalog_item::{PrintCatalogItem, PrintCatalogItemInput};
pub use document::{PrintDocument, PrintDocumentInput};
pub use form_list::{PrintFormList, PrintFormsInput};
pub use report::{PrintReport, PrintReportInput};
pub use report_xlsx::{PrintReportXlsx, PrintReportXlsxInput};

use engine::ModuleBuilder;

pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.usecase(PrintFormList)
        .usecase(PrintDocument)
        .usecase(PrintReport)
        .usecase(PrintReportXlsx)
        .usecase(PrintCatalogItem);
}
