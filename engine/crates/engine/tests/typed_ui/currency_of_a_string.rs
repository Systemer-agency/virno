//! The currency field of an amount is named by its identifier, not by a string: a typo is then a
//! compile error, and the identifier shows what the field is.
use engine::kernel::CurAmount;
use engine::typed::DocFields;

#[derive(DocFields)]
struct Header {
    #[field(label = "Сума", currency_of = "contract")]
    amount: CurAmount,
}

fn main() {}
