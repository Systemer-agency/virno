//! A party is the deal party (`settles`) or an additional one (`extra`), not both.
use engine::kinds::Counterparty;
use engine::typed::{DocFields, Ref};

#[derive(DocFields)]
struct Header {
    #[field(party(role = LESSOR, settles, extra))]
    lessor: Ref<Counterparty>,
}

fn main() {}
