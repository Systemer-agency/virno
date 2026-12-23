//! A service document (`month_closing`) is hidden from the journals and the creation menus. Only
//! the core may mark a type this way: a module that hid its document from the menu would leave
//! nobody able to reach it.
use engine::meta::DocumentTypeMeta;

fn metadata() {
    let _ = DocumentTypeMeta::of("shop.close", "Закриття", "Закриття").system();
    let mut doc = DocumentTypeMeta::of("shop.close", "Закриття", "Закриття");
    doc.system = true;
}

fn main() {
    let _ = metadata;
}
