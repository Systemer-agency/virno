//! An amount of a structure in a currency does not add up with hryvnias: through a rate only
//! (`FxRate::convert`).
use engine::kernel::{Amount, CurAmount};
use engine::kinds::Contract;
use engine::typed::{DocFields, Ref};

#[derive(DocFields)]
struct Header {
    #[field(label = "Договір")]
    contract: Option<Ref<Contract>>,
    #[field(label = "Сума", currency_of = Self::F.contract)]
    amount: CurAmount,
    #[field(label = "Сума, грн")]
    amount_uah: Amount,
}

fn total(h: &Header) -> Amount {
    h.amount + h.amount_uah
}

fn main() {}
