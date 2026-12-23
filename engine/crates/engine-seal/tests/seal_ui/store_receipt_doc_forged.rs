//! The witness that a document may receive goods into a shop at sale prices is made only by
//! `engine::stock::store_receipt_doc`, which checks that the document's type declares
//! `STORE_RECEIPT`. A module does not build one bypassing it, so a document of another kind
//! («Надходження ОЗ») has no way to the port of the shops (`RetailPricing::receipt`).
use engine::prelude::*;
use engine::stock::StoreReceiptDoc;

fn forge(doc: &Document) -> StoreReceiptDoc<'_> {
    StoreReceiptDoc(doc)
}

fn main() {
    let _ = forge;
}
