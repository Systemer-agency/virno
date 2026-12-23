//! A movement of the register `cash` is built only with the nature of the money
//! (`engine::cash::CashMove`, `Holder::cash_movement`): a module does not fill in a `cash` record
//! by hand, so no money moves without its record in `money_nature`.
use engine::cash::{CashRecord, HolderKind};
use engine::kernel::{Amount, CurAmount, Currency};

fn forge() -> CashRecord {
    CashRecord {
        kind: HolderKind::Cash,
        account: None,
        currency: Currency::UAH,
        amount: Amount::ZERO,
        cur_amount: CurAmount::zero(Currency::UAH),
    }
}

fn main() {
    let _ = forge;
}
