//! Two fields of one structure with one JSON key.
use engine::kernel::Amount;
use engine::typed::DocFields;

#[derive(DocFields)]
struct Header {
    #[field(label = "Сума")]
    amount: Option<Amount>,
    #[field(label = "Сума з ПДВ", rename = "amount")]
    gross: Option<Amount>,
}

fn main() {}
