//! `AnyDocRef` (and a `CapRef` of a document capability) is a field value for the parameters of a
//! report, the rows of a result and the records of a register, but not of a document:
//! `typed_document!` rejects a header with it at compile time (`Link<K, AnyDoc>` states the kind).
use engine::typed::{AnyDocRef, DocFields};

engine::document_kind!(pub Note = "shop.note");

#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct NoteHeader {
    #[field(label = "Документ")]
    pub source: Option<AnyDocRef>,
}

engine::typed_document!(Note => header = NoteHeader);

fn main() {}
