//! The place of an object in the menu is declared by the handle of the
//! verb that registers it (`m.document(X).place(section, order)`), not by its metadata: the
//! metadata of a type have neither `.section(..)` nor `.place(..)`, nor a field of placements to
//! write.
use engine::meta::{CatalogTypeMeta, DocumentTypeMeta, Placement, ReportMeta};

fn metadata() {
    let _ = DocumentTypeMeta::of("shop.invoice", "Рахунок", "Рахунки").section("sales", 10);
    let _ = CatalogTypeMeta::of("shop.item", "Товар", "Товари").section("sales", 20);
    let _ = ReportMeta::of("shop.sales", "Продажі").section("sales", 30);
    let _ = ReportMeta::of("shop.sales", "Продажі").place(Placement::new("sales", "reports", 30));
    let mut doc = DocumentTypeMeta::of("shop.invoice", "Рахунок", "Рахунки");
    doc.placements.push(Placement::new("sales", "documents", 10));
}

fn main() {
    let _ = metadata;
}
