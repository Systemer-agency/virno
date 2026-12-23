//! An attribute of a movement is not in the rows of a balance: it is an `Option`
//! or `#[attr(default)]`, never required.
use engine::kernel::Amount;
use engine::kinds::Counterparty;
use engine::typed::{Ref, RegisterRecord};

#[derive(RegisterRecord)]
#[register(code = "probe", label = "Проба", turnover)]
struct Move {
    #[dim(label = "Контрагент")]
    counterparty: Ref<Counterparty>,
    #[resource(label = "ПДВ")]
    vat: Amount,
    #[attr(rename = "vatRate")]
    vat_rate: String,
}

fn main() {}
