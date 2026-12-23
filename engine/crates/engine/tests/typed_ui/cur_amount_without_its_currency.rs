//! An amount in a currency without the field of its currency: the number alone does not say
//! whether it is dollars or hryvnias.
use engine::kernel::CurAmount;
use engine::typed::DocFields;

#[derive(DocFields)]
struct Header {
    #[field(label = "Сума")]
    amount: CurAmount,
}

fn main() {}
