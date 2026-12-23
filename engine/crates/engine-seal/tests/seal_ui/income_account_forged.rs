//! The revenue account of an item is made only by the rule of an item's accounts
//! (`engine::stock::item_accounts`: the kind of the item and the accounting policy decide among
//! 701, 702, 703, 712 or the option of the policy). A module does not choose the account that an
//! item's revenue is posted to.
use engine::stock::IncomeAccount;

fn forge() -> IncomeAccount {
    IncomeAccount(engine::acc::REVENUE_GOODS.account())
}

fn main() {
    let _ = forge;
}
