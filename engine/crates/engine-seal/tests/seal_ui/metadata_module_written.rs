//! The owner of an object is the module whose verb registers it. The
//! field `module` of the metadata of a document type, a catalog type, a report, a processor and an
//! item of the menu is the core's to write: a module that wrote another module's code into it
//! declared its object on behalf of that module (D01 found it at `build`); now it does not
//! compile.
use engine::meta::{CatalogTypeMeta, DocumentTypeMeta, ReportMeta};
use engine::ProcessorMeta;

fn metadata() {
    let mut doc = DocumentTypeMeta::of("shop.invoice", "Рахунок", "Рахунки");
    doc.module = "bank".to_string();
    let mut item = CatalogTypeMeta::of("shop.item", "Товар", "Товари");
    item.module = "bank".to_string();
    let mut report = ReportMeta::of("shop.sales", "Продажі");
    report.module = "bank".to_string();
    let mut run = ProcessorMeta::new("shop.run", "Обробка", "sales", 1);
    run.module = "bank".to_string();
}

fn main() {
    let _ = metadata;
}
