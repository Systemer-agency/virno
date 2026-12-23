//! A role of a party is a constant: a role the kernel does not have (a typo) does not compile
//! (a role of a module is a path, `role = crate::roles::X`).
use engine::kinds::Counterparty;
use engine::typed::{DocFields, Ref};

#[derive(DocFields)]
struct Header {
    #[field(label = "Покупець", party(role = BUYR, settles))]
    counterparty: Ref<Counterparty>,
}

fn main() {}
