//! A typo in the name of a field of a condition of visibility.
use engine::meta::Condition;
use engine::typed::{DocFields, FieldSet};
use engine::kernel::Amount;

#[derive(DocFields)]
struct Header {
    #[field(label = "У валюті")]
    foreign: bool,
    #[field(label = "Курс", visible_when(Condition::field_in(Self::F.foriegn, &["true"])))]
    rate: Option<Amount>,
}

fn main() {
    let _ = Header::field_metas();
}
