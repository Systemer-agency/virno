//! The currency of an amount is a reference to a currency or to an object with a currency, or a
//! code, but not text or a number.
use engine::kernel::CurAmount;
use engine::typed::DocFields;

#[derive(DocFields)]
struct Header {
    #[field(label = "Примітка")]
    note: Option<String>,
    #[field(label = "Сума", currency_of = Self::F.note)]
    amount: CurAmount,
}

fn main() {}
