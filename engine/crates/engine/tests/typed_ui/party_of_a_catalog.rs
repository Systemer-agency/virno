//! A party is a field of a document (its header or a row): a catalog card has none.
use engine::kinds::Counterparty;
use engine::typed::{CatalogFields, Ref};

#[derive(CatalogFields)]
struct Card {
    #[field(label = "Постачальник", party(role = SUPPLIER))]
    supplier: Option<Ref<Counterparty>>,
}

fn main() {}
