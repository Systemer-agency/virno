//! A resource in a currency names the dimension of its currency: a register of
//! settlements adds dollars of one contract to euros of another otherwise.
use engine::kernel::CurAmount;
use engine::kinds::Contract;
use engine::typed::{Ref, RegisterRecord};

#[derive(RegisterRecord)]
#[register(code = "probe", label = "Проба", balance)]
struct Move {
    #[dim(label = "Договір")]
    contract: Ref<Contract>,
    #[resource(label = "Сума у валюті")]
    cur_amount: CurAmount,
}

fn main() {}
