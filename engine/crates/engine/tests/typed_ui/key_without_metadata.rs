//! A search key needs the metadata of its field.
use engine::kinds::Counterparty;
use engine::typed::{DocFields, Ref};

#[derive(DocFields)]
struct Header {
    #[field(key, no_meta)]
    counterparty: Option<Ref<Counterparty>>,
}

fn main() {}
