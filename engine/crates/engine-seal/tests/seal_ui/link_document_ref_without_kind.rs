//! A field that refers to a document states the kind of the link. `Ref<T>` is a field value of a
//! catalog only: `Ref<Sale>` of a document marker in a structure does not compile; the field must
//! be `Link<engine::links::Returns, Sale>`.
use engine::typed::{DocFields, Ref};

engine::document_kind!(pub Sale = "shop.sale");

#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct ReturnHeader {
    #[field(label = "Реалізація")]
    pub sale: Option<Ref<Sale>>,
}

fn main() {}
