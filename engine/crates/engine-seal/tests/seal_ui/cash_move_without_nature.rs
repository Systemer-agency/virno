//! The constructor of a money movement takes the nature of the money: a module that forgets it does
//! not compile (the classifier of a single tax payer's income never guesses it from the code of an
//! operation).
use engine::cash::{CashMove, HolderKind};
use engine::kernel::Currency;

fn forge() -> CashMove {
    CashMove::of(HolderKind::Cash, None, Currency::UAH)
}

fn main() {
    let _ = forge;
}
