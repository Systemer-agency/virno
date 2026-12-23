//! A link refers to a document: a marker of a module's document, `ByCap<C>` or `AnyDoc`. A catalog
//! marker cannot be the target of a link (its reference is `Ref<T>`).
use engine::kinds::Counterparty;
use engine::links::Mentions;
use engine::typed::{DocFields, Link};

#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct NoteHeader {
    #[field(label = "Контрагент")]
    pub counterparty: Option<Link<Mentions, Counterparty>>,
}

fn main() {}
