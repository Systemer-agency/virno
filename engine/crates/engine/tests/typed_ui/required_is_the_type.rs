//! The type sets the required flag: `#[field(required)]` on an `Option` would say «required» in the
//! metadata while reading accepts a blank.
use engine::kernel::Amount;
use engine::typed::DocFields;

#[derive(DocFields)]
struct Header {
    #[field(label = "Сума", required)]
    amount: Option<Amount>,
}

fn main() {}
