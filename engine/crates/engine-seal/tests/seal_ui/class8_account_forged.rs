//! The account of class 8 an expense by element
//! is written on is made only by `engine::costs::class8_account` (the element by the resource,
//! the sub-account of the expense item inside it). A module does not pick «84» by hand beside the
//! rule.
use engine::costs::Class8Account;

fn forge() -> Class8Account {
    Class8Account(engine::acc::OTHER_OPERATING_COSTS.account())
}

fn main() {
    let _ = forge;
}
